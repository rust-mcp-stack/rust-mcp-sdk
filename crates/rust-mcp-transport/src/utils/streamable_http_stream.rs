use super::CancellationToken;
use crate::error::{TransportError, TransportResult};
use crate::http_client::{HttpClient, HttpResponse};
use crate::utils::SseParser;
use crate::utils::{http_get, validate_response_type, ResponseType};
use crate::{utils::http_post, MCP_SESSION_ID_HEADER};
use crate::{EventId, MCP_LAST_EVENT_ID_HEADER};
use bytes::Bytes;
use http::header::{HeaderMap, HeaderValue};
use http::StatusCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, RwLock};
use tokio::time;
use tokio_stream::StreamExt;

//-----------------------------------------------------------------------------------//

/// Applies an SSE `id` field to the last-event-id tracker.
///
/// Returns true only for a non-empty id, which is a resumability checkpoint. An
/// empty `id:` resets the last event id per the SSE spec and is not a
/// checkpoint. A missing id leaves the tracker unchanged.
fn apply_event_id(last: &mut Option<EventId>, id: Option<String>) -> bool {
    match id {
        Some(id) if !id.is_empty() => {
            *last = Some(id);
            true
        }
        Some(_) => {
            *last = None;
            false
        }
        None => false,
    }
}

pub(crate) struct StreamableHttpStream {
    /// HTTP client for making SSE requests
    pub client: Arc<dyn HttpClient>,
    /// URL of the SSE endpoint
    pub mcp_url: String,
    /// Maximum number of retry attempts for failed connections
    pub max_retries: usize,
    /// Delay between retry attempts (overridden by SSE `retry:` field when present)
    pub retry_delay: Duration,
    /// Sender for transmitting received data to the readable channel
    pub read_tx: mpsc::Sender<Bytes>,
    /// Session id will be received from the server in the http
    pub session_id: Arc<RwLock<Option<String>>>,
    /// Maximum size of a buffered SSE line/event.
    pub max_line_length: usize,
}

impl StreamableHttpStream {
    pub(crate) async fn run(
        &mut self,
        payload: String,
        cancellation_token: &CancellationToken,
        custom_headers: &Option<HeaderMap>,
    ) -> TransportResult<()> {
        let mut stream_parser = SseParser::new(self.max_line_length);
        let mut _last_event_id: Option<EventId> = None;

        let session_id = self.session_id.read().await.clone();

        // Check for cancellation before attempting connection
        if cancellation_token.is_cancelled() {
            tracing::info!(
                "StreamableHttp cancelled before connection attempt {}",
                payload
            );
            return Err(TransportError::Cancelled(
                crate::utils::CancellationError::ChannelClosed,
            ));
        }

        let response = match http_post(
            self.client.as_ref(),
            &self.mcp_url,
            payload.to_string(),
            session_id.as_ref(),
            custom_headers.as_ref(),
        )
        .await
        {
            Ok(response) => {
                // if session_id_clone.read().await.is_none() {
                let session_id = response
                    .headers()
                    .get(MCP_SESSION_ID_HEADER)
                    .and_then(|value| value.to_str().ok())
                    .map(|s| s.to_string());

                let mut guard = self.session_id.write().await;
                *guard = session_id;
                response
            }

            Err(error) => {
                tracing::error!("Failed to connect to MCP endpoint: {error}");
                return Err(error);
            }
        };

        // return if status code != 200 and no result is expected
        if response.status() != StatusCode::OK {
            return Ok(());
        }

        let response_type = validate_response_type(&response)?;

        // Handle non-streaming JSON response
        if response_type == ResponseType::Json {
            return match response.collect_bytes().await {
                Ok(bytes) => {
                    // Send the message
                    self.read_tx.send(bytes).await.map_err(|_| {
                        tracing::error!("Readable stream closed, shutting down MCP task");
                        TransportError::SendFailure(
                            "Failed to send message: channel closed or full".to_string(),
                        )
                    })?;

                    // Send the newline
                    self.read_tx
                        .send(Bytes::from_static(b"\n"))
                        .await
                        .map_err(|_| {
                            tracing::error!(
                                "Failed to send newline, channel may be closed or full"
                            );
                            TransportError::SendFailure(
                                "Failed to send newline: channel closed or full".to_string(),
                            )
                        })?;

                    Ok(())
                }
                Err(error) => Err(error),
            };
        }

        // Create a stream from the response bytes
        let mut stream = response.into_body().into_stream();
        // SEP-1699: track priming events. If the server closes the POST→SSE
        // gracefully without sending a JSON-RPC response but did send a priming
        // event (id+retry), the response will arrive on the standalone GET
        // stream. Reconnect via GET with Last-Event-ID after the server-provided
        // retry delay.
        let mut has_priming_event = false;
        let mut received_response = false;
        let mut sse_retry_delay: Option<Duration> = None;

        // Inner loop for processing stream chunks
        loop {
            let next_chunk = tokio::select! {
                // Wait for the next stream chunk
                chunk = stream.next() => {
                    match chunk {
                        Some(chunk) => chunk,
                        None => {
                            // Stream gracefully ended. If we got a priming event
                            // but no response, reconnect via GET to receive the
                            // pending response (SEP-1699 resumability).
                            if has_priming_event && !received_response {
                                let delay = sse_retry_delay.unwrap_or(self.retry_delay);
                                tracing::debug!(
                                    "POST→SSE closed with priming only, reconnecting via GET (last_event_id={:?}, delay={:?})",
                                    _last_event_id,
                                    delay
                                );
                                time::sleep(delay).await;
                                let reconnect_response = self
                                    .make_standalone_stream_connection(
                                        cancellation_token,
                                        custom_headers,
                                        _last_event_id.clone(),
                                    )
                                    .await?;
                                stream_parser.reset();
                                stream = reconnect_response.into_body().into_stream();
                                continue;
                            }
                            return Err(TransportError::Internal("Stream has ended.".to_string()));
                        }
                    }
                }
                // Wait for cancellation
                _ = cancellation_token.cancelled() => {
                    return Err(TransportError::Cancelled(
                        crate::utils::CancellationError::ChannelClosed,
                    ));
                }
            };

            match next_chunk {
                Ok(bytes) => {
                    stream_parser.push(bytes);
                    let mut chunk_received_response = false;

                    while let Some(event) = stream_parser.next_event() {
                        if let Some(retry_ms) = event.retry {
                            sse_retry_delay = Some(Duration::from_millis(retry_ms));
                        }
                        if apply_event_id(&mut _last_event_id, event.id) {
                            has_priming_event = true;
                        }
                        if let Some(bytes) = event.data {
                            received_response = true;
                            chunk_received_response = true;

                            if self.read_tx.send(bytes).await.is_err() {
                                tracing::error!("Readable stream closed, shutting down MCP task");
                                return Err(TransportError::SendFailure(
                                    "Failed to send message: stream closed".to_string(),
                                ));
                            }
                        }
                    }

                    if chunk_received_response {
                        return Ok(());
                    }
                }
                Err(error) => {
                    tracing::error!("Error reading stream: {error}");
                    return Err(error);
                }
            }
        }
    }

