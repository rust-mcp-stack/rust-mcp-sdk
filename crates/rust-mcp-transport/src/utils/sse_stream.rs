use bytes::{Bytes, BytesMut};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT};
use reqwest::Client;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time;
use tokio_stream::StreamExt;

use super::{
    split_sse_field_bytes, strip_line_ending_bytes, CancellationToken, NextLine, SseLineFramer,
};

const ENDPOINT_SSE_EVENT: &[u8] = b"endpoint";

/// A dispatched event from the legacy SSE stream.
struct LegacyEvent {
    /// True when the event type is `endpoint`.
    endpoint: bool,
    /// The joined `data` payload, normalized to one trailing `\n`.
    data: Bytes,
}

/// Per-event state for the legacy SSE stream.
///
/// The state lives for the lifetime of one connection, not one network chunk:
/// SSE events are delimited by blank lines, and a line (or an entire event) can
/// be split across arbitrary HTTP chunk boundaries.
#[derive(Debug, Default)]
struct LegacyEventState {
    /// `true` when the current event type is `endpoint`. The legacy transport
    /// only distinguishes the endpoint event, so a boolean avoids retaining an
    /// event-name buffer per message.
    endpoint: bool,
    /// Fast path for a single LF-terminated `data` line: the value plus its
    /// trailing `\n`, borrowed from the framer's chunk. MCP sends one `data:`
    /// line per message, so this keeps the hot path allocation-free.
    single: Option<Bytes>,
    /// Joined data for events with more than one `data` line.
    data: BytesMut,
    /// Set after an event exceeds the size cap; the rest of the event is
    /// dropped until the next blank line.
    discarding: bool,
}

impl LegacyEventState {
    fn reset(&mut self) {
        self.endpoint = false;
        self.single = None;
        self.data.clear();
        self.discarding = false;
    }

    /// Feeds one framed line. Returns `Some(event)` when a blank line
    /// dispatches the current event.
    fn on_line(&mut self, line: &Bytes, max_event_bytes: usize) -> Option<LegacyEvent> {
        let content = strip_line_ending_bytes(line);
        if content.is_empty() {
            return self.finish();
        }
        // Callers forward comments (keepalives) separately; they never affect
        // event state.
        if content.starts_with(b":") {
            return None;
        }

        let (name, value) = split_sse_field_bytes(content);
        match name {
            b"event" => {
                // Match the previous lenient `payload.trim()` comparison so
                // `event:  endpoint` and trailing spaces still work.
                self.endpoint = value.trim_ascii() == ENDPOINT_SSE_EVENT;
            }
            b"data" => {
                // `value` is always a suffix of `content`, so its offset in the
                // original line (including the terminator) is derivable without
                // a second scan.
                let value_start = content.len() - value.len();
                self.push_data(line, value_start, value, max_event_bytes);
            }
            _ => {}
        }

        None
    }

    fn push_data(
        &mut self,
        line: &Bytes,
        value_start: usize,
        value: &[u8],
        max_event_bytes: usize,
    ) {
        if self.discarding || value.is_empty() {
            // Match `SseParser`: empty `data:` values are not collected, so a
            // blank line never turns into a bare newline.
            return;
        }

        let projected = if let Some(single) = &self.single {
            // `single` already contains its trailing `\n`; the new value adds
            // itself plus one separator newline.
            single.len() + value.len() + 1
        } else {
            self.data.len() + value.len() + 1
        };
        if projected > max_event_bytes {
            self.discard(max_event_bytes);
            return;
        }

        if let Some(single) = self.single.take() {
            // Second data line: promote the fast-path slice into the joined
            // buffer. `single` ends in `\n`; that newline is the separator.
            self.data.reserve(single.len() + value.len() + 1);
            self.data.extend_from_slice(&single[..single.len() - 1]);
            self.data.extend_from_slice(b"\n");
            self.data.extend_from_slice(value);
            self.data.extend_from_slice(b"\n");
            return;
        }

        if !self.data.is_empty() {
            self.data.reserve(value.len() + 1);
            self.data.extend_from_slice(value);
            self.data.extend_from_slice(b"\n");
            return;
        }

        // First data line. When it is LF-terminated, the source line already
        // is exactly `value + '\n'`, so retain a zero-copy slice of it. CR and
        // CRLF endings need normalization, so they take the copying path.
        let value_end = value_start + value.len();
        if line.last() == Some(&b'\n') && value_end + 1 == line.len() {
            self.single = Some(line.slice(value_start..));
        } else {
            self.data.reserve(value.len() + 1);
            self.data.extend_from_slice(value);
            self.data.extend_from_slice(b"\n");
        }
    }

