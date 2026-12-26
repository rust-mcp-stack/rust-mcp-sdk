//! Cloudflare Workers adapter for runtime-free stateless MCP 2026-07-28 servers.

use bytes::{Bytes, BytesMut};
use http::header::{self, HeaderMap, HeaderValue};
use http::{Method, Request, Response, StatusCode, Uri};
use http_body::{Body as _, Frame};
use http_body_util::{BodyExt, Full};
use rust_mcp_sdk::auth::AuthInfo;
use rust_mcp_sdk::mcp_server::ServerHandler;
use rust_mcp_sdk::schema::schema_utils::SdkError;
use rust_mcp_sdk::stateless::http::{StatelessHttpConfig, StatelessHttpService};
use rust_mcp_sdk::stateless::{
    StatelessEventStream, StatelessResponse, StatelessStreamResponse, SubscriptionHub,
};
use rust_mcp_sdk::ServerDetails;
use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use worker::{Env, HttpRequest};

/// HTTP response returned by [`McpWorker::handle`].
pub type WorkerResponse = http::Response<Full<Bytes>>;

/// HTTP response returned by [`McpWorker::handle_streaming`].
pub type WorkerStreamingResponse = http::Response<WorkerBody>;

/// Response body for buffered and live-streaming Worker responses.
pub struct WorkerBody {
    inner: WorkerBodyInner,
}

enum WorkerBodyInner {
    Bytes(Option<Bytes>),
    Stream(StatelessEventStream),
    #[cfg(target_arch = "wasm32")]
    KeepOpenStream {
        stream: StatelessEventStream,
        keepalive: Option<Pin<Box<worker::Delay>>>,
    },
}

impl WorkerBody {
    fn from_bytes(bytes: Bytes) -> Self {
        Self {
            inner: WorkerBodyInner::Bytes(Some(bytes)),
        }
    }

    fn from_stream(stream: StatelessEventStream) -> Self {
        #[cfg(target_arch = "wasm32")]
        let inner = if stream.keeps_open() {
            WorkerBodyInner::KeepOpenStream {
                stream,
                keepalive: None,
            }
        } else {
            WorkerBodyInner::Stream(stream)
        };
        #[cfg(not(target_arch = "wasm32"))]
        let inner = WorkerBodyInner::Stream(stream);
        Self { inner }
    }
}

impl http_body::Body for WorkerBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        match &mut self.get_mut().inner {
            WorkerBodyInner::Bytes(bytes) => {
                Poll::Ready(bytes.take().map(|bytes| Ok(Frame::data(bytes))))
            }
            WorkerBodyInner::Stream(stream) => stream
                .poll_next_event(cx)
                .map(|event| event.map(|bytes| Ok(Frame::data(bytes)))),
            #[cfg(target_arch = "wasm32")]
            WorkerBodyInner::KeepOpenStream { stream, keepalive } => {
                let poll = stream.poll_next_event(cx);
                if poll.is_pending() {
                    // Workerd cancels an idle response stream with no pending
                    // runtime event. Keep the isolate-local listen stream alive
                    // with a long timer that is cleared when the body is dropped.
                    loop {
                        if keepalive.is_none() {
                            *keepalive = Some(Box::pin(worker::Delay::from(
                                std::time::Duration::from_secs(60),
                            )));
                        }
                        let timer_fired = match keepalive.as_mut() {
                            Some(delay) => matches!(delay.as_mut().poll(cx), Poll::Ready(())),
                            None => false,
                        };
                        if !timer_fired {
                            break;
                        }
                        *keepalive = None;
                    }
                } else if matches!(poll, Poll::Ready(None)) {
                    *keepalive = None;
                }
                poll.map(|event| event.map(|bytes| Ok(Frame::data(bytes))))
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        matches!(&self.inner, WorkerBodyInner::Bytes(bytes) if bytes.as_ref().is_none_or(|bytes| bytes.is_empty()))
    }
}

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
    /// Allowed `Host` values: exact `host[:port]` (or `[ipv6]:port`), or a host without a
    /// port to allow any port on that host.
    pub allowed_hosts: Vec<String>,
    /// Allowed `Origin` values: exact `scheme://host[:port]`, or `scheme://host` to allow
    /// any port on that origin host.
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
    /// Enable isolate-local `subscriptions/listen` streams. Enabled by default.
    ///
    /// `ServerDetails::capabilities` should advertise matching subscription
    /// support (for example `resources.subscribe` and list-changed flags).
    pub enable_subscriptions: bool,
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
            enable_subscriptions: true,
        }
    }
}