    pub(crate) async fn make_standalone_stream_connection(
        &self,
        cancellation_token: &CancellationToken,
        custom_headers: &Option<HeaderMap>,
        last_event_id: Option<EventId>,
    ) -> TransportResult<HttpResponse> {
        let mut retry_count = 0;
        let session_id = self.session_id.read().await.clone();

        let headers = if let Some(event_id) = last_event_id.as_ref() {
            let mut headers = HeaderMap::new();
            if let Some(custom) = custom_headers {
                headers.extend(custom.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
            if let Ok(event_id_value) = HeaderValue::from_str(event_id) {
                headers.insert(MCP_LAST_EVENT_ID_HEADER, event_id_value);
            }
            &Some(headers)
        } else {
            custom_headers
        };

        loop {
            // Check for cancellation before attempting connection
            if cancellation_token.is_cancelled() {
                tracing::info!("Standalone StreamableHttp cancelled.");
                return Err(TransportError::Cancelled(
                    crate::utils::CancellationError::ChannelClosed,
                ));
            }

            match http_get(
                self.client.as_ref(),
                &self.mcp_url,
                session_id.as_ref(),
                headers.as_ref(),
            )
            .await
            {
                Ok(response) => {
                    let is_event_stream = validate_response_type(&response)
                        .is_ok_and(|response_type| response_type == ResponseType::EventStream);

                    if !is_event_stream {
                        let message =
                            "SSE stream response returned an unexpected Content-Type.".to_string();
                        tracing::warn!("{message}");
                        return Err(TransportError::FailedToOpenSSEStream(message));
                    }

                    return Ok(response);
                }

                Err(error) => {
                    match error {
                        #[cfg(any(
                            feature = "sse-client-reqwest",
                            feature = "streamable-http-client-reqwest"
                        ))]
                        crate::error::TransportError::HttpConnection(_) => {}
                        crate::error::TransportError::Http(status_code) => match status_code {
                            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
                                return Err(crate::error::TransportError::FailedToOpenSSEStream(
                                    format!("Not supported (code: {status_code})"),
                                ));
                            }
                            other => {
                                tracing::warn!(
                                    "Failed to open SSE stream: {error} (code: {other})"
                                );
                            }
                        },
                        error => {
                            return Err(error); // return the error where the retry wont help
                        }
                    }

                    if retry_count >= self.max_retries {
                        tracing::warn!("Max retries ({}) reached, giving up", self.max_retries);
                        return Err(error);
                    }
                    retry_count += 1;
                    time::sleep(self.retry_delay).await;
                    continue;
                }
            };
        }
    }

    #[allow(dead_code)]
    pub(crate) async fn run_standalone(
        &mut self,
        cancellation_token: &CancellationToken,
        custom_headers: &Option<HeaderMap>,
        response: HttpResponse,
    ) -> TransportResult<()> {
        let mut retry_count = 0;
        let mut stream_parser = SseParser::new(self.max_line_length);
        let mut _last_event_id: Option<EventId> = None;
        // SSE `retry:` field overrides configured retry_delay (SEP-1699)
        let mut sse_retry_delay: Option<Duration> = None;

        let mut response = Some(response);

        // Main loop for reconnection attempts
        loop {
            // Check for cancellation before attempting connection
            if cancellation_token.is_cancelled() {
                tracing::debug!("Standalone StreamableHttp cancelled.");
                return Err(TransportError::Cancelled(
                    crate::utils::CancellationError::ChannelClosed,
                ));
            }

            // use initially passed response, otherwise try to make a new sse connection
            let response = match response.take() {
                Some(response) => response,
                None => {
                    tracing::debug!(
                        "Reconnecting to SSE stream... (try {} of {})",
                        retry_count,
                        self.max_retries
                    );
                    self.make_standalone_stream_connection(
                        cancellation_token,
                        custom_headers,
                        _last_event_id.clone(),
                    )
                    .await?
                }
            };

            stream_parser.reset();

            // Create a stream from the response bytes
            let mut stream = response.into_body().into_stream();

            // Inner loop for processing stream chunks
            loop {
                let next_chunk = tokio::select! {
                    // Wait for the next stream chunk
                    chunk = stream.next() => {
                        match chunk {
                            Some(chunk) => chunk,
                            None => {
                                // Server gracefully closed the stream. SEP-1699: the
                                // standalone SSE channel is long-lived, so we should
                                // reconnect with Last-Event-ID for resumability rather
                                // than terminate the channel.
                                tracing::debug!(
                                    "Standalone SSE stream closed by server, reconnecting (last_event_id={:?}, retry={:?})",
                                    _last_event_id,
                                    sse_retry_delay
                                );
                                if retry_count >= self.max_retries {
                                    return Err(TransportError::Internal(
                                        "Stream has ended; max reconnect retries reached".to_string()
                                    ));
                                }
                                retry_count += 1;
                                let delay = sse_retry_delay.unwrap_or(self.retry_delay);
                                time::sleep(delay).await;
                                break; // Break inner loop to reconnect
                            }
                        }
                    }
                    // Wait for cancellation
                    _ = cancellation_token.cancelled() => {
                        return Err(TransportError::Cancelled(
                            crate::utils::CancellationError::ChannelClosed,
                        ));
                    }
                };

                match next_chunk {
                    Ok(bytes) => {
                        stream_parser.push(bytes);

                        while let Some(event) = stream_parser.next_event() {
                            if let Some(retry_ms) = event.retry {
                                sse_retry_delay = Some(Duration::from_millis(retry_ms));
                            }
                            apply_event_id(&mut _last_event_id, event.id);
                            if let Some(bytes) = event.data {
                                if self.read_tx.send(bytes).await.is_err() {
                                    tracing::error!(
                                        "Readable stream closed, shutting down MCP task"
                                    );
                                    return Err(TransportError::SendFailure(
                                        "Failed to send message: stream closed".to_string(),
                                    ));
                                }
                            }
                        }
                        retry_count = 0; // Reset retry count on successful chunk
                    }
                    Err(error) => {
                        if retry_count >= self.max_retries {
                            tracing::error!("Error reading stream: {error}");
                            tracing::warn!("Max retries ({}) reached, giving up", self.max_retries);
                            return Err(error);
                        }

                        tracing::debug!(
                            "The standalone SSE stream encountered an error: '{}'",
                            error
                        );
                        retry_count += 1;
                        // Honor SSE `retry:` field if present (SEP-1699)
                        let delay = sse_retry_delay.unwrap_or(self.retry_delay);
                        time::sleep(delay).await;
                        break; // Break inner loop to reconnect
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "streamable-http-client-reqwest"))]
mod tests {
    use super::*;
    use crate::utils::CancellationTokenSource;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn test_streamable_http_drops_oversized_event_and_recovers() {
        let mock_server = MockServer::builder().start().await;
        let body = format!("{}\n\ndata: ok\n\n", "x".repeat(100));

        Mock::given(method("POST"))
            .and(path("/mcp"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(body, "text/event-stream")
                    .append_header("Connection", "close"),
            )
            .expect(1)
            .mount(&mock_server)
            .await;

        let (read_tx, mut read_rx) = mpsc::channel::<Bytes>(8);
        let mut stream = StreamableHttpStream {
            client: Arc::new(reqwest::Client::new()),
            mcp_url: format!("{}/mcp", mock_server.uri()),
            max_retries: 0,
            retry_delay: Duration::from_millis(10),
            read_tx,
            session_id: Arc::new(RwLock::new(None)),
            max_line_length: 32,
        };

        let (cancellation_source, cancellation_token) = CancellationTokenSource::new();
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            stream.run("{}".to_string(), &cancellation_token, &None),
        )
        .await
        .expect("run timed out");

        let _ = cancellation_source.cancel();

        result.expect("streamable HTTP run failed");

        let received = tokio::time::timeout(Duration::from_secs(1), read_rx.recv())
            .await
            .expect("timed out waiting for data")
            .expect("data channel closed");

        assert_eq!(received.as_ref(), b"ok\n");
    }

    async fn run_streamable_once(body: &str) -> (TransportResult<()>, Option<Bytes>) {
        let mock_server = MockServer::builder().start().await;

        Mock::given(method("POST"))
            .and(path("/mcp"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(body.as_bytes(), "text/event-stream")
                    .append_header("Connection", "close"),
            )
            .expect(1)
            .mount(&mock_server)
            .await;

        let (read_tx, mut read_rx) = mpsc::channel::<Bytes>(8);
        let mut stream = StreamableHttpStream {
            client: Arc::new(reqwest::Client::new()),
            mcp_url: format!("{}/mcp", mock_server.uri()),
            max_retries: 0,
            retry_delay: Duration::from_millis(10),
            read_tx,
            session_id: Arc::new(RwLock::new(None)),
            max_line_length: 1024 * 1024,
        };

        let (cancellation_source, cancellation_token) = CancellationTokenSource::new();
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            stream.run("{}".to_string(), &cancellation_token, &None),
        )
        .await
        .expect("run timed out");

        let _ = cancellation_source.cancel();

        let received = tokio::time::timeout(Duration::from_secs(1), read_rx.recv())
            .await
            .ok()
            .flatten();

        (result, received)
    }

    #[tokio::test]
    async fn test_streamable_http_accepts_crlf_sse() {
        let body = "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\r\n\r\n";
        let (result, received) = run_streamable_once(body).await;

        result.expect("streamable HTTP run failed");
        assert_eq!(
            received.as_deref(),
            Some(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n".as_ref())
        );
    }

    #[tokio::test]
    async fn test_streamable_http_accepts_cr_only_sse() {
        let body = "event: message\rdata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\r\r";
        let (result, received) = run_streamable_once(body).await;

        result.expect("streamable HTTP run failed");
        assert_eq!(
            received.as_deref(),
            Some(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n".as_ref())
        );
    }

    #[tokio::test]
    async fn test_streamable_http_accepts_no_space_fields() {
        let body = "event:message\r\ndata:{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\r\n\r\n";
        let (result, received) = run_streamable_once(body).await;

        result.expect("streamable HTTP run failed");
        assert_eq!(
            received.as_deref(),
            Some(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n".as_ref())
        );
    }

    #[tokio::test]
    async fn test_streamable_http_priming_event_with_crlf() {
        let body = concat!(
            "id: 1\r\nretry: 500\r\n\r\n",
            "event: message\r\n",
            "data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\r\n\r\n"
        );
        let (result, received) = run_streamable_once(body).await;

        result.expect("streamable HTTP run failed");
        assert_eq!(
            received.as_deref(),
            Some(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n".as_ref())
        );
    }

    #[test]
    fn test_apply_event_id_sets_non_empty_id() {
        let mut last = None;

        assert!(apply_event_id(&mut last, Some("event-1".to_string())));
        assert_eq!(last.as_deref(), Some("event-1"));
    }

    #[test]
    fn test_apply_event_id_resets_on_empty_id() {
        let mut last = Some("event-1".to_string());

        assert!(!apply_event_id(&mut last, Some(String::new())));
        assert!(last.is_none());
    }

    #[test]
    fn test_apply_event_id_leaves_missing_id_unchanged() {
        let mut last = Some("event-1".to_string());

        assert!(!apply_event_id(&mut last, None));
        assert_eq!(last.as_deref(), Some("event-1"));
    }
}
