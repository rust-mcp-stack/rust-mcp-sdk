//! Cloudflare Workers adapter for runtime-free stateless MCP 2026-07-28 servers.

use bytes::{Bytes, BytesMut};
use http::header::{self, HeaderMap, HeaderValue};
use http::{Method, Request, Response, StatusCode, Uri};
use http_body::Body as _;
use http_body_util::{BodyExt, Full};
use rust_mcp_sdk::auth::AuthInfo;
use rust_mcp_sdk::mcp_server::ServerHandler;
use rust_mcp_sdk::schema::schema_utils::SdkError;
use rust_mcp_sdk::stateless::http::{StatelessHttpConfig, StatelessHttpService};
use rust_mcp_sdk::stateless::StatelessResponse;
use rust_mcp_sdk::ServerDetails;
use std::future::Future;
use std::sync::Arc;
use worker::{Env, HttpRequest};

/// HTTP response returned by [`McpWorker`].
pub type WorkerResponse = http::Response<Full<Bytes>>;

/// CORS configuration for the Worker endpoint.
#[derive(Debug, Clone)]
pub struct CorsConfig {
    /// Value for `Access-Control-Allow-Origin`.
    pub allow_origin: String,
    /// Value for `Access-Control-Allow-Methods`.
    pub allow_methods: String,
    /// Value for `Access-Control-Allow-Headers`.
    pub allow_headers: String,
    /// Optional `Access-Control-Max-Age` value in seconds.
    pub max_age: Option<u32>,
}

impl Default for CorsConfig {
    fn default() -> Self {
        Self {
            allow_origin: "*".to_string(),
            allow_methods: "POST, OPTIONS".to_string(),
            allow_headers:
                "content-type, accept, mcp-method, mcp-name, mcp-protocol-version, mcp-param-*"
                    .to_string(),
            max_age: Some(600),
        }
    }
}

/// Opt-in Host/Origin validation for local or fixed-host deployments.
///
/// Production Workers should configure their public host(s)/origin(s) explicitly;
/// localhost values are never applied by default.
#[derive(Debug, Clone)]
pub struct DnsRebindingConfig {
    /// Allowed `Host` header values (host or host:port), matched case-insensitively.
    pub allowed_hosts: Vec<String>,
    /// Allowed `Origin` header values (`scheme://host[:port]`), matched case-insensitively.
    pub allowed_origins: Vec<String>,
}

/// Configuration for [`McpWorker`].
#[derive(Debug, Clone)]
pub struct McpWorkerConfig {
    /// Mount path for MCP requests. Defaults to `/mcp`.
    pub mount_path: String,
    /// Optional `GET` health-check path.
    pub health_path: Option<String>,
    /// Maximum accepted request body size in bytes. Defaults to 2 MiB.
    pub max_request_body_size: usize,
    /// Accept `Accept: application/json` without `text/event-stream`.
    pub allow_json_only_accept: bool,
    /// Optional CORS and `OPTIONS` preflight handling. Disabled by default.
    pub cors: Option<CorsConfig>,
    /// Optional Host/Origin validation. Disabled by default.
    pub dns_rebinding: Option<DnsRebindingConfig>,
}

impl Default for McpWorkerConfig {
    fn default() -> Self {
        Self {
            mount_path: "/mcp".to_string(),
            health_path: None,
            max_request_body_size: 2 * 1024 * 1024,
            allow_json_only_accept: false,
            cors: None,
            dns_rebinding: None,
        }
    }
}

/// Cloudflare Worker service wrapper around the SDK's runtime-free stateless HTTP service.
#[derive(Clone)]
pub struct McpWorker {
    service: StatelessHttpService,
    config: McpWorkerConfig,
}

impl McpWorker {
    /// Creates a Worker service with default configuration.
    pub fn new(server_details: Arc<ServerDetails>) -> Self {
        Self::with_config(server_details, McpWorkerConfig::default())
    }

    /// Creates a Worker service with explicit configuration.
    pub fn with_config(server_details: Arc<ServerDetails>, config: McpWorkerConfig) -> Self {
        let service = StatelessHttpService::new(
            server_details,
            StatelessHttpConfig {
                max_request_body_size: config.max_request_body_size,
                allow_json_only_accept: config.allow_json_only_accept,
            },
        );
        Self { service, config }
    }

    /// Returns the Worker configuration.
    pub fn config(&self) -> &McpWorkerConfig {
        &self.config
    }

