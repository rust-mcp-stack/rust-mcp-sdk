use crate::auth::AuthInfo;
use crate::mcp_http::types::GenericBody;
use crate::mcp_http::{McpAppState, McpHttpError, McpHttpResult};
use crate::schema::schema_utils::{ClientMessage, SdkError};
use crate::stateless::{status_for_rpc_error_code, StatelessResponse, StatelessServerState};
#[cfg(feature = "server")]
use crate::{
    mcp_runtimes::server_runtime::DEFAULT_STREAM_ID,
    mcp_server::{server_runtime, ServerRuntime},
    mcp_traits::{IdGenerator, McpServerHandler},
};
use bytes::{Bytes, BytesMut};
use futures::stream;
use http::{
    header::{CONNECTION, CONTENT_TYPE},
    StatusCode,
};
use http_body::Frame;
use http_body_util::{BodyExt, Full, StreamBody};
use rust_mcp_transport::{EventId, SessionId, SseEvent, SseTransport, StreamId};
#[cfg(feature = "server-auth")]
use serde_json::Map;
use serde_json::Value;
use std::sync::Arc;
use tokio::io::{duplex, AsyncBufReadExt, BufReader};
use tokio_stream::StreamExt;

// Default Server-Sent Events (SSE) endpoint path
pub const DEFAULT_SSE_ENDPOINT: &str = "/sse";
// Default MCP Messages endpoint path
pub const DEFAULT_MESSAGES_ENDPOINT: &str = "/messages";
// Default Streamable HTTP endpoint path
pub const DEFAULT_STREAMABLE_HTTP_ENDPOINT: &str = "/mcp";
const DUPLEX_BUFFER_SIZE: usize = 8192;

/// Creates an initial SSE event that returns the messages endpoint
///
/// Constructs an SSE event containing the messages endpoint URL with the session ID.
///
/// # Arguments
/// * `session_id` - The session identifier for the client
///
/// # Returns
/// * `Result<Event, Infallible>` - The constructed SSE event, infallible
#[cfg(feature = "server-sse")]
fn initial_sse_event(endpoint: &str) -> Result<Bytes, McpHttpError> {
    Ok(SseEvent::default()
        .with_event("endpoint")
        .with_data(endpoint.to_string())
        .as_bytes())
}

#[cfg(feature = "server-auth")]
pub use crate::auth::url_base;

/// Parse a `WWW-Authenticate` header with Bearer-style key/value parameters
/// into a JSON object (`serde_json::Map`).
///
/// `Bearer` challenges are preferred; when none is present every challenge is
/// scanned, preserving behavior for scheme-less and single-challenge headers.
#[cfg(feature = "server-auth")]
fn parse_www_authenticate(header: &str) -> Option<Map<String, Value>> {
    let challenges = crate::auth::parse_auth_challenges(header);

    let mut result: Option<Map<String, Value>> = None;

    for challenge in crate::auth::select_challenges(&challenges) {
        for (key, raw_value) in challenge.auth_params() {
            let value = crate::auth::unquote_header_value(raw_value);

            // First value wins for duplicate names.
            let map = result.get_or_insert_with(Map::new);
            map.entry(key.to_ascii_lowercase())
                .or_insert(Value::String(value));
        }
    }

    result
}

