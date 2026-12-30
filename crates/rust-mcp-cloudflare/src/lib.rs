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
#[cfg(target_arch = "wasm32")]
use std::future::Future;
use std::ops::AsyncFnOnce;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use worker::{Env, HttpRequest};

mod cors;
mod dns;
#[cfg(feature = "jwt")]
pub mod jwt;

pub use cors::{CorsConfig, CorsOrigins};
pub use dns::DnsRebindingConfig;

use cors::{apply_cors, preflight_response, request_origin};
use dns::validate_host_and_origin;

const MAX_PREALLOC_BODY_BYTES: usize = 64 * 1024;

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

/// Configuration for [`McpWorker`].
#[derive(Debug, Clone)]
pub struct McpWorkerConfig {
    /// Mount path for MCP requests. Defaults to `/mcp`.
    pub mount_path: String,
    /// Optional `GET` health-check path.
    ///
    /// When `dns_rebinding` is configured, Host/Origin validation intentionally
    /// runs before this health check.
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
    subscription_hub: Option<Arc<SubscriptionHub>>,
}

impl McpWorker {
    /// Creates a Worker service with default configuration.
    pub fn new(server_details: Arc<ServerDetails>) -> Self {
        Self::with_config(server_details, McpWorkerConfig::default())
    }

    /// Creates a Worker service with explicit configuration.
    pub fn with_config(server_details: Arc<ServerDetails>, config: McpWorkerConfig) -> Self {
        let mut service = StatelessHttpService::new(
            server_details,
            StatelessHttpConfig {
                max_request_body_size: config.max_request_body_size,
                allow_json_only_accept: config.allow_json_only_accept,
            },
        );
        let subscription_hub = if config.enable_subscriptions {
            let hub = Arc::new(SubscriptionHub::new());
            service = service.with_subscription_hub(Arc::clone(&hub));
            Some(hub)
        } else {
            None
        };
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

    /// Returns the isolate-local subscription hub when `enable_subscriptions` is `true`.
    pub fn subscription_hub(&self) -> Option<&Arc<SubscriptionHub>> {
        self.subscription_hub.as_ref()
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
        let origin = self.cors_origin(request.headers());
        let mut response = self.handle_inner(request, handler, auth_info).await;
        apply_cors(&mut response, self.config.cors.as_ref(), origin.as_deref());
        response
    }

    /// Handles one Worker request after resolving auth via an async hook.
    ///
    /// Transport checks (host/origin allowlists, health, path, and CORS
    /// preflight) run before the hook. Hook errors are returned as
    /// `401 Unauthorized` JSON responses with the configured CORS headers.
    pub async fn handle_with_auth_hook<H, F>(
        &self,
        request: HttpRequest,
        env: &Env,
        handler: &H,
        auth_hook: F,
    ) -> WorkerResponse
    where
        H: ServerHandler + ?Sized,
        F: AsyncFnOnce(&HeaderMap, &Env) -> Result<Option<AuthInfo>, SdkError>,
    {
        let origin = self.cors_origin(request.headers());
        let mut response = match self.prepare_with_auth_hook(request, env, auth_hook).await {
            Ok((request, auth)) => {
                stateless_response_to_worker(self.service.handle(request, handler, auth).await)
            }
            Err(response) => response,
        };
        apply_cors(&mut response, self.config.cors.as_ref(), origin.as_deref());
        response
    }

    /// Handles one Worker request with an owned handler and live SSE streaming.
    ///
    /// Unlike [`McpWorker::handle`], this requires an owned `H: 'static` because
    /// the returned [`WorkerBody`] drives the handler future lazily after this
    /// method returns. Requests that opt into progress/log notifications or open
    /// an isolate-local `subscriptions/listen` stream return a streaming response
    /// body. Use Durable Objects or an external broker for cross-isolate
    /// notifications.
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
        let origin = self.cors_origin(request.headers());
        let mut response = self
            .handle_streaming_inner(request, handler, auth_info)
            .await;
        apply_cors(&mut response, self.config.cors.as_ref(), origin.as_deref());
        response
    }

