use bytes::Bytes;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT};
use reqwest::Client;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time;
use tokio_stream::StreamExt;

use super::{split_sse_field, strip_line_ending, CancellationToken, NextLine, SseLineFramer};

const ENDPOINT_SSE_EVENT: &str = "endpoint";

/// Server-Sent Events (SSE) stream handler
///
/// Manages an SSE connection, handling reconnection logic and streaming data to a channel.
pub(crate) struct SseStream {
    /// HTTP client for making SSE requests
    pub sse_client: Client,
    /// URL of the SSE endpoint
    pub sse_url: String,
    /// Maximum number of retry attempts for failed connections
    pub max_retries: usize,
    /// Delay between retry attempts
    pub retry_delay: Duration,
    /// Sender for transmitting received data to the readable channel
    pub read_tx: mpsc::Sender<Bytes>,
    /// Maximum size of a buffered SSE line.
    pub max_line_length: usize,
}

impl SseStream {
    /// Runs the SSE stream, processing incoming events and handling reconnections
    ///
    /// Continuously attempts to connect to the SSE endpoint in case connection is lost, processes incoming data,
    /// and sends it to the read channel. Handles retries and cancellation.
    ///
    /// # Arguments
    /// * `endpoint_event_tx` - Optional one-shot sender for the messages endpoint
    /// * `cancellation_token` - Token for monitoring cancellation requests
    pub(crate) async fn run(
        &self,
        mut endpoint_event_tx: Option<oneshot::Sender<Option<String>>>,
        cancellation_token: CancellationToken,
        custom_headers: &Option<HeaderMap>,
    ) {
        let mut retry_count = 0;
        let mut framer = SseLineFramer::new(self.max_line_length);
        let mut endpoint_event_received = false;

        let mut request_headers: HeaderMap = custom_headers.to_owned().unwrap_or_default();
        request_headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));

        // Main loop for reconnection attempts
        loop {
            // Check for cancellation before attempting connection
            if cancellation_token.is_cancelled() {
                tracing::info!("SSE cancelled before connection attempt");
                return;
            }

            // Send GET request to the SSE endpoint
            let response = match self
                .sse_client
                .get(&self.sse_url)
                .headers(request_headers.clone())
                .send()
                .await
            {
                Ok(resp) => resp,
                Err(e) => {
                    tracing::error!("Failed to connect to SSE: {e}");
                    if retry_count >= self.max_retries {
                        tracing::error!("Max retries reached, giving up");
                        if let Some(tx) = endpoint_event_tx.take() {
                            let _ = tx.send(None);
                        }
                        return;
                    }
                    retry_count += 1;
                    time::sleep(self.retry_delay).await;
                    continue;
                }
            };

            framer.reset();

            // Create a stream from the response bytes
            let mut stream = response.bytes_stream();

            // Inner loop for processing stream chunks
            loop {
                let next_chunk = tokio::select! {
                    // Wait for the next stream chunk
                    chunk = stream.next() => {
                        match chunk {
                            Some(chunk) => chunk,
                            None => {
                                if retry_count >= self.max_retries {
                                    tracing::error!("Max retries ({}) reached, giving up",self.max_retries);
                                    if let Some(tx) = endpoint_event_tx.take() {
                                        let _ = tx.send(None);
                                    }
                                    return;
                                }
                                retry_count += 1;
                                time::sleep(self.retry_delay).await;
                                break; // Stream ended, break from inner loop to reconnect
                            }
                        }
                    }
                    // Wait for cancellation
                    _ = cancellation_token.cancelled() => {
                        return;
                    }
                };

                match next_chunk {
                    Ok(bytes) => {
                        framer.push(bytes);
                        let mut current_event: Option<String> = None;

                        loop {
                            match framer.next_line() {
                                NextLine::Line(line) => {
                                    let line_owned = String::from_utf8_lossy(&line);
                                    let line_str = strip_line_ending(&line_owned);

                                    // Blank lines separate events; nothing to forward.
                                    if line_str.is_empty() {
                                        continue;
                                    }

                                    // Comments (keepalives) may contain colons, so
                                    // they are checked before splitting fields.
                                    if let Some(comment) = line_str.strip_prefix(':') {
                                        let content = comment.trim_start();
                                        if content.is_empty() {
                                            continue;
                                        }
                                        let bytes = Bytes::from(format!("{content}\n"));
                                        if self.read_tx.send(bytes).await.is_err() {
                                            tracing::error!(
                                                "Readable stream closed, shutting down SSE task"
                                            );
                                            if !endpoint_event_received {
                                                if let Some(tx) = endpoint_event_tx.take() {
                                                    let _ = tx.send(None);
                                                }
                                            }
                                            return;
                                        }
                                        continue;
                                    }

                                    // Spec field split: `event:x`, `event: x`, and
                                    // `event` (empty value) are all accepted.
                                    let (name, payload) = split_sse_field(line_str);
                                    match name {
                                        "event" => {
                                            current_event = Some(payload.trim().to_string());
                                            continue;
                                        }
                                        "data" => {}
                                        _ => continue,
                                    }

                                    if !endpoint_event_received {
                                        if let Some(ENDPOINT_SSE_EVENT) = current_event.as_deref() {
                                            if let Some(tx) = endpoint_event_tx.take() {
                                                endpoint_event_received = true;
                                                let _ = tx.send(Some(payload.trim().to_owned()));
                                                continue;
                                            }
                                        }
                                    }

                                    // Only forward non-empty data. The forwarded
                                    // value is normalized to a single trailing
                                    // newline so LF/CRLF/CR inputs behave the same.
                                    if !payload.is_empty() {
                                        let bytes = Bytes::from(format!("{payload}\n"));
                                        if self.read_tx.send(bytes).await.is_err() {
                                            tracing::error!(
                                                "Readable stream closed, shutting down SSE task"
                                            );
                                            if !endpoint_event_received {
                                                if let Some(tx) = endpoint_event_tx.take() {
                                                    let _ = tx.send(None);
                                                }
                                            }
                                            return;
                                        }
                                    }
                                }
                                NextLine::Overflow => {
                                    tracing::warn!(
                                        "dropping SSE line exceeding {} bytes",
                                        self.max_line_length
                                    );
                                    current_event = None;
                                }
                                NextLine::NeedMore => break,
                            }
                        }
                        retry_count = 0; // Reset retry count on successful chunk
                    }
                    Err(e) => {
                        tracing::error!("SSE stream error: {}", e);
                        if retry_count >= self.max_retries {
                            tracing::error!("Max retries reached, giving up");
                            if !endpoint_event_received {
                                if let Some(tx) = endpoint_event_tx.take() {
                                    let _ = tx.send(None);
                                }
                            }
                            return;
                        }
                        retry_count += 1;
                        time::sleep(self.retry_delay).await;
                        break; // Break inner loop to reconnect
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::CancellationTokenSource;
    use reqwest::header::{HeaderMap, HeaderValue};
    use tokio::time::Duration;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn test_sse_client_sends_custom_headers_on_connection() {
        // Start WireMock server
        let mock_server = MockServer::builder().start().await;

        // Create WireMock stub with connection close
        Mock::given(method("GET"))
            .and(path("/sse"))
            .and(header("Accept", "text/event-stream"))
            .and(header("X-Custom-Header", "CustomValue"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string("event: endpoint\ndata: mock-endpoint\n\n")
                    .append_header("Content-Type", "text/event-stream")
                    .append_header("Connection", "close"), // Ensure connection closes
            )
            .expect(1) // Expect exactly one request
            .mount(&mock_server)
            .await;

        // Create custom headers
        let mut custom_headers = HeaderMap::new();
        custom_headers.insert("X-Custom-Header", HeaderValue::from_static("CustomValue"));

        // Create channel and SseStream
        let (read_tx, _read_rx) = mpsc::channel::<Bytes>(64);
        let sse = SseStream {
            sse_client: reqwest::Client::new(),
            sse_url: format!("{}/sse", mock_server.uri()),
            max_retries: 0, // to receive one request only
            retry_delay: Duration::from_millis(100),
            read_tx,
            max_line_length: 1024 * 1024,
        };

        // Create cancellation token and endpoint channel
        let (cancellation_source, cancellation_token) = CancellationTokenSource::new();
        let (endpoint_event_tx, endpoint_event_rx) = oneshot::channel::<Option<String>>();

        // Spawn the run method
        let sse_task = tokio::spawn({
            async move {
                sse.run(
                    Some(endpoint_event_tx),
                    cancellation_token,
                    &Some(custom_headers),
                )
                .await;
            }
        });

        // Wait for the endpoint event or timeout
        let event_result =
            tokio::time::timeout(Duration::from_millis(500), endpoint_event_rx).await;

        // Cancel the task to ensure loop exits
        let _ = cancellation_source.cancel();

        // Wait for the task to complete with a timeout
        match tokio::time::timeout(Duration::from_secs(1), sse_task).await {
            Ok(result) => result.unwrap(),
            Err(_) => panic!("Test timed out after 1 second"),
        }

        // Verify the endpoint event was received
        match event_result {
            Ok(Ok(Some(event))) => assert_eq!(event, "mock-endpoint", "Expected endpoint event"),
            _ => panic!("Did not receive expected endpoint event"),
        }
    }

    #[tokio::test]
    async fn test_sse_stream_drops_oversized_line_and_recovers() {
        let mock_server = MockServer::builder().start().await;
        let body = format!("{}\ndata: hello\n\n", "x".repeat(100));

        Mock::given(method("GET"))
            .and(path("/sse"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(body)
                    .append_header("Content-Type", "text/event-stream")
                    .append_header("Connection", "close"),
            )
            .expect(1)
            .mount(&mock_server)
            .await;

        let (read_tx, mut read_rx) = mpsc::channel::<Bytes>(8);
        let sse = SseStream {
            sse_client: reqwest::Client::new(),
            sse_url: format!("{}/sse", mock_server.uri()),
            max_retries: 0,
            retry_delay: Duration::from_millis(100),
            read_tx,
            max_line_length: 16,
        };

        let (cancellation_source, cancellation_token) = CancellationTokenSource::new();
        let (endpoint_event_tx, _endpoint_event_rx) = oneshot::channel::<Option<String>>();

        let sse_task = tokio::spawn(async move {
            sse.run(Some(endpoint_event_tx), cancellation_token, &None)
                .await;
        });

        let received = tokio::time::timeout(Duration::from_secs(1), read_rx.recv())
            .await
            .expect("timed out waiting for data")
            .expect("data channel closed");

        let _ = cancellation_source.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(1), sse_task).await;

        assert_eq!(received.as_ref(), b"hello\n");
    }

    async fn mock_sse_body(body: &str) -> MockServer {
        let mock_server = MockServer::builder().start().await;

        Mock::given(method("GET"))
            .and(path("/sse"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(body)
                    .append_header("Content-Type", "text/event-stream")
                    .append_header("Connection", "close"),
            )
            .expect(1)
            .mount(&mock_server)
            .await;

        mock_server
    }

    fn sse_stream(mock_server: &MockServer, read_tx: mpsc::Sender<Bytes>) -> SseStream {
        SseStream {
            sse_client: reqwest::Client::new(),
            sse_url: format!("{}/sse", mock_server.uri()),
            max_retries: 0,
            retry_delay: Duration::from_millis(100),
            read_tx,
            max_line_length: 1024 * 1024,
        }
    }

    /// Runs the legacy SSE stream once and returns the first forwarded payload.
    async fn receive_first_data(body: &str) -> Option<Bytes> {
        let mock_server = mock_sse_body(body).await;
        let (read_tx, mut read_rx) = mpsc::channel::<Bytes>(8);
        let sse = sse_stream(&mock_server, read_tx);

        let (cancellation_source, cancellation_token) = CancellationTokenSource::new();
        let sse_task = tokio::spawn(async move {
            sse.run(None, cancellation_token, &None).await;
        });

        let received = tokio::time::timeout(Duration::from_secs(1), read_rx.recv()).await;

        let _ = cancellation_source.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(1), sse_task).await;

        received.ok().flatten()
    }

    /// Runs the legacy SSE stream once and returns the messages endpoint.
    async fn receive_endpoint(body: &str) -> Option<String> {
        let mock_server = mock_sse_body(body).await;
        let (read_tx, _read_rx) = mpsc::channel::<Bytes>(8);
        let sse = sse_stream(&mock_server, read_tx);

        let (cancellation_source, cancellation_token) = CancellationTokenSource::new();
        let (endpoint_event_tx, endpoint_event_rx) = oneshot::channel::<Option<String>>();
        let sse_task = tokio::spawn(async move {
            sse.run(Some(endpoint_event_tx), cancellation_token, &None)
                .await;
        });

        let received = tokio::time::timeout(Duration::from_secs(1), endpoint_event_rx).await;

        let _ = cancellation_source.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(1), sse_task).await;

        received.ok().and_then(Result::ok).flatten()
    }

    #[tokio::test]
    async fn test_sse_client_accepts_no_space_fields() {
        let endpoint = receive_endpoint("event:endpoint\ndata:mock-endpoint\n\n").await;

        assert_eq!(endpoint.as_deref(), Some("mock-endpoint"));
    }

    #[tokio::test]
    async fn test_sse_client_accepts_crlf_fields() {
        let data = receive_first_data("event: message\r\ndata: hello\r\n\r\n").await;

        assert_eq!(data.as_deref(), Some(b"hello\n".as_ref()));
    }

    #[tokio::test]
    async fn test_sse_client_accepts_cr_only_fields() {
        let data = receive_first_data("event:message\rdata:hello\r\r").await;

        assert_eq!(data.as_deref(), Some(b"hello\n".as_ref()));
    }

    #[tokio::test]
    async fn test_sse_client_accepts_crlf_without_space() {
        let data = receive_first_data("event:message\r\ndata:hello\r\n\r\n").await;

        assert_eq!(data.as_deref(), Some(b"hello\n".as_ref()));
    }

    #[tokio::test]
    async fn test_sse_client_preserves_extra_leading_space() {
        let data = receive_first_data("data:  x\n\n").await;

        assert_eq!(data.as_deref(), Some(b" x\n".as_ref()));
    }

    #[tokio::test]
    async fn test_sse_client_blank_crlf_line_is_ignored() {
        let data = receive_first_data("event: message\r\ndata:\r\n\r\n").await;

        assert!(data.is_none());
    }

    #[tokio::test]
    async fn test_sse_client_line_endings_produce_identical_data() {
        for body in ["data: hello\n\n", "data: hello\r\n\r\n", "data: hello\r\r"] {
            let data = receive_first_data(body).await;

            assert_eq!(data.as_deref(), Some(b"hello\n".as_ref()), "body: {body:?}");
        }
    }
}