#[cfg(feature = "server-auth")]
fn www_authenticate_error(www_authenticate: &str) -> Option<String> {
    let map = parse_www_authenticate(www_authenticate)?;
    if let Some(Value::String(s)) = map.get("error_description") {
        return Some(s.clone());
    }
    if let Some(Value::String(s)) = map.get("error") {
        return Some(s.clone());
    }

    let values: Vec<&str> = map
        .values()
        .filter_map(|v| match v {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    if values.is_empty() {
        None
    } else {
        Some(values.join(", "))
    }
}

/// Derive the most meaningful error message from a `WWW-Authenticate` header
/// and an already-read response body.
///
/// Extraction order:
/// 1. If the `WWW-Authenticate` header exists and contains a Bearer error:
///    - Return `error_description` if present
///    - Else return `error` if present
///    - Else join all string values in the header
/// 2. Otherwise return the response body, falling back to `default_message`.
#[cfg(feature = "server-auth")]
pub fn error_message_from_parts(
    www_authenticate: &str,
    body: Option<&str>,
    default_message: &str,
) -> String {
    www_authenticate_error(www_authenticate)
        .unwrap_or_else(|| body.unwrap_or(default_message).to_owned())
}

/// Extract the most meaningful error message from an HTTP response.
/// This is useful for handling OAuth2 / OpenID Connect Bearer errors.
#[cfg(feature = "server-auth-remote")]
pub async fn error_message_from_response(
    response: reqwest::Response,
    default_message: &str,
) -> String {
    let www_authenticate = response
        .headers()
        .get_all(http::header::WWW_AUTHENTICATE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect::<Vec<_>>()
        .join(", ");

    if let Some(message) = www_authenticate_error(&www_authenticate) {
        return message;
    }

    response
        .text()
        .await
        .unwrap_or_else(|_| default_message.to_owned())
}

#[cfg(feature = "server")]
async fn create_sse_stream(
    runtime: Arc<ServerRuntime>,
    session_id: SessionId,
    state: Arc<McpAppState>,
    payload: Option<&str>,
    standalone: bool,
    _last_event_id: Option<EventId>,
) -> McpHttpResult<http::Response<GenericBody>> {
    let payload_string = payload.map(|p| p.to_string());

    let payload_contains_request = payload_string
        .as_ref()
        .map(|json_str| contains_request(json_str))
        .unwrap_or(Ok(false));
    let Ok(payload_contains_request) = payload_contains_request else {
        return error_response(StatusCode::BAD_REQUEST, SdkError::parse_error());
    };

    // readable stream of string to be used in transport
    let (read_tx, read_rx) = duplex(DUPLEX_BUFFER_SIZE);
    // writable stream to deliver message to the client
    let (write_tx, write_rx) = duplex(DUPLEX_BUFFER_SIZE);

    let _session_id = Arc::new(session_id);
    let stream_id: Arc<StreamId> = if standalone {
        Arc::new(DEFAULT_STREAM_ID.to_string())
    } else {
        Arc::new(state.stream_id_gen.generate())
    };

    let transport = SseTransport::<ClientMessage>::new(
        read_rx,
        write_tx,
        read_tx,
        Arc::clone(&state.transport_options),
    )
    .map_err(|err| McpHttpError::TransportError(err.to_string()))?;
    let transport = Arc::new(transport);

    let ping_interval = state.ping_interval;
    let runtime_clone = Arc::clone(&runtime);
    let stream_id_clone = stream_id.clone();
    let transport_clone = transport.clone();
    let transport_for_remove: crate::mcp_runtimes::server_runtime::TransportType =
        transport.clone();

    // Register long-lived `subscriptions/listen` streams so graceful shutdown
    // can close them; reject new listen streams at the configured ceiling.
    let is_listen = payload_string
        .as_deref()
        .map(is_listen_request)
        .unwrap_or(false);
    if is_listen && !state.register_listen_stream(transport.clone()).await {
        tracing::warn!("listen-stream ceiling reached; rejecting subscriptions/listen");
        let body = Full::new(Bytes::from(
            r#"{"jsonrpc":"2.0","error":{"code":-32603,"message":"Too many active subscription streams"}}"#,
        ))
        .map_err(|err| -> McpHttpError { match err {} })
        .boxed();
        let response = http::Response::builder()
            .status(StatusCode::TOO_MANY_REQUESTS)
            .header(CONTENT_TYPE, "application/json")
            .body(body)
            .map_err(|err| McpHttpError::HttpError(err.to_string()))?;
        return Ok(response);
    }

    //Start the server runtime
    tokio::spawn(async move {
        match runtime_clone
            .start_stream(
                transport_clone,
                &stream_id_clone,
                ping_interval,
                payload_string,
                is_listen,
            )
            .await
        {
            Ok(_) => tracing::trace!("stream {} exited gracefully.", &stream_id_clone),
            Err(err) => tracing::info!("stream {} exited with error : {}", &stream_id_clone, err),
        }
        let _ = runtime
            .remove_transport(&stream_id_clone, &transport_for_remove)
            .await;
        if is_listen {
            state.unregister_listen_stream(&transport_for_remove).await;
        }
    });

    // Construct SSE stream
    let mut reader = BufReader::new(write_rx);

    // Peek at the first outgoing message so JSON-RPC errors map to the
    // HTTP status SEP-2575 prescribes (e.g. -32601 → 404, -32602 → 400).
    // Notifications (no request in the payload) produce no response message
    // and are answered with 202 Accepted as before.
    let mut first_line: Option<String> = None;
    let mut status_code = if payload_contains_request {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    if payload_contains_request {
        let mut line = String::new();
        match reader.read_line(&mut line).await {
            Ok(0) => {} // EOF before any message
            Ok(_) => {
                let trimmed = line.trim_end_matches('\n').to_owned();
                if let Some(code) = rpc_error_code_in_payload(&trimmed) {
                    status_code = status_for_rpc_error_code(code);
                }
                first_line = Some(trimmed);
            }
            Err(_) => {}
        }
    }

    // send outgoing messages from server to the client over the sse stream
    let message_stream = stream::unfold((first_line, reader), move |(mut pending, mut reader)| {
        async move {
            let trimmed_line = if let Some(line) = pending.take() {
                line
            } else {
                let mut line = String::new();
                match reader.read_line(&mut line).await {
                    Ok(0) => return None, // EOF
                    Ok(_) => line.trim_end_matches('\n').to_owned(),
                    Err(e) => return Some((Err(e), (pending, reader))),
                }
            };

            // empty sse comment to keep-alive
            if is_empty_sse_message(&trimmed_line) {
                return Some((Ok(SseEvent::default().as_bytes()), (pending, reader)));
            }

            let event = SseEvent::default().with_data(trimmed_line).as_bytes();

            Some((Ok(event), (pending, reader)))
        }
    });

    // create a stream body
    let streaming_body: GenericBody =
        http_body_util::BodyExt::boxed(StreamBody::new(message_stream.map(|res| {
            res.map(Frame::data)
                .map_err(|err: std::io::Error| McpHttpError::HttpError(err.to_string()))
        })));

    let response = http::Response::builder()
        .status(status_code)
        .header(CONTENT_TYPE, "text/event-stream")
        .header(CONNECTION, "keep-alive")
        .header("X-Accel-Buffering", "no")
        .body(streaming_body)
        .map_err(|err| McpHttpError::HttpError(err.to_string()))?;

    Ok(response)
}

fn contains_request(json_str: &str) -> Result<bool, serde_json::Error> {
    let value: serde_json::Value = serde_json::from_str(json_str)?;
    match value {
        serde_json::Value::Object(obj) => Ok(obj.contains_key("id") && obj.contains_key("method")),
        serde_json::Value::Array(arr) => Ok(arr.iter().any(|item| {
            item.as_object()
                .map(|obj| obj.contains_key("id") && obj.contains_key("method"))
                .unwrap_or(false)
        })),
        _ => Ok(false),
    }
}

/// Returns `true` if the JSON payload is a `subscriptions/listen` request.
///
/// A listen request opens a long-lived SSE stream that has no natural end;
/// the transport registry tracks it so graceful shutdown can close it.
#[cfg(feature = "server")]
fn is_listen_request(json_str: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return false;
    };
    match value {
        serde_json::Value::Object(obj) => {
            obj.get("method").and_then(|m| m.as_str()) == Some("subscriptions/listen")
        }
        serde_json::Value::Array(arr) => arr.iter().any(|item| {
            item.as_object()
                .and_then(|obj| obj.get("method"))
                .and_then(|m| m.as_str())
                == Some("subscriptions/listen")
        }),
        _ => false,
    }
}

#[cfg(feature = "server")]
pub(crate) async fn process_incoming_message_return_parsed(
    state: Arc<McpAppState>,
    parsed: crate::stateless::http::ParsedJsonRpc,
    auth_info: Option<AuthInfo>,
) -> McpHttpResult<http::Response<GenericBody>> {
    let stateless_state = StatelessServerState::new(Arc::clone(&state.server_details))
        .with_auth_info(auth_info)
        .with_message_observer(state.message_observer.clone());

    let message = match parsed.into_message() {
        Ok(message) => message,
        Err(error) => {
            return stateless_response_to_http(crate::stateless::http::parse_error_response(
                &error,
            ));
        }
    };
    let response = crate::stateless::dispatch_mcp_server_message(
        state.handler.as_ref(),
        message,
        &stateless_state,
    )
    .await;
    stateless_response_to_http(response)
}

#[cfg(feature = "server")]
pub(crate) fn stateless_response_to_http(
    response: StatelessResponse,
) -> McpHttpResult<http::Response<GenericBody>> {
    let (status, content_type, body) = match response {
        StatelessResponse::Json { status, body } => (status, "application/json", body),
        StatelessResponse::Sse { status, events } => {
            let mut body = BytesMut::new();
            for event in events {
                body.extend_from_slice(&event);
            }
            (status, "text/event-stream", body.freeze())
        }
        StatelessResponse::Accepted => {
            return http::Response::builder()
                .status(StatusCode::ACCEPTED)
                .body(
                    Full::new(Bytes::new())
                        .map_err(|err| -> McpHttpError { match err {} })
                        .boxed(),
                )
                .map_err(|err| McpHttpError::HttpError(err.to_string()));
        }
        StatelessResponse::Error { status, body } => (status, "text/plain", body),
    };

    let body = Full::new(body)
        .map_err(|err| -> McpHttpError { match err {} })
        .boxed();
    http::Response::builder()
        .status(status)
        .header(CONTENT_TYPE, content_type)
        .body(body)
        .map_err(|err| McpHttpError::HttpError(err.to_string()))
}

#[cfg(feature = "server")]
pub(crate) async fn process_incoming_message(
    state: Arc<McpAppState>,
    payload: &str,
    auth_info: Option<AuthInfo>,
) -> McpHttpResult<http::Response<GenericBody>> {
    let session_id: SessionId = state.id_generator.generate();
    let h: Arc<dyn McpServerHandler> = state.handler.clone();
    let runtime: Arc<ServerRuntime> = server_runtime::create_server_instance(
        Arc::clone(&state.server_details),
        h,
        session_id.to_owned(),
        auth_info,
        state.message_observer.clone(),
        Some(state.listen_hub.clone()),
    );
    create_sse_stream(
        runtime.clone(),
        session_id,
        state.clone(),
        Some(payload),
        false,
        None,
    )
    .await
}

pub(crate) fn is_empty_sse_message(sse_payload: &str) -> bool {
    sse_payload.is_empty() || sse_payload.trim() == ":"
}

/// Best-effort extraction of the JSON-RPC error code from an outgoing
/// response payload (a raw JSON message), used to set the HTTP status of
/// single-shot and SSE responses.
#[cfg(feature = "server")]
pub(crate) fn rpc_error_code_in_payload(payload: &str) -> Option<i64> {
    let value: Value = serde_json::from_str(payload).ok()?;
    value
        .get("error")
        .and_then(|e| e.get("code"))
        .and_then(|c| c.as_i64())
}

pub fn error_response(
    status_code: StatusCode,
    error: SdkError,
) -> McpHttpResult<http::Response<GenericBody>> {
    let error_string = serde_json::to_string(&error).unwrap_or_default();
    let body = Full::new(Bytes::from(error_string))
        .map_err(|err| -> McpHttpError { match err {} })
        .boxed();

    http::Response::builder()
        .status(status_code)
        .header(CONTENT_TYPE, "application/json")
        .body(body)
        .map_err(|err| McpHttpError::HttpError(err.to_string()))
}

/// Like [`error_response`] but wraps the error in a JSON-RPC error envelope
/// (`{jsonrpc, id, error}`), echoing the rejected request's id as SEP-2575
/// requires for HTTP-level rejections.
#[cfg(feature = "server")]
pub fn jsonrpc_error_response(
    status_code: StatusCode,
    error: SdkError,
    request_id: Option<Value>,
) -> McpHttpResult<http::Response<GenericBody>> {
    let mut error_obj = serde_json::Map::new();
    error_obj.insert("code".to_string(), Value::from(error.code));
    error_obj.insert("message".to_string(), Value::from(error.message));
    if let Some(data) = error.data {
        error_obj.insert("data".to_string(), data);
    }
    let envelope = serde_json::json!({
        "jsonrpc": "2.0",
        "id": request_id.unwrap_or(Value::Null),
        "error": Value::Object(error_obj),
    });
    let error_string = serde_json::to_string(&envelope).unwrap_or_default();
    let body = Full::new(Bytes::from(error_string))
        .map_err(|err| -> McpHttpError { match err {} })
        .boxed();

    http::Response::builder()
        .status(status_code)
        .header(CONTENT_TYPE, "application/json")
        .body(body)
        .map_err(|err| McpHttpError::HttpError(err.to_string()))
}

#[cfg(feature = "server-sse")]
pub(crate) async fn handle_sse_connection(
    state: Arc<McpAppState>,
    sse_message_endpoint: Option<&str>,
    auth_info: Option<AuthInfo>,
) -> McpHttpResult<http::Response<GenericBody>> {
    let session_id: SessionId = state.id_generator.generate();

    let sse_message_endpoint = sse_message_endpoint.unwrap_or(DEFAULT_MESSAGES_ENDPOINT);
    let messages_endpoint =
        SseTransport::<ClientMessage>::message_endpoint(sse_message_endpoint, &session_id);

    // readable stream of string to be used in transport
    // writing string to read_tx will be received as messages inside the transport and messages will be processed
    let (read_tx, read_rx) = duplex(DUPLEX_BUFFER_SIZE);

    // writable stream to deliver message to the client
    let (write_tx, write_rx) = duplex(DUPLEX_BUFFER_SIZE);

    // / create a transport for sending/receiving messages
    let Ok(transport) = SseTransport::new(
        read_rx,
        write_tx,
        read_tx,
        Arc::clone(&state.transport_options),
    ) else {
        return Err(McpHttpError::TransportError(
            "Failed to create SSE transport".to_string(),
        ));
    };

    let h: Arc<dyn McpServerHandler> = state.handler.clone();
    // create a new server instance with unique session_id and
    let server: Arc<ServerRuntime> = server_runtime::create_server_instance(
        Arc::clone(&state.server_details),
        h,
        session_id.to_owned(),
        auth_info,
        state.message_observer.clone(),
        None,
    );

    tracing::info!("A new client joined : {}", session_id.to_owned());

    let ping_interval = state.ping_interval;

    // Start the server
    let server_for_stream = server.clone();
    tokio::spawn(async move {
        match server_for_stream
            .start_stream(
                Arc::new(transport),
                DEFAULT_STREAM_ID,
                ping_interval,
                None,
                false,
            )
            .await
        {
            Ok(_) => tracing::info!("server {} exited gracefully.", session_id.to_owned()),
            Err(err) => tracing::info!(
                "server {} exited with error : {}",
                session_id.to_owned(),
                err
            ),
        };
    });

    // Wait for the DEFAULT transport to be stored in `transport_map` before
    // returning the SSE response. The spawned `start_stream` task calls
    // `store_transport` asynchronously; blocking here prevents the client from
    // sending a follow-up request that needs a registered transport before it
    // is ready.
    server
        .wait_for_transport_ready(ping_interval)
        .await
        .map_err(|err| {
            McpHttpError::HttpError(format!("Failed waiting for transport readiness: {err}"))
        })?;

    // Initial SSE message to inform the client about the server's endpoint
    let initial_sse_event = stream::once(async move { initial_sse_event(&messages_endpoint) });

    // Construct SSE stream
    let reader = BufReader::new(write_rx);

    let message_stream = stream::unfold(reader, |mut reader| async move {
        let mut line = String::new();

        match reader.read_line(&mut line).await {
            Ok(0) => None, // EOF
            Ok(_) => {
                let trimmed_line = line.trim_end_matches('\n').to_owned();
                Some((
                    Ok(SseEvent::default().with_data(trimmed_line).as_bytes()),
                    reader,
                ))
            }
            Err(_) => None, // Err(e) => Some((Err(e), reader)),
        }
    });

    let stream = initial_sse_event.chain(message_stream);

    // create a stream body
    let streaming_body: GenericBody =
        http_body_util::BodyExt::boxed(StreamBody::new(stream.map(|res| res.map(Frame::data))));

    let response = http::Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/event-stream")
        .header(CONNECTION, "keep-alive")
        .header("X-Accel-Buffering", "no")
        .body(streaming_body)
        .map_err(|err| McpHttpError::HttpError(err.to_string()))?;

    Ok(response)
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::*;
    use crate::stateless::http::ParsedJsonRpc;
    use http::HeaderMap;

    async fn process_payload(
        state: Arc<McpAppState>,
        payload: &str,
        auth_info: Option<AuthInfo>,
    ) -> McpHttpResult<http::Response<GenericBody>> {
        match ParsedJsonRpc::parse(payload) {
            Ok(parsed) => process_incoming_message_return_parsed(state, parsed, auth_info).await,
            Err(error) => {
                stateless_response_to_http(crate::stateless::http::parse_error_response(&error))
            }
        }
    }

    fn validate_custom_headers(
        headers: &HeaderMap,
        payload: &str,
        state: &McpAppState,
    ) -> Option<(StatusCode, SdkError, Option<Value>)> {
        let parsed = ParsedJsonRpc::parse(payload).ok()?;
        crate::stateless::http::validate_custom_headers(headers, &parsed, &|tool_name| {
            state.handler.tool_header_annotations(tool_name)
        })
    }

    use crate::{
        id_generator::{FastIdGenerator, UuidGenerator},
        mcp_server::{ServerHandler, ToMcpServerHandler},
        mcp_traits::ServerDetails,
        schema::{Implementation, ServerCapabilities},
        tool_param_headers::ToolParamHeader,
    };
    use std::time::Duration;

    struct HeaderHandler;
    impl ServerHandler for HeaderHandler {
        fn tool_header_annotations(&self, _tool_name: &str) -> Vec<ToolParamHeader> {
            vec![
                ToolParamHeader {
                    param_name: "count".into(),
                    header_name: "Count".into(),
                },
                ToolParamHeader {
                    param_name: "flag".into(),
                    header_name: "Flag".into(),
                },
                ToolParamHeader {
                    param_name: "name".into(),
                    header_name: "Name".into(),
                },
            ]
        }
    }

    fn header_state() -> Arc<McpAppState> {
        Arc::new(McpAppState {
            id_generator: Arc::new(UuidGenerator {}),
            stream_id_gen: Arc::new(FastIdGenerator::new(Some("s_"))),
            server_details: Arc::new(ServerDetails {
                capabilities: ServerCapabilities::default(),
                instructions: None,
                meta: None,
                server_info: Implementation {
                    name: "s".to_string(),
                    title: None,
                    version: "0.1.0".to_string(),
                    description: None,
                    icons: vec![],
                    website_url: None,
                },
            }),
            handler: HeaderHandler.to_mcp_server_handler(),
            ping_interval: Duration::from_secs(15),
            transport_options: Arc::new(rust_mcp_transport::TransportOptions::default()),
            enable_json_response: false,
            message_observer: None,
            extensions: Arc::new(tokio::sync::RwLock::new(None)),
            active_listen_streams: Arc::new(tokio::sync::Mutex::new(Vec::new())),
            max_listen_streams: crate::mcp_http::DEFAULT_MAX_LISTEN_STREAMS,
            listen_hub: Default::default(),
        })
    }

    #[test]
    fn custom_headers_accept_integer_and_boolean_arguments() {
        let state = header_state();
        let payload = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"t","arguments":{"count":42,"flag":true,"name":"abc"}}}"#;
        let mut headers = HeaderMap::new();
        headers.insert("mcp-param-count", "42".parse().unwrap());
        headers.insert("mcp-param-flag", "true".parse().unwrap());
        headers.insert("mcp-param-name", "abc".parse().unwrap());
        let rejected = validate_custom_headers(&headers, payload, &state);
        assert!(
            rejected.is_none(),
            "valid headers rejected: {:?}",
            rejected.map(|r| r.1.message)
        );
    }

    #[test]
    fn custom_headers_reject_mismatched_integer_argument() {
        let state = header_state();
        let payload = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"t","arguments":{"count":42}}}"#;
        let mut headers = HeaderMap::new();
        headers.insert("mcp-param-count", "43".parse().unwrap());
        let rejected = validate_custom_headers(&headers, payload, &state);
        assert!(rejected.is_some());
    }

    fn count_check(body: &str, header: &str) -> bool {
        let state = header_state();
        let payload = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"t","arguments":{{"count":{body}}}}}}}"#
        );
        let mut headers = HeaderMap::new();
        headers.insert("mcp-param-count", header.parse().unwrap());
        validate_custom_headers(&headers, &payload, &state).is_none()
    }

    #[test]
    fn custom_headers_compare_numbers_numerically() {
        assert!(count_check("42.0", "42"));
        assert!(count_check("42", "42.0"));
        assert!(count_check("42", "42"));
        assert!(!count_check("42", "43"));
        assert!(!count_check("42", "abc"));
        assert!(!count_check("9007199254740992", "9007199254740993"));
        assert!(!count_check("9007199254740993", "9007199254740992.0"));
        assert!(!count_check("9007199254740992", "9007199254740993.0"));
        assert!(!count_check("9007199254740992", "9007199254740992.5"));
        assert!(count_check("9007199254740993", "9007199254740993"));
        assert!(count_check("1.5", "1.5"));
        assert!(count_check("1e2", "100"));
    }

    #[test]
    fn custom_headers_skip_null_argument() {
        let state = header_state();
        let payload = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"t","arguments":{"count":null}}}"#;
        let rejected = validate_custom_headers(&HeaderMap::new(), payload, &state);
        assert!(rejected.is_none());
    }

    #[test]
    fn custom_headers_reject_non_primitive_argument() {
        let state = header_state();
        let payload = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"t","arguments":{"count":[1,2]}}}"#;
        // Rejected as non-primitive even when no header was sent.
        let rejected =
            validate_custom_headers(&HeaderMap::new(), payload, &state).expect("rejected");
        assert_eq!(rejected.0, StatusCode::BAD_REQUEST);
        assert!(rejected.1.message.contains("not a primitive"));

        let mut headers = HeaderMap::new();
        headers.insert("mcp-param-count", "".parse().unwrap());
        let rejected = validate_custom_headers(&headers, payload, &state).expect("rejected");
        assert_eq!(rejected.0, StatusCode::BAD_REQUEST);
        assert!(rejected.1.message.contains("not a primitive"));
    }

    #[test]
    fn is_listen_request_detects_listen() {
        let listen = r#"{"jsonrpc":"2.0","id":1,"method":"subscriptions/listen","params":{}}"#;
        assert!(is_listen_request(listen));
    }

    #[test]
    fn is_listen_request_rejects_other_methods() {
        let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{}}"#;
        assert!(!is_listen_request(call));

        let discover = r#"{"jsonrpc":"2.0","id":2,"method":"server/discover","params":{}}"#;
        assert!(!is_listen_request(discover));
    }

    #[test]
    fn is_listen_request_handles_batch() {
        let batch = r#"[{"jsonrpc":"2.0","id":1,"method":"tools/list"},{"jsonrpc":"2.0","id":2,"method":"subscriptions/listen"}]"#;
        assert!(is_listen_request(batch));
    }

    #[test]
    fn is_listen_request_handles_invalid_json() {
        assert!(!is_listen_request("not json"));
    }

    #[tokio::test]
    async fn json_response_mode_notification_is_accepted() {
        let response = process_payload(
            header_state(),
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#,
            None,
        )
        .await
        .expect("response");
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        assert!(body.is_empty());
    }

    #[tokio::test]
    async fn json_response_mode_returns_json_result() {
        let response = process_payload(
            header_state(),
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
            None,
        )
        .await
        .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/json")
        );
        let value: Value = serde_json::from_slice(
            &response
                .into_body()
                .collect()
                .await
                .expect("body")
                .to_bytes(),
        )
        .expect("valid JSON");
        assert_eq!(value["id"], 1);
        assert_eq!(value["result"]["resultType"], "complete");
    }
}