    /// Handles one streaming Worker request after resolving auth via an async hook.
    ///
    /// Transport checks run before the hook. Hook errors are returned as
    /// `401 Unauthorized` JSON responses with the configured CORS headers.
    pub async fn handle_streaming_with_auth_hook<H, F>(
        &self,
        request: HttpRequest,
        env: &Env,
        handler: H,
        auth_hook: F,
    ) -> WorkerStreamingResponse
    where
        H: ServerHandler + 'static,
        F: AsyncFnOnce(&HeaderMap, &Env) -> Result<Option<AuthInfo>, SdkError>,
    {
        let origin = self.cors_origin(request.headers());
        let mut response = match self.prepare_with_auth_hook(request, env, auth_hook).await {
            Ok((request, auth)) => self.dispatch_streaming(request, handler, auth).await,
            Err(response) => worker_response_to_streaming(response),
        };
        apply_cors(&mut response, self.config.cors.as_ref(), origin.as_deref());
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
        self.dispatch_streaming(request, handler, auth_info).await
    }

    async fn dispatch_streaming<H: ServerHandler + 'static>(
        &self,
        request: Request<Bytes>,
        handler: H,
        auth_info: Option<AuthInfo>,
    ) -> WorkerStreamingResponse {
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

    async fn prepare_with_auth_hook<F>(
        &self,
        request: HttpRequest,
        env: &Env,
        auth_hook: F,
    ) -> Result<(Request<Bytes>, Option<AuthInfo>), WorkerResponse>
    where
        F: AsyncFnOnce(&HeaderMap, &Env) -> Result<Option<AuthInfo>, SdkError>,
    {
        self.preflight(&request)?;
        let auth = auth_hook(request.headers(), env)
            .await
            .map_err(|error| sdk_error_json(StatusCode::UNAUTHORIZED, error))?;
        let request = self.collect_request(request).await?;
        Ok((request, auth))
    }

    async fn prepare_request(
        &self,
        request: HttpRequest,
    ) -> Result<Request<Bytes>, WorkerResponse> {
        self.preflight(&request)?;
        self.collect_request(request).await
    }

    async fn collect_request(
        &self,
        request: HttpRequest,
    ) -> Result<Request<Bytes>, WorkerResponse> {
        let (parts, body) = request.into_parts();
        let body = collect_body(&parts.headers, body, self.config.max_request_body_size).await?;
        Ok(Request::from_parts(parts, body))
    }

    fn cors_origin(&self, headers: &HeaderMap) -> Option<String> {
        self.config
            .cors
            .as_ref()
            .and_then(|_| request_origin(headers).map(str::to_owned))
    }

    fn preflight(&self, request: &HttpRequest) -> Result<(), WorkerResponse> {
        evaluate_preflight(
            request.method(),
            request.uri().path(),
            request.headers(),
            request.uri(),
            &self.config,
        )
    }
}

