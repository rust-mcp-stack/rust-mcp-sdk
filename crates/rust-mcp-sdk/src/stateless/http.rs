//! Runtime-free stateless HTTP service and shared request validation.

use super::stream::StreamState;
use super::{
    dispatch_message, jsonrpc_error_response_with_status, request_wants_streaming, stream_request,
    StatelessResponse, StatelessServerState, StatelessStreamResponse, SubscriptionHub,
};
use crate::auth::AuthInfo;
use crate::error::{McpSdkError, ProtocolErrorKind, SdkResult};
use crate::mcp_handlers::mcp_server_handler::ServerHandler;
use crate::mcp_traits::ServerDetails;
use crate::schema::{
    schema_utils::{ClientJsonrpcRequest, ClientMessage, SdkError},
    ProtocolVersion, RpcError, HEADER_MISMATCH, INVALID_PARAMS, UNSUPPORTED_PROTOCOL_VERSION,
};
use crate::tool_param_headers::ToolParamHeader;
use base64::Engine as _;
use bytes::Bytes;
use http::{header, HeaderMap, StatusCode};
use rust_mcp_transport::{MCP_METHOD_HEADER, MCP_NAME_HEADER, MCP_PROTOCOL_VERSION_HEADER};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::sync::{Arc, Mutex};

const PROTOCOL_VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";

/// Configuration for [`StatelessHttpService`].
#[derive(Debug, Clone)]
pub struct StatelessHttpConfig {
    /// Maximum accepted request body size in bytes.
    pub max_request_body_size: usize,
    /// When true, `Accept: application/json` alone is accepted instead of requiring
    /// both `application/json` and `text/event-stream`.
    pub allow_json_only_accept: bool,
}

impl Default for StatelessHttpConfig {
    fn default() -> Self {
        Self {
            max_request_body_size: 2 * 1024 * 1024,
            allow_json_only_accept: false,
        }
    }
}

/// Runtime-free stateless MCP `2026-07-28` HTTP service.
#[derive(Clone)]
pub struct StatelessHttpService {
    server_details: Arc<ServerDetails>,
    config: StatelessHttpConfig,
    subscription_hub: Option<Arc<SubscriptionHub>>,
}

impl StatelessHttpService {
    /// Creates a service with the given server details and configuration.
    pub fn new(server_details: Arc<ServerDetails>, config: StatelessHttpConfig) -> Self {
        Self {
            server_details,
            config,
            subscription_hub: None,
        }
    }

    /// Enables isolate-local `subscriptions/listen` streams backed by `hub`.
    pub fn with_subscription_hub(mut self, hub: Arc<SubscriptionHub>) -> Self {
        self.subscription_hub = Some(hub);
        self
    }

    /// Returns the service configuration.
    pub fn config(&self) -> &StatelessHttpConfig {
        &self.config
    }

    fn state_with_auth(&self, auth_info: Option<AuthInfo>) -> StatelessServerState {
        let state =
            StatelessServerState::new(Arc::clone(&self.server_details)).with_auth_info(auth_info);
        match &self.subscription_hub {
            Some(hub) => state.with_subscription_hub(Arc::clone(hub)),
            None => state,
        }
    }

    /// Handles one HTTP request and returns a stateless response.
    pub async fn handle<H: ServerHandler + ?Sized>(
        &self,
        request: http::Request<Bytes>,
        handler: &H,
        auth_info: Option<AuthInfo>,
    ) -> StatelessResponse {
        let (parts, body) = request.into_parts();
        match parts.method {
            http::Method::GET => sdk_error_json(
                StatusCode::METHOD_NOT_ALLOWED,
                SdkError::bad_request()
                    .with_message("GET is not supported in this protocol version"),
            ),
            http::Method::DELETE => sdk_error_json(
                StatusCode::METHOD_NOT_ALLOWED,
                SdkError::bad_request()
                    .with_message("DELETE is not supported in this protocol version"),
            ),
            http::Method::POST => {
                self.handle_post(&parts.headers, body, handler, auth_info)
                    .await
            }
            other => {
                let message =
                    format!("'{other}' is not a valid HTTP method for StreamableHTTP transport.");
                sdk_error_json(
                    StatusCode::METHOD_NOT_ALLOWED,
                    SdkError::bad_request().with_message(&message),
                )
            }
        }
    }