#[cfg(all(test, feature = "server-auth"))]
mod www_authenticate_tests {
    use super::*;

    #[test]
    fn error_message_prefers_bearer_error_description() {
        let h = r#"Bearer error="invalid_token", error_description="expired""#;
        assert_eq!(
            error_message_from_parts(h, Some("body"), "default"),
            "expired"
        );
    }

    #[test]
    fn error_message_falls_back_to_body_then_default() {
        assert_eq!(
            error_message_from_parts("", Some("body"), "default"),
            "body"
        );
        assert_eq!(error_message_from_parts("", None, "default"), "default");
        assert_eq!(
            error_message_from_parts("Bearer", Some("body"), "default"),
            "body"
        );
    }

    #[test]
    fn keeps_commas_inside_quoted_values() {
        let h =
            r#"Bearer error="invalid_token", error_description="The token expired, sign in again""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["error"], "invalid_token");
        assert_eq!(map["error_description"], "The token expired, sign in again");
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn handles_escaped_quotes() {
        let h = r#"Bearer error_description="say \"hi, there\" now", error="x""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["error_description"], r#"say "hi, there" now"#);
        assert_eq!(map["error"], "x");
    }

    #[test]
    fn parses_multiple_and_unquoted_params() {
        let h = r#"Bearer realm="mcp", error=invalid_token, scope="a b""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["realm"], "mcp");
        assert_eq!(map["error"], "invalid_token");
        assert_eq!(map["scope"], "a b");
    }

    #[test]
    fn selects_bearer_challenge_when_basic_comes_first() {
        let h = r#"Basic realm="legacy", Bearer realm="mcp", error="invalid_token""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["realm"], "mcp");
        assert_eq!(map["error"], "invalid_token");
        assert!(!map.contains_key("Basic realm"));
    }

    #[test]
    fn bearer_params_do_not_come_from_the_basic_challenge() {
        let h = r#"Bearer realm="mcp", Basic realm="legacy", error="invalid_token""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["realm"], "mcp");
        assert!(!map.contains_key("error"));
    }

    #[test]
    fn parses_uppercase_bearer_scheme() {
        let h = r#"BEARER error="invalid_token""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["error"], "invalid_token");
    }

    #[test]
    fn parses_scheme_less_header() {
        let h = r#"scope="a b", error="x""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["scope"], "a b");
        assert_eq!(map["error"], "x");
    }

    #[test]
    fn first_duplicate_value_wins_in_the_map() {
        let h = r#"Bearer error="first", Bearer error="second""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["error"], "first");

        let h = r#"Bearer scope="first", scope="second""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["scope"], "first");
    }

    #[test]
    fn basic_only_header_keeps_working() {
        let h = r#"Basic realm="mcp", charset="UTF-8""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["realm"], "mcp");
        assert_eq!(map["charset"], "UTF-8");
    }

    #[test]
    fn quoted_equals_and_comma_are_preserved() {
        let h = r#"Bearer resource_metadata="https://x/?a=b,c=d", scope="mcp:read""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["resource_metadata"], "https://x/?a=b,c=d");
        assert_eq!(map["scope"], "mcp:read");
    }

    #[test]
    fn mixed_case_and_bws_keys_are_normalized() {
        let h = "Bearer Error = \"invalid_token\", Error_Description\t=\t\"expired\"";
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["error"], "invalid_token");
        assert_eq!(map["error_description"], "expired");
    }