    /// Handles one Worker request using a request-scoped handler.
    pub async fn handle<H: ServerHandler + ?Sized>(
        &self,
        request: HttpRequest,
        handler: &H,
    ) -> WorkerResponse {
        self.handle_with_auth(request, handler, None).await
    }

    /// Handles one Worker request with authentication info resolved by the app.
    pub async fn handle_with_auth<H: ServerHandler + ?Sized>(
        &self,
        request: HttpRequest,
        handler: &H,
        auth_info: Option<AuthInfo>,
    ) -> WorkerResponse {
        let mut response = self.handle_inner(request, handler, auth_info).await;
        if let Some(cors) = &self.config.cors {
            add_cors_headers(&mut response, cors);
        }
        response
    }

    /// Handles one Worker request after resolving auth via an async hook.
    ///
    /// Hook errors are returned as `401 Unauthorized` JSON responses.
    pub async fn handle_with_auth_hook<H, F, Fut>(
        &self,
        request: HttpRequest,
        env: &Env,
        handler: &H,
        auth_hook: F,
    ) -> WorkerResponse
    where
        H: ServerHandler + ?Sized,
        F: FnOnce(&HeaderMap, &Env) -> Fut,
        Fut: Future<Output = Result<Option<AuthInfo>, SdkError>>,
    {
        let skip_auth = (request.method() == Method::OPTIONS && self.config.cors.is_some())
            || (request.method() == Method::GET
                && self.config.health_path.as_deref() == Some(request.uri().path()));
        let mut response = if skip_auth {
            self.handle_inner(request, handler, None).await
        } else {
            match auth_hook(request.headers(), env).await {
                Ok(auth) => self.handle_inner(request, handler, auth).await,
                Err(error) => sdk_error_json(StatusCode::UNAUTHORIZED, error),
            }
        };
        if let Some(cors) = &self.config.cors {
            add_cors_headers(&mut response, cors);
        }
        response
    }

    async fn handle_inner<H: ServerHandler + ?Sized>(
        &self,
        request: HttpRequest,
        handler: &H,
        auth_info: Option<AuthInfo>,
    ) -> WorkerResponse {
        let path = request.uri().path();

        if request.method() == Method::GET && self.config.health_path.as_deref() == Some(path) {
            return build_response(
                StatusCode::OK,
                Bytes::from_static(br#"{"status":"ok"}"#),
                Some("application/json"),
            );
        }

        if path != self.config.mount_path {
            return plain_text(StatusCode::NOT_FOUND, "Not Found");
        }

        if let Some(dns) = &self.config.dns_rebinding {
            if let Err(error) = validate_host_and_origin(request.headers(), request.uri(), dns) {
                return sdk_error_json(StatusCode::FORBIDDEN, error);
            }
        }

        if request.method() == Method::OPTIONS {
            if let Some(cors) = &self.config.cors {
                return preflight_response(cors);
            }
        }

        let (parts, body) = request.into_parts();
        let max_size = self.config.max_request_body_size;
        if let Some(content_length) = parts
            .headers
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
        {
            if content_length > max_size as u64 {
                return plain_text(StatusCode::PAYLOAD_TOO_LARGE, "Request body too large");
            }
        }
        if body
            .size_hint()
            .upper()
            .is_some_and(|upper| upper > max_size as u64)
        {
            return plain_text(StatusCode::PAYLOAD_TOO_LARGE, "Request body too large");
        }

        let mut pinned = Box::pin(body);
        let mut bytes = Vec::new();
        loop {
            match pinned.as_mut().frame().await {
                Some(Ok(frame)) => {
                    if let Ok(data) = frame.into_data() {
                        if bytes.len().saturating_add(data.len()) > max_size {
                            return plain_text(
                                StatusCode::PAYLOAD_TOO_LARGE,
                                "Request body too large",
                            );
                        }
                        bytes.extend_from_slice(&data);
                    }
                }
                Some(Err(_)) => {
                    return plain_text(StatusCode::BAD_REQUEST, "Failed to read request body");
                }
                None => break,
            }
        }

        let request = Request::from_parts(parts, Bytes::from(bytes));
        let response = self.service.handle(request, handler, auth_info).await;
        stateless_response_to_worker(response)
    }
}

fn validate_host_and_origin(
    headers: &HeaderMap,
    uri: &Uri,
    config: &DnsRebindingConfig,
) -> Result<(), SdkError> {
    if !config.allowed_hosts.is_empty() {
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| {
                uri.authority()
                    .map(|authority| authority.as_str().to_string())
            });
        let allowed = host.is_some_and(|host| {
            config
                .allowed_hosts
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(host.trim()))
        });
        if !allowed {
            return Err(SdkError::bad_request().with_message("Forbidden: Host is not allowed"));
        }
    }

    if !config.allowed_origins.is_empty() {
        if let Some(origin) = headers
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let allowed = config
                .allowed_origins
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(origin));
            if !allowed {
                return Err(
                    SdkError::bad_request().with_message("Forbidden: Origin is not allowed")
                );
            }
        }
    }

    Ok(())
}