    fn finish(&mut self) -> Option<LegacyEvent> {
        let endpoint = self.endpoint;
        let data = if self.discarding {
            None
        } else if let Some(single) = self.single.take() {
            Some(single)
        } else if self.data.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.data).freeze())
        };
        self.reset();
        data.map(|data| LegacyEvent { endpoint, data })
    }

    fn discard(&mut self, max_event_bytes: usize) {
        tracing::warn!("dropping SSE event exceeding {max_event_bytes} bytes");
        self.single = None;
        self.data.clear();
        self.discarding = true;
    }
}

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
    /// Maximum size of a buffered SSE line and of one joined event.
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
            // Event state is per connection: a reconnect starts a fresh SSE
            // stream, so a partially received event must not leak across it.
            let mut event_state = LegacyEventState::default();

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
                                // EOF without a final blank line: flush the
                                // pending event so a final message or endpoint
                                // is not lost.
                                if let Some(event) = event_state.finish() {
                                    if !self
                                        .dispatch_event(
                                            event,
                                            &mut endpoint_event_received,
                                            &mut endpoint_event_tx,
                                        )
                                        .await
                                    {
                                        return;
                                    }
                                }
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

                        loop {
                            match framer.next_line() {
                                NextLine::Line(line) => {
                                    let content = strip_line_ending_bytes(&line);
                                    if content.starts_with(b":") {
                                        // Keep the historical keepalive behavior:
                                        // comments are forwarded verbatim.
                                        let comment = String::from_utf8_lossy(&content[1..]);
                                        let content = comment.trim_start();
                                        if !content.is_empty() {
                                            let bytes = Bytes::from(format!("{content}\n"));
                                            if !self
                                                .forward_data(
                                                    bytes,
                                                    endpoint_event_received,
                                                    &mut endpoint_event_tx,
                                                )
                                                .await
                                            {
                                                return;
                                            }
                                        }
                                        continue;
                                    }

                                    if let Some(event) =
                                        event_state.on_line(&line, self.max_line_length)
                                    {
                                        if !self
                                            .dispatch_event(
                                                event,
                                                &mut endpoint_event_received,
                                                &mut endpoint_event_tx,
                                            )
                                            .await
                                        {
                                            return;
                                        }
                                    }
                                }
                                NextLine::Overflow => {
                                    tracing::warn!(
                                        "dropping SSE line exceeding {} bytes",
                                        self.max_line_length
                                    );
                                    event_state.reset();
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

    /// Sends a message payload to the readable channel, or reports that the
    /// stream should shut down because the consumer is gone.
    async fn forward_data(
        &self,
        data: Bytes,
        endpoint_event_received: bool,
        endpoint_event_tx: &mut Option<oneshot::Sender<Option<String>>>,
    ) -> bool {
        if self.read_tx.send(data).await.is_ok() {
            return true;
        }

        tracing::error!("Readable stream closed, shutting down SSE task");
        if !endpoint_event_received {
            if let Some(tx) = endpoint_event_tx.take() {
                let _ = tx.send(None);
            }
        }
        false
    }

    /// Routes a dispatched event to the endpoint channel or the message
    /// channel. Returns `false` when the stream must shut down.
    async fn dispatch_event(
        &self,
        event: LegacyEvent,
        endpoint_event_received: &mut bool,
        endpoint_event_tx: &mut Option<oneshot::Sender<Option<String>>>,
    ) -> bool {
        if event.endpoint && !*endpoint_event_received {
            if let Some(tx) = endpoint_event_tx.take() {
                *endpoint_event_received = true;
                let endpoint = String::from_utf8_lossy(&event.data).trim().to_owned();
                let _ = tx.send(Some(endpoint));
                // The endpoint payload is transport metadata, not a message.
                return true;
            }
            // No endpoint receiver was provided; fall through and forward the
            // data exactly like the pre-existing code did.
        }

        self.forward_data(event.data, *endpoint_event_received, endpoint_event_tx)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::CancellationTokenSource;
    use reqwest::header::{HeaderMap, HeaderValue};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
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

    #[tokio::test]
    async fn test_sse_client_joins_multiline_data() {
        let data = receive_first_data("event: message\ndata: a\ndata: b\n\n").await;

        assert_eq!(data.as_deref(), Some(b"a\nb\n".as_ref()));
    }

    #[tokio::test]
    async fn test_sse_client_joins_multiline_data_with_crlf() {
        let data = receive_first_data("event: message\r\ndata: a\r\ndata: b\r\n\r\n").await;

        assert_eq!(data.as_deref(), Some(b"a\nb\n".as_ref()));
    }

    #[tokio::test]
    async fn test_sse_client_does_not_forward_empty_data() {
        let data = receive_first_data("data:\n\n").await;

        assert!(data.is_none());
    }

    #[tokio::test]
    async fn test_sse_client_does_not_forward_empty_crlf_data() {
        let data = receive_first_data("data:\r\n\r\n").await;

        assert!(data.is_none());
    }

    // ---------------------------------------------------------------------
    // Per-event state tests (no network): they pin the chunk-boundary
    // behavior directly and verify the zero-copy fast path.
    // ---------------------------------------------------------------------

    fn process_chunks(chunks: &[&[u8]], max: usize) -> Vec<LegacyEvent> {
        let mut framer = SseLineFramer::new(max);
        let mut state = LegacyEventState::default();
        let mut events = Vec::new();

        for chunk in chunks {
            framer.push(Bytes::copy_from_slice(chunk));
            loop {
                match framer.next_line() {
                    NextLine::Line(line) => {
                        if let Some(event) = state.on_line(&line, max) {
                            events.push(event);
                        }
                    }
                    NextLine::Overflow => state.reset(),
                    NextLine::NeedMore => break,
                }
            }
        }

        events
    }

    #[test]
    fn endpoint_event_survives_every_chunk_split() {
        let body = b"event: endpoint\r\ndata: /messages?session=abc\r\n\r\n";

        for split in 0..=body.len() {
            let events = process_chunks(&[&body[..split], &body[split..]], 1024);

            assert_eq!(events.len(), 1, "split at {split}");
            assert!(events[0].endpoint, "split at {split}");
            assert_eq!(
                events[0].data.as_ref(),
                b"/messages?session=abc\n",
                "split at {split}"
            );
        }
    }

    #[test]
    fn multiline_data_survives_every_chunk_split() {
        let body = b"event: message\r\ndata: a\r\ndata: b\r\n\r\n";

        for split in 0..=body.len() {
            let events = process_chunks(&[&body[..split], &body[split..]], 1024);

            assert_eq!(events.len(), 1, "split at {split}");
            assert!(!events[0].endpoint, "split at {split}");
            assert_eq!(events[0].data.as_ref(), b"a\nb\n", "split at {split}");
        }
    }

    #[test]
    fn blank_line_resets_event_name() {
        let body = b"event: endpoint\ndata: /messages\n\ndata: /not-an-endpoint\n\n";
        let events = process_chunks(&[body], 1024);

        assert_eq!(events.len(), 2);
        assert!(events[0].endpoint);
        assert_eq!(events[0].data.as_ref(), b"/messages\n");
        assert!(!events[1].endpoint);
        assert_eq!(events[1].data.as_ref(), b"/not-an-endpoint\n");
    }

    #[test]
    fn blank_line_without_data_dispatches_nothing() {
        let body = b"event: endpoint\n\n";
        let events = process_chunks(&[body], 1024);

        assert!(events.is_empty());
    }

    #[test]
    fn endpoint_event_with_empty_data_is_not_dispatched() {
        let body = b"event: endpoint\ndata:\n\n";
        let events = process_chunks(&[body], 1024);

        assert!(events.is_empty());
    }

    #[test]
    fn event_field_may_follow_data_fields() {
        // SSE fields are order-independent; the event type applies to the
        // whole event, not just the data lines that follow it.
        let body = b"data: /messages\nevent: endpoint\n\n";
        let events = process_chunks(&[body], 1024);

        assert_eq!(events.len(), 1);
        assert!(events[0].endpoint);
        assert_eq!(events[0].data.as_ref(), b"/messages\n");
    }

    #[test]
    fn empty_data_lines_do_not_add_newlines() {
        let body = b"data:\ndata: a\ndata:\ndata: b\n\n";
        let events = process_chunks(&[body], 1024);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data.as_ref(), b"a\nb\n");
    }

    #[test]
    fn single_lf_terminated_data_line_is_zero_copy() {
        let line = Bytes::from_static(b"data: hello\n");
        let value_ptr = line[6..].as_ptr();
        let mut state = LegacyEventState::default();

        assert!(state.on_line(&line, 1024).is_none());
        let event = state
            .on_line(&Bytes::from_static(b"\n"), 1024)
            .expect("event");

        assert_eq!(event.data.as_ref(), b"hello\n");
        assert_eq!(event.data.as_ptr(), value_ptr, "data was copied");
    }

    #[test]
    fn crlf_data_line_is_normalized_to_lf() {
        let mut state = LegacyEventState::default();
        assert!(state
            .on_line(&Bytes::from_static(b"data: hello\r\n"), 1024)
            .is_none());
        let event = state
            .on_line(&Bytes::from_static(b"\r\n"), 1024)
            .expect("event");

        assert_eq!(event.data.as_ref(), b"hello\n");
        assert!(!event.data.contains(&b'\r'));
    }

    #[test]
    fn oversized_joined_event_is_dropped_until_blank_line() {
        let max = 8;
        let mut state = LegacyEventState::default();

        assert!(state
            .on_line(&Bytes::from_static(b"data: 1234\n"), max)
            .is_none());
        // 5 (first value + LF) + 4 (value) + 1 (separator LF) = 10 > 8.
        assert!(state
            .on_line(&Bytes::from_static(b"data: 5678\n"), max)
            .is_none());
        assert!(state.on_line(&Bytes::from_static(b"\n"), max).is_none());

        // The next event recovers.
        assert!(state
            .on_line(&Bytes::from_static(b"data: ok\n"), max)
            .is_none());
        let event = state
            .on_line(&Bytes::from_static(b"\n"), max)
            .expect("event");
        assert_eq!(event.data.as_ref(), b"ok\n");
    }

    // ---------------------------------------------------------------------
    // True chunk-boundary integration tests over a raw TCP server.
    // ---------------------------------------------------------------------

    /// Serves a chunked `text/event-stream` response, writing each item as its
    /// own HTTP chunk with a small delay so `reqwest` surfaces them separately.
    async fn chunked_sse_server(chunks: &[&[u8]]) -> String {
        let chunks: Vec<Vec<u8>> = chunks.iter().map(|chunk| chunk.to_vec()).collect();
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let addr = listener.local_addr().expect("test server address");

        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };

            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let Ok(n) = socket.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                request.extend_from_slice(&buf[..n]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }

            let head = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: text/event-stream\r\n",
                "Transfer-Encoding: chunked\r\n",
                "Connection: close\r\n",
                "\r\n"
            );
            if socket.write_all(head.as_bytes()).await.is_err() {
                return;
            }

            for chunk in chunks {
                let header = format!("{:X}\r\n", chunk.len());
                if socket.write_all(header.as_bytes()).await.is_err()
                    || socket.write_all(&chunk).await.is_err()
                    || socket.write_all(b"\r\n").await.is_err()
                    || socket.flush().await.is_err()
                {
                    return;
                }
                // Give reqwest a chance to hand this chunk to the framer before
                // the next one arrives.
                tokio::time::sleep(Duration::from_millis(10)).await;
            }

            let _ = socket.write_all(b"0\r\n\r\n").await;
            let _ = socket.flush().await;
        });

        format!("http://{addr}/sse")
    }

    struct RunningSse {
        endpoint_rx: Option<oneshot::Receiver<Option<String>>>,
        read_rx: mpsc::Receiver<Bytes>,
        cancellation_source: CancellationTokenSource,
        task: tokio::task::JoinHandle<()>,
    }

    fn start_sse(url: String, with_endpoint: bool) -> RunningSse {
        let (read_tx, read_rx) = mpsc::channel::<Bytes>(8);
        let sse = SseStream {
            sse_client: reqwest::Client::new(),
            sse_url: url,
            max_retries: 0,
            retry_delay: Duration::from_millis(10),
            read_tx,
            max_line_length: 1024 * 1024,
        };
        let (cancellation_source, cancellation_token) = CancellationTokenSource::new();

        if with_endpoint {
            let (endpoint_tx, endpoint_rx) = oneshot::channel::<Option<String>>();
            let task = tokio::spawn(async move {
                sse.run(Some(endpoint_tx), cancellation_token, &None).await;
            });
            RunningSse {
                endpoint_rx: Some(endpoint_rx),
                read_rx,
                cancellation_source,
                task,
            }
        } else {
            let task = tokio::spawn(async move {
                sse.run(None, cancellation_token, &None).await;
            });
            RunningSse {
                endpoint_rx: None,
                read_rx,
                cancellation_source,
                task,
            }
        }
    }

    impl RunningSse {
        async fn endpoint(&mut self) -> Option<String> {
            let rx = self.endpoint_rx.take().expect("endpoint receiver");
            tokio::time::timeout(Duration::from_secs(2), rx)
                .await
                .expect("timed out waiting for endpoint")
                .expect("endpoint sender dropped")
        }

        async fn data(&mut self) -> Bytes {
            tokio::time::timeout(Duration::from_secs(2), self.read_rx.recv())
                .await
                .expect("timed out waiting for data")
                .expect("data channel closed")
        }

        async fn assert_no_data(&mut self) {
            match tokio::time::timeout(Duration::from_millis(150), self.read_rx.recv()).await {
                // Not even a closed channel yet: definitely no data.
                Err(_) => {}
                // The stream ended and the sender was dropped: no data either.
                Ok(None) => {}
                Ok(Some(data)) => panic!(
                    "unexpected data was forwarded: {:?}",
                    String::from_utf8_lossy(&data)
                ),
            }
        }

        async fn shutdown(self) {
            let _ = self.cancellation_source.cancel();
            let _ = tokio::time::timeout(Duration::from_secs(1), self.task).await;
        }
    }

    #[tokio::test]
    async fn test_sse_client_keeps_endpoint_event_across_chunks() {
        let url = chunked_sse_server(&[
            &b"event: endpoint\r\n"[..],
            &b"data: /messages?session=abc\r\n\r\n"[..],
        ])
        .await;

        let mut run = start_sse(url, true);

        assert_eq!(
            run.endpoint().await.as_deref(),
            Some("/messages?session=abc")
        );
        run.assert_no_data().await;
        run.shutdown().await;
    }

    #[tokio::test]
    async fn test_sse_client_joins_multiline_data_across_chunks() {
        let url = chunked_sse_server(&[
            &b"event: message\r\n"[..],
            &b"data: {\"a\":1,\r\n"[..],
            &b"data: \"b\":2}\r\n"[..],
            &b"\r\n"[..],
        ])
        .await;

        let mut run = start_sse(url, false);

        assert_eq!(run.data().await.as_ref(), b"{\"a\":1,\n\"b\":2}\n");
        run.shutdown().await;
    }

    #[tokio::test]
    async fn test_sse_client_forwards_messages_after_endpoint() {
        let url = chunked_sse_server(&[
            &b"event: endpoint\r\n"[..],
            &b"data: /messages\r\n\r\n"[..],
            &b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\r\n\r\n"[..],
        ])
        .await;

        let mut run = start_sse(url, true);

        assert_eq!(run.endpoint().await.as_deref(), Some("/messages"));
        assert_eq!(
            run.data().await.as_ref(),
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n"
        );
        run.shutdown().await;
    }

    #[tokio::test]
    async fn test_sse_client_blank_line_clears_pending_event_name() {
        let url = chunked_sse_server(&[
            &b"event: endpoint\r\n"[..],
            &b"\r\n"[..],
            &b"data: /not-an-endpoint\r\n\r\n"[..],
        ])
        .await;

        let mut run = start_sse(url, true);

        // The event name must not survive the blank line: no endpoint is sent,
        // and the later data is forwarded as a normal message.
        assert_eq!(run.endpoint().await, None);
        assert_eq!(run.data().await.as_ref(), b"/not-an-endpoint\n");
        run.shutdown().await;
    }
}