    #[test]
    fn duplicate_keys_with_different_case_keep_first() {
        let h = r#"Bearer Scope="first", scope="second""#;
        let map = parse_www_authenticate(h).unwrap();
        assert_eq!(map["scope"], "first");
    }

    #[cfg(feature = "server-auth-remote")]
    #[tokio::test]
    async fn reads_bearer_from_all_header_lines() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(401)
                    .append_header("WWW-Authenticate", r#"Basic realm="legacy""#)
                    .append_header(
                        "WWW-Authenticate",
                        r#"Bearer ERROR = "invalid_token", Error_Description = "expired""#,
                    ),
            )
            .mount(&server)
            .await;

        let response = reqwest::get(server.uri()).await.expect("request");
        assert_eq!(
            error_message_from_response(response, "default").await,
            "expired"
        );
    }

    #[cfg(feature = "server-auth-remote")]
    #[tokio::test]
    async fn falls_back_to_response_body() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(401).set_body_string("body text"))
            .mount(&server)
            .await;

        let response = reqwest::get(server.uri()).await.expect("request");
        assert_eq!(
            error_message_from_response(response, "default").await,
            "body text"
        );
    }

    #[cfg(feature = "server-auth-remote")]
    #[test]
    fn error_message_uses_default_when_header_and_body_absent() {
        assert_eq!(error_message_from_parts("", None, "default"), "default");
    }
}