    /// Handles one HTTP request with an owned handler and live SSE streaming
    /// for requests that opt into notifications or `subscriptions/listen`.
    pub async fn handle_streaming<H: ServerHandler + 'static>(
        &self,
        request: http::Request<Bytes>,
        handler: H,
        auth_info: Option<AuthInfo>,
    ) -> StatelessStreamResponse {
        if request.method() != http::Method::POST {
            return StatelessStreamResponse::Response(
                self.handle(request, &handler, auth_info).await,
            );
        }

        let (parts, body) = request.into_parts();
        let message = match self.prepare_post(&parts.headers, body, &handler) {
            Ok(message) => message,
            Err(response) => return StatelessStreamResponse::Response(response),
        };

        match message {
            ClientMessage::Request(request) => {
                let is_listen = request.method() == "subscriptions/listen";
                let listen = is_listen && self.subscription_hub.is_some();
                let wants_stream = !is_listen
                    && match &request {
                        ClientJsonrpcRequest::Standard(request) => request_wants_streaming(request),
                        ClientJsonrpcRequest::Custom(_) => false,
                    };

                if !listen && !wants_stream {
                    let state = self.state_with_auth(auth_info);
                    return StatelessStreamResponse::Response(
                        dispatch_message(&handler, ClientMessage::Request(request), &state).await,
                    );
                }

                let state = self.state_with_auth(auth_info);
                let stream_state = Arc::new(Mutex::new(StreamState::new(listen)));
                let hub = if listen {
                    self.subscription_hub.clone()
                } else {
                    None
                };
                let stream = stream_request(handler, request, state, stream_state, listen, hub);
                StatelessStreamResponse::Stream {
                    status: StatusCode::OK,
                    stream,
                }
            }
            other => {
                let state = self.state_with_auth(auth_info);
                StatelessStreamResponse::Response(dispatch_message(&handler, other, &state).await)
            }
        }
    }

    async fn handle_post<H: ServerHandler + ?Sized>(
        &self,
        headers: &HeaderMap,
        body: Bytes,
        handler: &H,
        auth_info: Option<AuthInfo>,
    ) -> StatelessResponse {
        let message = match self.prepare_post(headers, body, handler) {
            Ok(message) => message,
            Err(response) => return response,
        };
        let state = self.state_with_auth(auth_info);
        dispatch_message(handler, message, &state).await
    }

    fn prepare_post<H: ServerHandler + ?Sized>(
        &self,
        headers: &HeaderMap,
        body: Bytes,
        handler: &H,
    ) -> Result<ClientMessage, StatelessResponse> {
        let max_size = self.config.max_request_body_size;
        if let Some(content_length) = headers
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
        {
            if content_length > max_size as u64 {
                return Err(plain_error(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "Request body too large",
                ));
            }
        }
        if body.len() > max_size {
            return Err(plain_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Request body too large",
            ));
        }

        let payload = match std::str::from_utf8(&body) {
            Ok(payload) => payload,
            Err(_) => {
                return Err(plain_error(
                    StatusCode::BAD_REQUEST,
                    "Request body must be valid UTF-8",
                ));
            }
        };

        if !valid_accept_header(headers, self.config.allow_json_only_accept) {
            return Err(sdk_error_json(
                StatusCode::NOT_ACCEPTABLE,
                SdkError::bad_request()
                    .with_message("Client must accept both application/json and text/event-stream"),
            ));
        }

        if !acceptable_content_type(headers) {
            return Err(sdk_error_json(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                SdkError::bad_request()
                    .with_message("Unsupported Media Type: Content-Type must be application/json"),
            ));
        }

        if let Err(parse_error) = validate_mcp_protocol_version_header(headers) {
            let message = format!("Bad Request: {parse_error}");
            return Err(sdk_error_json(
                StatusCode::BAD_REQUEST,
                SdkError::bad_request().with_message(&message),
            ));
        }

        let parsed = match ParsedJsonRpc::parse(payload) {
            Ok(parsed) => parsed,
            Err(error) => return Err(parse_error_response(&error)),
        };

        if !parsed.value().is_object() {
            return Err(jsonrpc_error_response_with_status(
                StatusCode::BAD_REQUEST,
                RpcError::invalid_request()
                    .with_message("Invalid request: expected a single JSON object"),
                None,
            ));
        }

        if let Some((status, error, request_id)) = validate_stateless_request(headers, &parsed) {
            return Err(sdk_error_envelope(status, error, request_id));
        }
        if let Some((status, error, request_id)) = validate_standard_headers(headers, &parsed) {
            return Err(sdk_error_envelope(status, error, request_id));
        }
        if let Some((status, error, request_id)) =
            validate_custom_headers(headers, &parsed, &|tool_name| {
                handler.tool_header_annotations(tool_name)
            })
        {
            return Err(sdk_error_envelope(status, error, request_id));
        }

        let raw_id = parsed.value().get("id").cloned();
        match parsed.into_message() {
            Ok(message) => Ok(message),
            Err(error) => {
                let mut sdk_error = SdkError::parse_error();
                sdk_error.message = "Parse Error".to_string();
                sdk_error.data = Some(serde_json::json!({ "details": error.to_string() }));
                Err(sdk_error_envelope(
                    StatusCode::BAD_REQUEST,
                    sdk_error,
                    raw_id,
                ))
            }
        }
    }
}

/// Parsed JSON-RPC request body shared by HTTP validation and dispatch.
#[derive(Debug, Clone)]
pub(crate) struct ParsedJsonRpc {
    value: Value,
}

impl ParsedJsonRpc {
    pub(crate) fn parse(payload: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(payload).map(|value| Self { value })
    }