/// Cloudflare Worker service wrapper around the SDK's runtime-free stateless HTTP service.
#[derive(Clone)]
pub struct McpWorker {
    service: StatelessHttpService,
    config: McpWorkerConfig,
    subscription_hub: Arc<SubscriptionHub>,
}

impl McpWorker {
    /// Creates a Worker service with default configuration.
    pub fn new(server_details: Arc<ServerDetails>) -> Self {
        Self::with_config(server_details, McpWorkerConfig::default())
    }

    /// Creates a Worker service with explicit configuration.
    pub fn with_config(server_details: Arc<ServerDetails>, config: McpWorkerConfig) -> Self {
        let subscription_hub = Arc::new(SubscriptionHub::new());
        let mut service = StatelessHttpService::new(
            server_details,
            StatelessHttpConfig {
                max_request_body_size: config.max_request_body_size,
                allow_json_only_accept: config.allow_json_only_accept,
            },
        );
        if config.enable_subscriptions {
            service = service.with_subscription_hub(Arc::clone(&subscription_hub));
        }
        Self {
            service,
            config,
            subscription_hub,
        }
    }

    /// Returns the Worker configuration.
    pub fn config(&self) -> &McpWorkerConfig {
        &self.config
    }

    /// Returns the isolate-local subscription hub shared by this service instance.
    pub fn subscription_hub(&self) -> &Arc<SubscriptionHub> {
        &self.subscription_hub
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

    /// Handles one Worker request with an owned handler and live SSE streaming.
    ///
    /// Requests that opt into progress/log notifications or open an isolate-local
    /// `subscriptions/listen` stream return a streaming response body. The
    /// subscription hub lives in this Worker instance's isolate; use Durable
    /// Objects or an external broker for cross-isolate notifications.
    pub async fn handle_streaming<H: ServerHandler + 'static>(
        &self,
        request: HttpRequest,
        handler: H,
    ) -> WorkerStreamingResponse {
        self.handle_streaming_with_auth(request, handler, None)
            .await
    }