fn preflight_response(cors: &CorsConfig) -> WorkerResponse {
    let mut response = build_response(StatusCode::NO_CONTENT, Bytes::new(), None);
    if let Ok(value) = HeaderValue::from_str(&cors.allow_methods) {
        response
            .headers_mut()
            .insert("access-control-allow-methods", value);
    }
    if let Ok(value) = HeaderValue::from_str(&cors.allow_headers) {
        response
            .headers_mut()
            .insert("access-control-allow-headers", value);
    }
    if let Some(max_age) = cors.max_age {
        if let Ok(value) = HeaderValue::from_str(&max_age.to_string()) {
            response
                .headers_mut()
                .insert("access-control-max-age", value);
        }
    }
    response
}

fn add_cors_headers(response: &mut WorkerResponse, cors: &CorsConfig) {
    if let Ok(value) = HeaderValue::from_str(&cors.allow_origin) {
        response
            .headers_mut()
            .insert("access-control-allow-origin", value);
    }
}

fn stateless_response_to_worker(response: StatelessResponse) -> WorkerResponse {
    match response {
        StatelessResponse::Json { status, body } => {
            build_response(status, body, Some("application/json"))
        }
        StatelessResponse::Accepted => build_response(StatusCode::ACCEPTED, Bytes::new(), None),
        StatelessResponse::Sse { status, events } => {
            let mut body = BytesMut::new();
            for event in events {
                body.extend_from_slice(&event);
            }
            build_response(status, body.freeze(), Some("text/event-stream"))
        }
        StatelessResponse::Error { status, body } => {
            build_response(status, body, Some("text/plain; charset=utf-8"))
        }
    }
}

fn build_response(status: StatusCode, body: Bytes, content_type: Option<&str>) -> WorkerResponse {
    let mut response = Response::new(Full::new(body));
    *response.status_mut() = status;
    if let Some(content_type) = content_type {
        if let Ok(value) = HeaderValue::from_str(content_type) {
            response.headers_mut().insert(header::CONTENT_TYPE, value);
        }
    }
    response
}

fn sdk_error_json(status: StatusCode, error: SdkError) -> WorkerResponse {
    let body = serde_json::to_vec(&error)
        .map(Bytes::from)
        .unwrap_or_else(|_| Bytes::from_static(br#"{"message":"Internal error"}"#));
    build_response(status, body, Some("application/json"))
}

fn plain_text(status: StatusCode, body: &'static str) -> WorkerResponse {
    build_response(
        status,
        Bytes::from_static(body.as_bytes()),
        Some("text/plain; charset=utf-8"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::Uri;

    #[test]
    fn host_and_origin_validation_accepts_configured_values() {
        let config = DnsRebindingConfig {
            allowed_hosts: vec!["127.0.0.1:8787".to_string()],
            allowed_origins: vec!["http://127.0.0.1:8787".to_string()],
        };
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "127.0.0.1:8787".parse().unwrap());
        headers.insert(header::ORIGIN, "http://127.0.0.1:8787".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:8787/mcp"),
            &config
        )
        .is_ok());

        headers.insert(header::HOST, "evil.example.com".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:8787/mcp"),
            &config
        )
        .is_err());

        headers.insert(header::HOST, "127.0.0.1:8787".parse().unwrap());
        headers.insert(header::ORIGIN, "http://evil.example.com".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:8787/mcp"),
            &config
        )
        .is_err());
    }

    #[test]
    fn sse_response_concatenates_events_with_event_stream_content_type() {
        let response = stateless_response_to_worker(StatelessResponse::Sse {
            status: StatusCode::OK,
            events: vec![
                Bytes::from_static(b"data: {\"a\":1}\n\n"),
                Bytes::from_static(b"data: {\"b\":2}\n\n"),
            ],
        });
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/event-stream"
        );
        assert_eq!(
            response.into_body().into_inner(),
            Some(Bytes::from_static(
                b"data: {\"a\":1}\n\ndata: {\"b\":2}\n\n"
            ))
        );
    }
}