fn evaluate_preflight(
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    uri: &Uri,
    config: &McpWorkerConfig,
) -> Result<(), WorkerResponse> {
    // Keep DNS rebinding checks ahead of health, path lookup, and CORS preflight.
    if let Some(dns) = &config.dns_rebinding {
        if let Err(error) = validate_host_and_origin(headers, uri, dns) {
            return Err(sdk_error_json(StatusCode::FORBIDDEN, error));
        }
    }

    if method == Method::GET && config.health_path.as_deref() == Some(path) {
        return Err(build_response(
            StatusCode::OK,
            Bytes::from_static(br#"{"status":"ok"}"#),
            Some("application/json"),
        ));
    }

    if path != config.mount_path {
        return Err(plain_text(StatusCode::NOT_FOUND, "Not Found"));
    }

    if method == Method::OPTIONS {
        if let Some(cors) = &config.cors {
            return Err(preflight_response(headers, cors));
        }
    }

    Ok(())
}

async fn collect_body(
    headers: &HeaderMap,
    body: worker::Body,
    max_size: usize,
) -> Result<Bytes, WorkerResponse> {
    let content_length = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    if let Some(content_length) = content_length {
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
    let mut bytes = Vec::with_capacity(
        content_length
            .unwrap_or(0)
            .min(MAX_PREALLOC_BODY_BYTES as u64) as usize,
    );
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

fn stateless_response_to_worker(response: StatelessResponse) -> WorkerResponse {
    match response {
        StatelessResponse::Json { status, body } => {
            build_response(status, body, Some("application/json"))
        }
        StatelessResponse::Accepted => build_response(StatusCode::ACCEPTED, Bytes::new(), None),
        StatelessResponse::Sse { status, events } => {
            let capacity = events.iter().map(|event| event.len()).sum();
            let mut body = BytesMut::with_capacity(capacity);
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
    use crate::cors::{header_str, list_cors};
    use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};

    fn test_server_details() -> Arc<ServerDetails> {
        Arc::new(ServerDetails {
            server_info: Implementation {
                name: "worker-test".to_string(),
                version: "0.1.0".to_string(),
                ..Implementation::default()
            },
            capabilities: ServerCapabilities::default(),
            instructions: None,
            meta: None,
        })
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut cx = Context::from_waker(std::task::Waker::noop());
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
    fn subscription_hub_is_allocated_only_when_enabled() {
        let enabled = McpWorker::new(test_server_details());
        assert!(enabled.subscription_hub().is_some());

        let disabled = McpWorker::with_config(
            test_server_details(),
            McpWorkerConfig {
                enable_subscriptions: false,
                ..McpWorkerConfig::default()
            },
        );
        assert!(disabled.subscription_hub().is_none());
    }

    #[test]
    fn worker_body_streams_sse_events_from_service() {
        let service =
            StatelessHttpService::new(test_server_details(), StatelessHttpConfig::default());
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

        let mut cx = Context::from_waker(std::task::Waker::noop());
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

    #[test]
    fn preflight_dns_checks_run_before_health_path_and_cors() {
        let config = McpWorkerConfig {
            health_path: Some("/health".to_string()),
            cors: Some(list_cors()),
            dns_rebinding: Some(DnsRebindingConfig {
                allowed_hosts: vec!["mcp.example.com".to_string()],
                allowed_origins: vec!["https://app.example.com".to_string()],
            }),
            ..McpWorkerConfig::default()
        };
        let allowed_uri = Uri::from_static("https://mcp.example.com/mcp");
        let health_uri = Uri::from_static("https://mcp.example.com/health");
        let mut allowed_headers = HeaderMap::new();
        allowed_headers.insert(header::HOST, HeaderValue::from_static("mcp.example.com"));
        allowed_headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://app.example.com"),
        );

        let mut bad_host_headers = allowed_headers.clone();
        bad_host_headers.insert(header::HOST, HeaderValue::from_static("evil.example.com"));
        let health_bad_host = evaluate_preflight(
            &Method::GET,
            "/health",
            &bad_host_headers,
            &health_uri,
            &config,
        )
        .expect_err("bad host must fail before health");
        assert_eq!(health_bad_host.status(), StatusCode::FORBIDDEN);

        let bad_origin_headers = HeaderMap::from_iter([
            (header::HOST, HeaderValue::from_static("mcp.example.com")),
            (
                header::ORIGIN,
                HeaderValue::from_static("https://evil.example.com"),
            ),
        ]);
        let health_bad_origin = evaluate_preflight(
            &Method::GET,
            "/health",
            &bad_origin_headers,
            &health_uri,
            &config,
        )
        .expect_err("bad origin must fail before health");
        assert_eq!(health_bad_origin.status(), StatusCode::FORBIDDEN);

        let health_ok = evaluate_preflight(
            &Method::GET,
            "/health",
            &allowed_headers,
            &health_uri,
            &config,
        )
        .expect_err("health returns an early response");
        assert_eq!(health_ok.status(), StatusCode::OK);

        let missing_bad_host = evaluate_preflight(
            &Method::GET,
            "/missing",
            &bad_host_headers,
            &Uri::from_static("https://mcp.example.com/missing"),
            &config,
        )
        .expect_err("bad host fails before path lookup");
        assert_eq!(missing_bad_host.status(), StatusCode::FORBIDDEN);

        let mut options_headers = allowed_headers.clone();
        options_headers.insert(
            header::ACCESS_CONTROL_REQUEST_METHOD,
            HeaderValue::from_static("POST"),
        );
        let mut options_bad_host = options_headers.clone();
        options_bad_host.insert(header::HOST, HeaderValue::from_static("evil.example.com"));
        let options_rejected = evaluate_preflight(
            &Method::OPTIONS,
            "/mcp",
            &options_bad_host,
            &allowed_uri,
            &config,
        )
        .expect_err("bad host fails before CORS preflight");
        assert_eq!(options_rejected.status(), StatusCode::FORBIDDEN);

        let options_ok = evaluate_preflight(
            &Method::OPTIONS,
            "/mcp",
            &options_headers,
            &allowed_uri,
            &config,
        )
        .expect_err("preflight returns an early response");
        assert_eq!(options_ok.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header_str(&options_ok, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("https://app.example.com")
        );

        assert!(evaluate_preflight(
            &Method::POST,
            "/mcp",
            &allowed_headers,
            &allowed_uri,
            &config,
        )
        .is_ok());
    }
}