    /// Handles one streaming Worker request with authentication info.
    pub async fn handle_streaming_with_auth<H: ServerHandler + 'static>(
        &self,
        request: HttpRequest,
        handler: H,
        auth_info: Option<AuthInfo>,
    ) -> WorkerStreamingResponse {
        let mut response = self
            .handle_streaming_inner(request, handler, auth_info)
            .await;
        if let Some(cors) = &self.config.cors {
            add_cors_headers(&mut response, cors);
        }
        response
    }

    /// Handles one streaming Worker request after resolving auth via an async hook.
    pub async fn handle_streaming_with_auth_hook<H, F, Fut>(
        &self,
        request: HttpRequest,
        env: &Env,
        handler: H,
        auth_hook: F,
    ) -> WorkerStreamingResponse
    where
        H: ServerHandler + 'static,
        F: FnOnce(&HeaderMap, &Env) -> Fut,
        Fut: Future<Output = Result<Option<AuthInfo>, SdkError>>,
    {
        let skip_auth = (request.method() == Method::OPTIONS && self.config.cors.is_some())
            || (request.method() == Method::GET
                && self.config.health_path.as_deref() == Some(request.uri().path()));
        let mut response = if skip_auth {
            self.handle_streaming_inner(request, handler, None).await
        } else {
            match auth_hook(request.headers(), env).await {
                Ok(auth) => self.handle_streaming_inner(request, handler, auth).await,
                Err(error) => {
                    worker_response_to_streaming(sdk_error_json(StatusCode::UNAUTHORIZED, error))
                }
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
        let request = match self.prepare_request(request).await {
            Ok(request) => request,
            Err(response) => return response,
        };
        let response = self.service.handle(request, handler, auth_info).await;
        stateless_response_to_worker(response)
    }

    async fn handle_streaming_inner<H: ServerHandler + 'static>(
        &self,
        request: HttpRequest,
        handler: H,
        auth_info: Option<AuthInfo>,
    ) -> WorkerStreamingResponse {
        let request = match self.prepare_request(request).await {
            Ok(request) => request,
            Err(response) => return worker_response_to_streaming(response),
        };
        match self
            .service
            .handle_streaming(request, handler, auth_info)
            .await
        {
            StatelessStreamResponse::Response(response) => {
                worker_response_to_streaming(stateless_response_to_worker(response))
            }
            StatelessStreamResponse::Stream { status, stream } => {
                build_streaming_response(status, stream)
            }
        }
    }

    async fn prepare_request(
        &self,
        request: HttpRequest,
    ) -> Result<Request<Bytes>, WorkerResponse> {
        self.preflight(&request)?;
        let (parts, body) = request.into_parts();
        let body = collect_body(&parts.headers, body, self.config.max_request_body_size).await?;
        Ok(Request::from_parts(parts, body))
    }

    fn preflight(&self, request: &HttpRequest) -> Result<(), WorkerResponse> {
        let path = request.uri().path();

        if request.method() == Method::GET && self.config.health_path.as_deref() == Some(path) {
            return Err(build_response(
                StatusCode::OK,
                Bytes::from_static(br#"{"status":"ok"}"#),
                Some("application/json"),
            ));
        }

        if path != self.config.mount_path {
            return Err(plain_text(StatusCode::NOT_FOUND, "Not Found"));
        }

        if let Some(dns) = &self.config.dns_rebinding {
            if let Err(error) = validate_host_and_origin(request.headers(), request.uri(), dns) {
                return Err(sdk_error_json(StatusCode::FORBIDDEN, error));
            }
        }

        if request.method() == Method::OPTIONS {
            if let Some(cors) = &self.config.cors {
                return Err(preflight_response(cors));
            }
        }

        Ok(())
    }
}

async fn collect_body(
    headers: &HeaderMap,
    body: worker::Body,
    max_size: usize,
) -> Result<Bytes, WorkerResponse> {
    if let Some(content_length) = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
    {
        if content_length > max_size as u64 {
            return Err(plain_text(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Request body too large",
            ));
        }
    }
    if body
        .size_hint()
        .upper()
        .is_some_and(|upper| upper > max_size as u64)
    {
        return Err(plain_text(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Request body too large",
        ));
    }

    let mut pinned = Box::pin(body);
    let mut bytes = Vec::new();
    loop {
        match pinned.as_mut().frame().await {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    if bytes.len().saturating_add(data.len()) > max_size {
                        return Err(plain_text(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "Request body too large",
                        ));
                    }
                    bytes.extend_from_slice(&data);
                }
            }
            Some(Err(_)) => {
                return Err(plain_text(
                    StatusCode::BAD_REQUEST,
                    "Failed to read request body",
                ));
            }
            None => break,
        }
    }
    Ok(Bytes::from(bytes))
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
                .any(|allowed| host_matches(allowed, &host))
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
                .any(|allowed| origin_matches(allowed, origin));
            if !allowed {
                return Err(
                    SdkError::bad_request().with_message("Forbidden: Origin is not allowed")
                );
            }
        }
    }

    Ok(())
}

fn host_matches(allowed: &str, host: &str) -> bool {
    let allowed = allowed.trim();
    let host = host.trim();
    if allowed.eq_ignore_ascii_case(host) {
        return true;
    }
    if authority_has_port(allowed) {
        return false;
    }
    authority_host(allowed).eq_ignore_ascii_case(authority_host(host))
}

fn authority_has_port(value: &str) -> bool {
    if value.starts_with('[') {
        value
            .find(']')
            .is_some_and(|end| value[end + 1..].starts_with(':'))
    } else {
        value.contains(':')
    }
}

fn authority_host(value: &str) -> &str {
    if value.starts_with('[') {
        value.find(']').map_or(value, |end| &value[..=end])
    } else {
        value.split(':').next().unwrap_or(value)
    }
}