    pub(crate) fn value(&self) -> &Value {
        &self.value
    }

    pub(crate) fn into_message(self) -> Result<ClientMessage, serde_json::Error> {
        serde_json::from_value(self.value)
    }
}

pub(crate) fn parse_error_response(error: &serde_json::Error) -> StatelessResponse {
    let mut sdk_error = SdkError::parse_error();
    sdk_error.message = "Parse Error".to_string();
    sdk_error.data = Some(serde_json::json!({ "details": error.to_string() }));
    sdk_error_envelope(StatusCode::BAD_REQUEST, sdk_error, None)
}

fn sdk_error_json(status: StatusCode, error: SdkError) -> StatelessResponse {
    let body = serde_json::to_vec(&error)
        .map(Bytes::from)
        .unwrap_or_else(|_| Bytes::from_static(br#"{"message":"Internal error"}"#));
    StatelessResponse::Json { status, body }
}

pub(crate) fn sdk_error_envelope(
    status: StatusCode,
    error: SdkError,
    request_id: Option<Value>,
) -> StatelessResponse {
    let mut error_obj = Map::new();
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
    let body = serde_json::to_vec(&envelope)
        .map(Bytes::from)
        .unwrap_or_else(|_| Bytes::from_static(br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Internal error"}}"#));
    StatelessResponse::Json { status, body }
}

fn plain_error(status: StatusCode, message: &'static str) -> StatelessResponse {
    StatelessResponse::Error {
        status,
        body: Bytes::from_static(message.as_bytes()),
    }
}

pub(crate) fn acceptable_content_type(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .split(',')
        .any(|value| value.trim().starts_with("application/json"))
}

pub(crate) fn valid_accept_header(headers: &HeaderMap, allow_json_only: bool) -> bool {
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let mut has_json = false;
    let mut has_event_stream = false;
    for media_type in accept.split(',').map(str::trim) {
        if media_type.starts_with("application/json") {
            has_json = true;
            if allow_json_only {
                return true;
            }
        } else if media_type.starts_with("text/event-stream") {
            has_event_stream = true;
        }
        if has_json && has_event_stream {
            return true;
        }
    }
    false
}

pub(crate) fn validate_mcp_protocol_version_header(headers: &HeaderMap) -> SdkResult<()> {
    let protocol_version = headers
        .get(MCP_PROTOCOL_VERSION_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if protocol_version.is_empty() {
        return Ok(());
    }
    if protocol_version
        .chars()
        .all(|c| matches!(c as u32, 0x21..=0x7E))
    {
        Ok(())
    } else {
        Err(McpSdkError::Protocol {
            kind: ProtocolErrorKind::IncompatibleVersion {
                requested: protocol_version.to_string(),
                current: ProtocolVersion::latest().to_string(),
            },
        })
    }
}

pub(crate) fn validate_stateless_request(
    headers: &HeaderMap,
    payload: &ParsedJsonRpc,
) -> Option<(StatusCode, SdkError, Option<Value>)> {
    let payload_json = payload.value();
    let method = payload_json.get("method").and_then(|m| m.as_str());
    method?;
    let request_id = payload_json.get("id").cloned();
    request_id.as_ref()?;

    let meta = payload_json.get("params").and_then(|p| p.get("_meta"));
    let mut missing: Vec<&str> = Vec::new();
    if meta
        .and_then(|m| m.get(PROTOCOL_VERSION_KEY))
        .and_then(|v| v.as_str())
        .is_none()
    {
        missing.push(PROTOCOL_VERSION_KEY);
    }
    if meta.and_then(|m| m.get(CLIENT_CAPABILITIES_KEY)).is_none() {
        missing.push(CLIENT_CAPABILITIES_KEY);
    }
    if !missing.is_empty() {
        return Some((
            StatusCode::BAD_REQUEST,
            SdkError {
                code: INVALID_PARAMS,
                message: format!("Invalid params: missing _meta keys: {}", missing.join(", ")),
                data: None,
            },
            request_id,
        ));
    }

    let meta_version = meta
        .and_then(|m| m.get(PROTOCOL_VERSION_KEY))
        .and_then(|v| v.as_str())
        .unwrap_or_default();

    if let Some(header_value) = headers
        .get(MCP_PROTOCOL_VERSION_HEADER)
        .and_then(|value| value.to_str().ok())
    {
        if header_value != meta_version {
            return Some((
                StatusCode::BAD_REQUEST,
                SdkError {
                    code: HEADER_MISMATCH,
                    message: format!(
                        "Protocol version mismatch: header declares '{header_value}' but request _meta declares '{meta_version}'"
                    ),
                    data: None,
                },
                request_id,
            ));
        }
    }

    if !crate::utils::is_supported_protocol_version(meta_version) {
        return Some((
            StatusCode::BAD_REQUEST,
            SdkError {
                code: UNSUPPORTED_PROTOCOL_VERSION,
                message: format!("Unsupported protocol version '{meta_version}'"),
                data: Some(serde_json::json!({
                    "supported": crate::utils::supported_protocol_versions(),
                    "requested": meta_version,
                })),
            },
            request_id,
        ));
    }

    None
}

pub(crate) fn validate_standard_headers(
    headers: &HeaderMap,
    payload: &ParsedJsonRpc,
) -> Option<(StatusCode, SdkError, Option<Value>)> {
    let payload_json = payload.value();
    let method = payload_json.get("method").and_then(|m| m.as_str())?;
    let request_id = payload_json.get("id").cloned();
    request_id.as_ref()?;

    let header_mismatch = |message: String| {
        Some((
            StatusCode::BAD_REQUEST,
            SdkError {
                code: HEADER_MISMATCH,
                message,
                data: None,
            },
            request_id.clone(),
        ))
    };

    let method_header = headers
        .get(MCP_METHOD_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim);

    match method_header {
        None => {
            return header_mismatch(format!(
                "Missing required Mcp-Method header for '{method}' request"
            ));
        }
        Some(header) if header != method => {
            return header_mismatch(format!(
                "Mcp-Method header '{header}' does not match request method '{method}'"
            ));
        }
        _ => {}
    }

    let target = match method {
        "tools/call" | "prompts/get" => payload_json
            .get("params")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str()),
        "resources/read" => payload_json
            .get("params")
            .and_then(|p| p.get("uri"))
            .and_then(|n| n.as_str()),
        "tasks/get" | "tasks/update" | "tasks/cancel" => payload_json
            .get("params")
            .and_then(|p| p.get("taskId"))
            .and_then(|n| n.as_str()),
        _ => None,
    };

    if let Some(target) = target {
        let name_header = headers
            .get(MCP_NAME_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::trim);
        match name_header {
            None => {
                return header_mismatch(format!(
                    "Missing required Mcp-Name header for '{method}' request targeting '{target}'"
                ));
            }
            Some(header) if header != target => {
                return header_mismatch(format!(
                    "Mcp-Name header '{header}' does not match request target '{target}'"
                ));
            }
            _ => {}
        }
    }

    None
}

pub(crate) fn validate_custom_headers<F>(
    headers: &HeaderMap,
    payload: &ParsedJsonRpc,
    tool_annotations: &F,
) -> Option<(StatusCode, SdkError, Option<Value>)>
where
    F: Fn(&str) -> Vec<ToolParamHeader> + ?Sized,
{
    let payload_json = payload.value();
    if payload_json.get("method").and_then(|m| m.as_str()) != Some("tools/call") {
        return None;
    }
    let request_id = payload_json.get("id").cloned();
    request_id.as_ref()?;

    let tool_name = payload_json
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())?;

    let annotations = tool_annotations(tool_name);
    if annotations.is_empty() {
        return None;
    }

    let empty = Map::new();
    let arguments = payload_json
        .get("params")
        .and_then(|p| p.get("arguments"))
        .and_then(|a| a.as_object())
        .unwrap_or(&empty);

    for annotation in &annotations {
        let Some(body_value) = arguments.get(&annotation.param_name) else {
            continue;
        };
        if body_value.is_null() {
            continue;
        }

        let body_str: Cow<'_, str> = match body_value {
            Value::String(s) => Cow::Borrowed(s.as_str()),
            Value::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            Value::Number(_) => Cow::Borrowed(""),
            _ => {
                return Some((
                    StatusCode::BAD_REQUEST,
                    SdkError {
                        code: HEADER_MISMATCH,
                        message: format!(
                            "Body argument '{}' is not a primitive and cannot be mirrored in Mcp-Param-{}",
                            annotation.param_name, annotation.header_name
                        ),
                        data: None,
                    },
                    request_id,
                ));
            }
        };

        let header_name = format!("mcp-param-{}", annotation.header_name.to_ascii_lowercase());
        let header_value = headers
            .get(&header_name)
            .and_then(|value| value.to_str().ok())
            .map(str::trim);

        let Some(header_value) = header_value else {
            return Some((
                StatusCode::BAD_REQUEST,
                SdkError {
                    code: HEADER_MISMATCH,
                    message: format!(
                        "Missing required Mcp-Param-{} header for tool '{tool_name}'; body argument '{}' is present",
                        annotation.header_name, annotation.param_name
                    ),
                    data: None,
                },
                request_id,
            ));
        };

        let expected: Cow<'_, str> = if let Some(b64) = header_value
            .strip_prefix("=?base64?")
            .and_then(|rest| rest.strip_suffix("?="))
        {
            match base64::engine::general_purpose::STANDARD.decode(b64) {
                Ok(decoded) => match String::from_utf8(decoded) {
                    Ok(value) => Cow::Owned(value),
                    Err(_) => {
                        return Some((
                            StatusCode::BAD_REQUEST,
                            SdkError {
                                code: HEADER_MISMATCH,
                                message: format!(
                                    "Invalid Base64+UTF-8 value in Mcp-Param-{} header",
                                    annotation.header_name
                                ),
                                data: None,
                            },
                            request_id,
                        ));
                    }
                },
                Err(_) => {
                    return Some((
                        StatusCode::BAD_REQUEST,
                        SdkError {
                            code: HEADER_MISMATCH,
                            message: format!(
                                "Invalid Base64 in Mcp-Param-{} header",
                                annotation.header_name
                            ),
                            data: None,
                        },
                        request_id,
                    ));
                }
            }
        } else {
            Cow::Borrowed(header_value)
        };

        let matches = match body_value {
            Value::Number(number) => number_matches_header(number, expected.as_ref()),
            _ => expected.as_ref() == body_str.as_ref(),
        };
        if !matches {
            return Some((
                StatusCode::BAD_REQUEST,
                SdkError {
                    code: HEADER_MISMATCH,
                    message: format!(
                        "Mcp-Param-{} value does not match body argument '{}'",
                        annotation.header_name, annotation.param_name
                    ),
                    data: None,
                },
                request_id,
            ));
        }
    }

    None
}

fn number_matches_header(number: &serde_json::Number, header: &str) -> bool {
    const TWO_POW_53: f64 = 9_007_199_254_740_992.0;
    let integral_header = || {
        header
            .parse::<f64>()
            .ok()
            .filter(|h| h.is_finite() && h.fract() == 0.0 && h.abs() < TWO_POW_53)
    };
    if let Some(i) = number.as_i64() {
        if let Ok(h) = header.parse::<i64>() {
            return i == h;
        }
        return integral_header().is_some_and(|h| h as i64 == i);
    }
    if let Some(u) = number.as_u64() {
        if let Ok(h) = header.parse::<u64>() {
            return u == h;
        }
        return integral_header().is_some_and(|h| h >= 0.0 && h as u64 == u);
    }
    match (number.as_f64(), header.parse::<f64>()) {
        (Some(b), Ok(h)) => h.is_finite() && b == h,
        _ => false,
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::schema::{
        Implementation, ListToolsResult, ListToolsResultCacheScope, PaginatedRequestParams,
        ProgressToken, ResourceUpdatedNotificationParams, ResultType, ServerCapabilities,
    };
    use crate::RequestContext;
    use http::{Method, Request};
    use serde_json::Value;

    trait TapHeaders {
        fn tap_headers<F: FnOnce(&mut http::HeaderMap)>(self, f: F) -> Self;
    }

    impl TapHeaders for http::Request<Bytes> {
        fn tap_headers<F: FnOnce(&mut http::HeaderMap)>(mut self, f: F) -> Self {
            f(self.headers_mut());
            self
        }
    }

    const META: &str = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}"#;

    struct PlainHandler;

    #[async_trait::async_trait]
    impl ServerHandler for PlainHandler {}

    struct TestHandler;

    #[async_trait::async_trait]
    impl ServerHandler for TestHandler {
        async fn handle_list_tools_request(
            &self,
            _params: Option<PaginatedRequestParams>,
            _context: &RequestContext,
            runtime: Arc<dyn crate::mcp_traits::McpServer>,
        ) -> std::result::Result<ListToolsResult, RpcError> {
            runtime
                .report_progress(
                    Some(ProgressToken::String("p1".to_string())),
                    1.0,
                    Some(1.0),
                    None,
                )
                .await
                .expect("progress");
            Ok(ListToolsResult {
                cache_scope: ListToolsResultCacheScope::Private,
                meta: None,
                next_cursor: None,
                result_type: ResultType::COMPLETE.to_string(),
                tools: Vec::new(),
                ttl_ms: 0,
            })
        }
    }

    fn make_service(
        allow_json_only_accept: bool,
        max_request_body_size: usize,
    ) -> StatelessHttpService {
        StatelessHttpService::new(
            Arc::new(ServerDetails {
                server_info: Implementation {
                    name: "http-test".to_string(),
                    version: "0.1.0".to_string(),
                    ..Implementation::default()
                },
                capabilities: ServerCapabilities::default(),
                instructions: None,
                meta: None,
            }),
            StatelessHttpConfig {
                max_request_body_size,
                allow_json_only_accept,
            },
        )
    }

    fn request(method: Method, body: &[u8]) -> http::Request<Bytes> {
        Request::builder()
            .method(method)
            .uri("http://localhost/mcp")
            .header(http::header::ACCEPT, "application/json, text/event-stream")
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(Bytes::copy_from_slice(body))
            .expect("request")
    }

    fn json_body(response: StatelessResponse) -> (StatusCode, Value) {
        let StatelessResponse::Json { status, body } = response else {
            panic!("expected JSON response");
        };
        (status, serde_json::from_slice(&body).expect("valid JSON"))
    }

    #[tokio::test]
    async fn handles_discover_and_not_found_method() {
        let handler = TestHandler;
        let service = make_service(false, 2 * 1024 * 1024);

        let discover =
            format!(r#"{{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{{{META}}}}}"#);
        let response = service
            .handle(
                request(Method::POST, discover.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "server/discover".parse().unwrap());
                }),
                &handler,
                None,
            )
            .await;
        let (status, value) = json_body(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
            "http-test"
        );

        let missing =
            format!(r#"{{"jsonrpc":"2.0","id":2,"method":"custom/missing","params":{{{META}}}}}"#);
        let response = service
            .handle(
                request(Method::POST, missing.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "custom/missing".parse().unwrap());
                }),
                &handler,
                None,
            )
            .await;
        let (status, value) = json_body(response);
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["id"], 2);
        assert_eq!(value["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn enforces_transport_and_body_limits() {
        let handler = TestHandler;
        let service = make_service(false, 16);

        let get = service
            .handle(request(Method::GET, b""), &handler, None)
            .await;
        let (status, value) = json_body(get);
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert!(value["message"]
            .as_str()
            .unwrap()
            .contains("GET is not supported"));

        let invalid_utf8 = service
            .handle(request(Method::POST, &[0xff, 0xfe]), &handler, None)
            .await;
        let StatelessResponse::Error { status, body } = invalid_utf8 else {
            panic!("expected plain error");
        };
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.as_ref(), b"Request body must be valid UTF-8");

        let oversized = service
            .handle(request(Method::POST, &[b'a'; 17]), &handler, None)
            .await;
        let StatelessResponse::Error { status, body } = oversized else {
            panic!("expected plain error");
        };
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(body.as_ref(), b"Request body too large");

        let mut too_long_header = request(Method::POST, b"{}");
        too_long_header
            .headers_mut()
            .insert("content-length", "17".parse().unwrap());
        let response = service.handle(too_long_header, &handler, None).await;
        let StatelessResponse::Error { status, .. } = response else {
            panic!("expected plain error");
        };
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn validates_headers_and_stateless_meta() {
        let handler = PlainHandler;
        let service = make_service(false, 2 * 1024 * 1024);

        let mut missing_accept = request(Method::POST, b"{}");
        missing_accept.headers_mut().remove(http::header::ACCEPT);
        let response = service.handle(missing_accept, &handler, None).await;
        let (status, value) = json_body(response);
        assert_eq!(status, StatusCode::NOT_ACCEPTABLE);
        assert!(value["message"]
            .as_str()
            .unwrap()
            .contains("must accept both application/json and text/event-stream"));

        let mut bad_content_type = request(Method::POST, b"{}");
        bad_content_type
            .headers_mut()
            .insert(http::header::CONTENT_TYPE, "text/plain".parse().unwrap());
        let response = service.handle(bad_content_type, &handler, None).await;
        let (status, _) = json_body(response);
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

        let body =
            format!(r#"{{"jsonrpc":"2.0","id":3,"method":"server/discover","params":{{{META}}}}}"#);
        let response = service
            .handle(
                request(Method::POST, body.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "server/discover".parse().unwrap());
                }),
                &handler,
                None,
            )
            .await;
        let (status, _value) = json_body(response);
        assert_eq!(status, StatusCode::OK);

        let invalid = service
            .handle(request(Method::POST, b"{"), &handler, None)
            .await;
        let (status, value) = json_body(invalid);
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(value["id"], Value::Null);
        assert_eq!(value["error"]["code"], -32700);

        let missing_meta = r#"{"jsonrpc":"2.0","id":4,"method":"tools/list","params":{}}"#;
        let response = service
            .handle(
                request(Method::POST, missing_meta.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "tools/list".parse().unwrap());
                }),
                &handler,
                None,
            )
            .await;
        let (status, value) = json_body(response);
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(value["id"], 4);
        assert_eq!(value["error"]["code"], -32602);

        let mut json_only = request(Method::POST, b"{}");
        json_only
            .headers_mut()
            .insert(http::header::ACCEPT, "application/json".parse().unwrap());
        let response = make_service(false, 2 * 1024 * 1024)
            .handle(json_only, &handler, None)
            .await;
        let (status, _) = json_body(response);
        assert_eq!(status, StatusCode::NOT_ACCEPTABLE);

        let mut json_only = request(Method::POST, b"{}");
        json_only
            .headers_mut()
            .insert(http::header::ACCEPT, "application/json".parse().unwrap());
        let response = make_service(true, 2 * 1024 * 1024)
            .handle(json_only, &handler, None)
            .await;
        // Parses as an empty JSON object; header validation rejects it as invalid request,
        // not as an unacceptable Accept header.
        let (status, _) = json_body(response);
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn dispatches_notifications_and_progress_sse() {
        let handler = TestHandler;
        let service = make_service(false, 2 * 1024 * 1024);

        let notification = request(
            Method::POST,
            br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#,
        );
        let response = service.handle(notification, &handler, None).await;
        assert_eq!(response, StatelessResponse::Accepted);

        let body =
            format!(r#"{{"jsonrpc":"2.0","id":5,"method":"tools/list","params":{{{META}}}}}"#);
        let response = service
            .handle(
                request(Method::POST, body.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "tools/list".parse().unwrap());
                }),
                &handler,
                None,
            )
            .await;
        let StatelessResponse::Sse { status, events } = response else {
            panic!("expected SSE response");
        };
        assert_eq!(status, StatusCode::OK);
        assert_eq!(events.len(), 2);
        assert!(std::str::from_utf8(&events[0])
            .unwrap()
            .contains("notifications/progress"));
        assert!(std::str::from_utf8(&events[1])
            .unwrap()
            .contains("\"resultType\":\"complete\""));
    }

    fn empty_tools_result() -> ListToolsResult {
        ListToolsResult {
            cache_scope: ListToolsResultCacheScope::Private,
            meta: None,
            next_cursor: None,
            result_type: ResultType::COMPLETE.to_string(),
            tools: Vec::new(),
            ttl_ms: 0,
        }
    }

    struct StreamingProgressHandler {
        gate: Arc<tokio::sync::Notify>,
    }

    #[async_trait::async_trait]
    impl ServerHandler for StreamingProgressHandler {
        async fn handle_list_tools_request(
            &self,
            _params: Option<PaginatedRequestParams>,
            _context: &RequestContext,
            runtime: Arc<dyn crate::mcp_traits::McpServer>,
        ) -> std::result::Result<ListToolsResult, RpcError> {
            let token = Some(ProgressToken::String("p1".to_string()));
            runtime
                .report_progress(token.clone(), 0.0, Some(100.0), None)
                .await
                .expect("first progress");
            self.gate.notified().await;
            runtime
                .report_progress(token, 100.0, Some(100.0), None)
                .await
                .expect("second progress");
            Ok(empty_tools_result())
        }
    }

    struct TriggerHandler;

    #[async_trait::async_trait]
    impl ServerHandler for TriggerHandler {
        async fn handle_list_tools_request(
            &self,
            _params: Option<PaginatedRequestParams>,
            _context: &RequestContext,
            runtime: Arc<dyn crate::mcp_traits::McpServer>,
        ) -> std::result::Result<ListToolsResult, RpcError> {
            runtime
                .notify_tool_list_changed(None)
                .await
                .expect("tool change");
            runtime
                .notify_prompt_list_changed(None)
                .await
                .expect("prompt change");
            runtime
                .notify_resource_updated(ResourceUpdatedNotificationParams {
                    uri: "notes://notes/1".to_string(),
                    meta: None,
                })
                .await
                .expect("resource update");
            runtime
                .notify_resource_updated(ResourceUpdatedNotificationParams {
                    uri: "other://ignored".to_string(),
                    meta: None,
                })
                .await
                .expect("unmatched resource update");
            runtime
                .notify_custom(crate::schema::schema_utils::CustomNotification {
                    method: "custom/event".to_string(),
                    params: None,
                })
                .await
                .expect("custom notification");
            Ok(empty_tools_result())
        }
    }

    #[tokio::test]
    async fn streaming_handler_emits_progress_before_completion() {
        let gate = Arc::new(tokio::sync::Notify::new());
        let handler = StreamingProgressHandler {
            gate: Arc::clone(&gate),
        };
        let service = make_service(false, 2 * 1024 * 1024);
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/list",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                    "progressToken": "p1"
                }
            }
        })
        .to_string();
        let response = service
            .handle_streaming(
                request(Method::POST, body.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "tools/list".parse().unwrap());
                }),
                handler,
                None,
            )
            .await;
        let StatelessStreamResponse::Stream { status, mut stream } = response else {
            panic!("expected streaming response");
        };
        assert_eq!(status, StatusCode::OK);

        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        let first = match stream.poll_next_event(&mut cx) {
            std::task::Poll::Ready(Some(event)) => event,
            other => panic!("expected first progress event, got {other:?}"),
        };
        let first = std::str::from_utf8(&first).expect("utf8");
        assert!(first.contains("notifications/progress"));
        assert!(first.contains("\"progress\":0.0"));

        assert!(matches!(
            stream.poll_next_event(&mut cx),
            std::task::Poll::Pending
        ));

        gate.notify_one();
        let second = match stream.poll_next_event(&mut cx) {
            std::task::Poll::Ready(Some(event)) => event,
            other => panic!("expected second progress event, got {other:?}"),
        };
        let second = std::str::from_utf8(&second).expect("utf8");
        assert!(second.contains("\"progress\":100.0"));

        let final_response = match stream.poll_next_event(&mut cx) {
            std::task::Poll::Ready(Some(event)) => event,
            other => panic!("expected final response, got {other:?}"),
        };
        let final_response = std::str::from_utf8(&final_response).expect("utf8");
        assert!(final_response.contains("\"resultType\":\"complete\""));

        assert!(matches!(
            stream.poll_next_event(&mut cx),
            std::task::Poll::Ready(None)
        ));
    }

    #[tokio::test]
    async fn listen_stream_acknowledges_filters_and_publishes() {
        let hub = Arc::new(crate::stateless::SubscriptionHub::new());
        let service = make_service(false, 2 * 1024 * 1024).with_subscription_hub(Arc::clone(&hub));
        let listen_body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "subscriptions/listen",
            "params": {
                "notifications": {
                    "toolsListChanged": true,
                    "resourceSubscriptions": ["notes://notes"]
                },
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string();
        let response = service
            .handle_streaming(
                request(Method::POST, listen_body.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "subscriptions/listen".parse().unwrap());
                }),
                PlainHandler,
                None,
            )
            .await;
        let StatelessStreamResponse::Stream { status, mut stream } = response else {
            panic!("expected streaming listen response");
        };
        assert_eq!(status, StatusCode::OK);

        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        let ack = match stream.poll_next_event(&mut cx) {
            std::task::Poll::Ready(Some(event)) => event,
            other => panic!("expected subscription ack, got {other:?}"),
        };
        let ack: Value = serde_json::from_str(
            std::str::from_utf8(&ack)
                .expect("utf8")
                .strip_prefix("data: ")
                .expect("sse data")
                .trim(),
        )
        .expect("ack JSON");
        assert_eq!(
            ack["method"],
            Value::String("notifications/subscriptions/acknowledged".to_string())
        );
        assert_eq!(
            ack["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
            Value::from(10)
        );
        assert_eq!(
            ack["params"]["notifications"]["toolsListChanged"],
            Value::Bool(true)
        );
        assert_eq!(
            ack["params"]["notifications"]["resourceSubscriptions"],
            serde_json::json!(["notes://notes"])
        );
        assert_eq!(hub.listener_count(), 1);

        assert!(matches!(
            stream.poll_next_event(&mut cx),
            std::task::Poll::Pending
        ));

        let trigger_body =
            format!(r#"{{"jsonrpc":"2.0","id":11,"method":"tools/list","params":{{{META}}}}}"#);
        let trigger_response = service
            .handle(
                request(Method::POST, trigger_body.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "tools/list".parse().unwrap());
                }),
                &TriggerHandler,
                None,
            )
            .await;
        assert!(matches!(
            trigger_response,
            StatelessResponse::Json {
                status: StatusCode::OK,
                ..
            }
        ));

        let tool_changed = match stream.poll_next_event(&mut cx) {
            std::task::Poll::Ready(Some(event)) => event,
            other => panic!("expected tool list change, got {other:?}"),
        };
        let tool_changed: Value = serde_json::from_str(
            std::str::from_utf8(&tool_changed)
                .expect("utf8")
                .strip_prefix("data: ")
                .expect("sse data")
                .trim(),
        )
        .expect("notification JSON");
        assert_eq!(
            tool_changed["method"],
            Value::String("notifications/tools/list_changed".to_string())
        );
        assert_eq!(
            tool_changed["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
            Value::from(10)
        );

        let resource_updated = match stream.poll_next_event(&mut cx) {
            std::task::Poll::Ready(Some(event)) => event,
            other => panic!("expected resource update, got {other:?}"),
        };
        let resource_updated: Value = serde_json::from_str(
            std::str::from_utf8(&resource_updated)
                .expect("utf8")
                .strip_prefix("data: ")
                .expect("sse data")
                .trim(),
        )
        .expect("notification JSON");
        assert_eq!(
            resource_updated["method"],
            Value::String("notifications/resources/updated".to_string())
        );
        assert_eq!(resource_updated["params"]["uri"], "notes://notes/1");
        assert_eq!(
            resource_updated["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
            Value::from(10)
        );

        let custom = match stream.poll_next_event(&mut cx) {
            std::task::Poll::Ready(Some(event)) => event,
            other => panic!("expected custom notification, got {other:?}"),
        };
        let custom: Value = serde_json::from_str(
            std::str::from_utf8(&custom)
                .expect("utf8")
                .strip_prefix("data: ")
                .expect("sse data")
                .trim(),
        )
        .expect("notification JSON");
        assert_eq!(custom["method"], "custom/event");
        assert_eq!(
            custom["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
            Value::from(10)
        );

        // Prompt-list-changed and unrelated resource updates were filtered out.
        assert!(matches!(
            stream.poll_next_event(&mut cx),
            std::task::Poll::Pending
        ));

        drop(stream);
        assert_eq!(hub.listener_count(), 0);
    }

    #[tokio::test]
    async fn listen_without_hub_is_rejected() {
        let service = make_service(false, 2 * 1024 * 1024);
        let listen_body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "subscriptions/listen",
            "params": {
                "notifications": {},
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string();
        let response = service
            .handle_streaming(
                request(Method::POST, listen_body.as_bytes()).tap_headers(|headers| {
                    headers.insert("mcp-method", "subscriptions/listen".parse().unwrap());
                }),
                PlainHandler,
                None,
            )
            .await;
        let StatelessStreamResponse::Response(StatelessResponse::Json { status, body }) = response
        else {
            panic!("expected JSON response");
        };
        assert_eq!(status, StatusCode::NOT_FOUND);
        let value: Value = serde_json::from_slice(&body).expect("JSON");
        assert_eq!(value["error"]["code"], -32601);
    }
}