fn origin_matches(allowed: &str, origin: &str) -> bool {
    let allowed = allowed.trim();
    let origin = origin.trim();
    if allowed.eq_ignore_ascii_case(origin) {
        return true;
    }
    let (Ok(allowed_uri), Ok(origin_uri)) = (allowed.parse::<Uri>(), origin.parse::<Uri>()) else {
        return false;
    };
    allowed_uri.port_u16().is_none()
        && allowed_uri
            .scheme_str()
            .zip(origin_uri.scheme_str())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        && allowed_uri
            .host()
            .zip(origin_uri.host())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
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

fn add_cors_headers<B>(response: &mut Response<B>, cors: &CorsConfig) {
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

fn worker_response_to_streaming(response: WorkerResponse) -> WorkerStreamingResponse {
    let (parts, body) = response.into_parts();
    let bytes = body.into_inner().unwrap_or_default();
    Response::from_parts(parts, WorkerBody::from_bytes(bytes))
}

fn build_streaming_response(
    status: StatusCode,
    stream: StatelessEventStream,
) -> WorkerStreamingResponse {
    let mut response = build_response_with_body(
        status,
        WorkerBody::from_stream(stream),
        Some("text/event-stream"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

fn build_response(status: StatusCode, body: Bytes, content_type: Option<&str>) -> WorkerResponse {
    build_response_with_body(status, Full::new(body), content_type)
}

fn build_response_with_body<B>(
    status: StatusCode,
    body: B,
    content_type: Option<&str>,
) -> Response<B> {
    let mut response = Response::new(body);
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
            allowed_hosts: vec!["127.0.0.1".to_string(), "[::1]".to_string()],
            allowed_origins: vec!["http://127.0.0.1".to_string()],
        };
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "127.0.0.1:9123".parse().unwrap());
        headers.insert(header::ORIGIN, "http://127.0.0.1:9123".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:9123/mcp"),
            &config
        )
        .is_ok());

        headers.insert(header::HOST, "[::1]:9123".parse().unwrap());
        headers.remove(header::ORIGIN);
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://[::1]:9123/mcp"),
            &config
        )
        .is_ok());

        headers.insert(header::HOST, "evil.example.com".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:9123/mcp"),
            &config
        )
        .is_err());

        headers.insert(header::HOST, "127.0.0.1:9123".parse().unwrap());
        headers.insert(header::ORIGIN, "http://evil.example.com".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:9123/mcp"),
            &config
        )
        .is_err());
    }

    #[test]
    fn explicit_host_and_origin_ports_stay_exact() {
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

        headers.insert(header::HOST, "127.0.0.1:9123".parse().unwrap());
        headers.insert(header::ORIGIN, "http://127.0.0.1:9123".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:9123/mcp"),
            &config
        )
        .is_err());
    }

    struct NoopWake;

    impl std::task::Wake for NoopWake {
        fn wake(self: Arc<Self>) {}
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let waker = std::task::Waker::from(Arc::new(NoopWake));
        let mut cx = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(output) => return output,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct PlainHandler;

    impl ServerHandler for PlainHandler {}

    #[test]
    fn worker_body_streams_sse_events_from_service() {
        use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
        use rust_mcp_sdk::stateless::http::{StatelessHttpConfig, StatelessHttpService};
        use rust_mcp_sdk::ServerDetails;

        let service = StatelessHttpService::new(
            Arc::new(ServerDetails {
                server_info: Implementation {
                    name: "worker-test".to_string(),
                    version: "0.1.0".to_string(),
                    ..Implementation::default()
                },
                capabilities: ServerCapabilities::default(),
                instructions: None,
                meta: None,
            }),
            StatelessHttpConfig::default(),
        );
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{},"progressToken":"p"}}}"#;
        let request = Request::builder()
            .method(Method::POST)
            .uri("http://localhost/mcp")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header(header::CONTENT_TYPE, "application/json")
            .header("mcp-method", "tools/list")
            .body(Bytes::from_static(body.as_bytes()))
            .expect("request");
        let response = block_on(service.handle_streaming(request, PlainHandler, None));
        let StatelessStreamResponse::Stream { status, stream } = response else {
            panic!("expected stream response");
        };
        let mut body = WorkerBody::from_stream(stream);
        assert_eq!(status, StatusCode::OK);
        assert!(!body.is_end_stream());

        let waker = std::task::Waker::from(Arc::new(NoopWake));
        let mut cx = Context::from_waker(&waker);
        let mut chunks = Vec::new();
        loop {
            match Pin::new(&mut body).poll_frame(&mut cx) {
                Poll::Ready(Some(Ok(frame))) => {
                    chunks.push(frame.into_data().expect("data frame"));
                }
                Poll::Ready(Some(Err(error))) => panic!("unexpected error: {error:?}"),
                Poll::Ready(None) => break,
                Poll::Pending => std::thread::yield_now(),
            }
        }
        assert_eq!(chunks.len(), 1);
        let chunk = std::str::from_utf8(&chunks[0]).expect("utf8");
        assert!(chunk.starts_with("data: "));
        assert!(chunk.contains("\"id\":1"));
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
