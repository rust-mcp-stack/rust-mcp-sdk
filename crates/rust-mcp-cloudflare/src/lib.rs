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

#[cfg(feature = "jwt")]
pub mod jwt;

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

/// Allowed origins for browser requests to the Worker endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CorsOrigins {
    /// Allow any origin with `Access-Control-Allow-Origin: *`.
    Any,
    /// Allow only exact origin strings and echo matching origins back.
    List(Vec<String>),
}

impl CorsOrigins {
    /// Creates an explicit origin allowlist.
    pub fn list<I, S>(origins: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::List(origins.into_iter().map(Into::into).collect())
    }

    /// Returns `true` when `origin` is permitted by this policy.
    pub fn allows(&self, origin: &str) -> bool {
        match self {
            Self::Any => true,
            Self::List(origins) => origins.iter().any(|allowed| allowed == origin),
        }
    }
}

/// CORS configuration for the Worker endpoint.
#[derive(Debug, Clone)]
pub struct CorsConfig {
    /// Origins allowed to call the endpoint.
    ///
    /// Defaults to an empty [`CorsOrigins::List`] so the endpoint fails closed
    /// until allowed origins are configured explicitly.
    pub allow_origins: CorsOrigins,
    /// Comma-separated methods allowed in preflight responses.
    pub allow_methods: String,
    /// Comma-separated request headers allowed in preflight.
    ///
    /// Entries ending in `*` match any requested header with that prefix.
    pub allow_headers: String,
    /// Optional `Access-Control-Max-Age` value in seconds.
    pub max_age: Option<u32>,
}

impl Default for CorsConfig {
    fn default() -> Self {
        Self {
            allow_origins: CorsOrigins::List(Vec::new()),
            allow_methods: "POST, OPTIONS".to_string(),
            allow_headers: "content-type, accept, authorization, mcp-method, mcp-name, \
                            mcp-protocol-version, mcp-param-*"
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
        let origin = request_origin(request.headers()).map(str::to_owned);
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
        let origin = request_origin(request.headers()).map(str::to_owned);
        let mut response = match self.preflight(&request) {
            Err(response) => response,
            Ok(()) => match auth_hook(request.headers(), env).await {
                Ok(auth) => match self.collect_request(request).await {
                    Ok(request) => stateless_response_to_worker(
                        self.service.handle(request, handler, auth).await,
                    ),
                    Err(response) => response,
                },
                Err(error) => sdk_error_json(StatusCode::UNAUTHORIZED, error),
            },
        };
        apply_cors(&mut response, self.config.cors.as_ref(), origin.as_deref());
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
        let origin = request_origin(request.headers()).map(str::to_owned);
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
        let origin = request_origin(request.headers()).map(str::to_owned);
        let mut response = match self.preflight(&request) {
            Err(response) => worker_response_to_streaming(response),
            Ok(()) => match auth_hook(request.headers(), env).await {
                Ok(auth) => match self.collect_request(request).await {
                    Ok(request) => {
                        match self.service.handle_streaming(request, handler, auth).await {
                            StatelessStreamResponse::Response(response) => {
                                worker_response_to_streaming(stateless_response_to_worker(response))
                            }
                            StatelessStreamResponse::Stream { status, stream } => {
                                build_streaming_response(status, stream)
                            }
                        }
                    }
                    Err(response) => worker_response_to_streaming(response),
                },
                Err(error) => {
                    worker_response_to_streaming(sdk_error_json(StatusCode::UNAUTHORIZED, error))
                }
            },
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
    let mut bytes = Vec::with_capacity(content_length.unwrap_or(0) as usize);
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
            .or_else(|| uri.authority().map(|authority| authority.as_str()));
        let allowed = host.is_some_and(|host| {
            config
                .allowed_hosts
                .iter()
                .any(|allowed| host_matches(allowed, host))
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

fn request_origin(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
}

fn requested_headers(headers: &HeaderMap) -> Vec<&str> {
    let mut requested = Vec::new();
    for value in headers
        .get_all(header::ACCESS_CONTROL_REQUEST_HEADERS)
        .iter()
    {
        let Ok(value) = value.to_str() else {
            continue;
        };
        requested.extend(
            value
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty()),
        );
    }
    requested
}

fn preflight_response(headers: &HeaderMap, cors: &CorsConfig) -> WorkerResponse {
    let origin = request_origin(headers);
    let requested = requested_headers(headers);
    let mut response =
        if let Err((status, message)) = validate_preflight(origin, headers, &requested, cors) {
            plain_text(status, message)
        } else {
            let mut response = build_response(StatusCode::NO_CONTENT, Bytes::new(), None);
            let headers = response.headers_mut();
            if !cors.allow_methods.trim().is_empty() {
                if let Ok(value) = HeaderValue::from_str(&cors.allow_methods) {
                    headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, value);
                }
            }
            let allow_headers = allow_headers_header_value(cors, &requested);
            if !allow_headers.is_empty() {
                if let Ok(value) = HeaderValue::from_str(&allow_headers) {
                    headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, value);
                }
            }
            if let Some(max_age) = cors.max_age {
                if let Ok(value) = HeaderValue::from_str(&max_age.to_string()) {
                    headers.insert(header::ACCESS_CONTROL_MAX_AGE, value);
                }
            }
            response
        };

    let allow_origin = match &cors.allow_origins {
        CorsOrigins::Any => Some("*"),
        CorsOrigins::List(origins) => origin.filter(|origin| origins.iter().any(|o| o == origin)),
    };
    if let Some(value) = allow_origin.and_then(|origin| HeaderValue::from_str(origin).ok()) {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }

    let response_headers = response.headers_mut();
    if matches!(cors.allow_origins, CorsOrigins::List(_)) {
        append_vary(response_headers, "Origin");
    }
    append_vary(response_headers, "Access-Control-Request-Method");
    append_vary(response_headers, "Access-Control-Request-Headers");
    response
}

fn validate_preflight(
    origin: Option<&str>,
    headers: &HeaderMap,
    requested: &[&str],
    cors: &CorsConfig,
) -> Result<(), (StatusCode, &'static str)> {
    match &cors.allow_origins {
        CorsOrigins::Any => {}
        CorsOrigins::List(origins) => match origin {
            None => {
                return Err((StatusCode::BAD_REQUEST, "CORS origin missing in preflight"));
            }
            Some(origin) if !origins.iter().any(|allowed| allowed == origin) => {
                return Err((StatusCode::FORBIDDEN, "CORS origin not allowed"));
            }
            Some(_) => {}
        },
    }

    if let Some(method) = headers
        .get(header::ACCESS_CONTROL_REQUEST_METHOD)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|method| !method.is_empty())
    {
        let allowed = cors
            .allow_methods
            .split(',')
            .map(str::trim)
            .filter(|allowed| !allowed.is_empty())
            .any(|allowed| allowed.eq_ignore_ascii_case(method));
        if !allowed {
            return Err((StatusCode::METHOD_NOT_ALLOWED, "CORS method not allowed"));
        }
    }

    for requested_header in requested {
        let allowed = cors
            .allow_headers
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .any(|allowed| match allowed.strip_suffix('*') {
                Some(prefix) => starts_with_ignore_ascii_case(requested_header, prefix),
                None => allowed.eq_ignore_ascii_case(requested_header),
            });
        if !allowed {
            return Err((StatusCode::BAD_REQUEST, "CORS header not allowed"));
        }
    }

    Ok(())
}

fn starts_with_ignore_ascii_case(value: &str, prefix: &str) -> bool {
    value
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn allow_headers_header_value(cors: &CorsConfig, requested: &[&str]) -> String {
    let configured: Vec<&str> = cors
        .allow_headers
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.ends_with('*'))
        .collect();
    let mut value = configured.join(", ");
    for (index, header) in requested.iter().enumerate() {
        let duplicate = configured
            .iter()
            .any(|name| name.eq_ignore_ascii_case(header))
            || requested[..index]
                .iter()
                .any(|name| name.eq_ignore_ascii_case(header));
        if duplicate {
            continue;
        }
        if !value.is_empty() {
            value.push_str(", ");
        }
        value.push_str(header);
    }
    value
}

fn append_vary(headers: &mut HeaderMap, value: &str) {
    let mut combined: Option<String> = None;
    for existing in headers.get_all(header::VARY).iter() {
        let Ok(existing) = existing.to_str() else {
            continue;
        };
        if existing
            .split(',')
            .any(|part| part.trim().eq_ignore_ascii_case(value))
        {
            return;
        }
        match &mut combined {
            Some(combined) => {
                combined.push_str(", ");
                combined.push_str(existing);
            }
            None => combined = Some(existing.to_owned()),
        }
    }
    match combined {
        Some(mut combined) => {
            combined.push_str(", ");
            combined.push_str(value);
            if let Ok(header_value) = HeaderValue::from_str(&combined) {
                headers.insert(header::VARY, header_value);
            }
        }
        None => {
            if let Ok(header_value) = HeaderValue::from_str(value) {
                headers.insert(header::VARY, header_value);
            }
        }
    }
}

fn apply_cors<B>(response: &mut Response<B>, cors: Option<&CorsConfig>, origin: Option<&str>) {
    if let Some(cors) = cors {
        add_cors_headers(response, cors, origin);
    }
}

fn add_cors_headers<B>(response: &mut Response<B>, cors: &CorsConfig, origin: Option<&str>) {
    if matches!(cors.allow_origins, CorsOrigins::List(_)) {
        append_vary(response.headers_mut(), "Origin");
    }
    let Some(origin) = origin else {
        return;
    };
    let allow_origin = match &cors.allow_origins {
        CorsOrigins::Any => Some("*"),
        CorsOrigins::List(origins) if origins.iter().any(|allowed| allowed == origin) => {
            Some(origin)
        }
        CorsOrigins::List(_) => None,
    };
    if let Some(value) = allow_origin.and_then(|origin| HeaderValue::from_str(origin).ok()) {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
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

    fn list_cors() -> CorsConfig {
        CorsConfig {
            allow_origins: CorsOrigins::list(["https://app.example.com"]),
            ..CorsConfig::default()
        }
    }

    fn preflight_headers(
        origin: Option<&str>,
        method: Option<&str>,
        requested_headers: Option<&str>,
    ) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, HeaderValue::from_str(origin).unwrap());
        }
        if let Some(method) = method {
            headers.insert(
                header::ACCESS_CONTROL_REQUEST_METHOD,
                HeaderValue::from_str(method).unwrap(),
            );
        }
        if let Some(requested_headers) = requested_headers {
            headers.insert(
                header::ACCESS_CONTROL_REQUEST_HEADERS,
                HeaderValue::from_str(requested_headers).unwrap(),
            );
        }
        headers
    }

    fn header_str<B>(response: &Response<B>, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    #[test]
    fn cors_defaults_fail_closed_and_allow_authorization() {
        let cors = CorsConfig::default();
        assert_eq!(cors.allow_origins, CorsOrigins::List(Vec::new()));
        assert!(!cors.allow_origins.allows("https://app.example.com"));
        assert!(cors.allow_headers.contains("authorization"));
        assert!(cors.allow_headers.contains("mcp-param-*"));

        let allowed = CorsOrigins::list(["https://app.example.com"]);
        assert!(allowed.allows("https://app.example.com"));
        assert!(!allowed.allows("https://app.example.com/"));
        assert!(CorsOrigins::Any.allows("https://anything.example.com"));
    }

    #[test]
    fn cors_preflight_validates_origin_method_and_headers() {
        let cors = list_cors();

        let missing_origin =
            preflight_response(&preflight_headers(None, Some("POST"), None), &cors);
        assert_eq!(missing_origin.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            header_str(&missing_origin, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );

        let disallowed = preflight_response(
            &preflight_headers(Some("https://evil.example.com"), Some("POST"), None),
            &cors,
        );
        assert_eq!(disallowed.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            header_str(&disallowed, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );
        assert!(header_str(&disallowed, header::VARY).is_some_and(|vary| vary.contains("Origin")));

        let valid = preflight_response(
            &preflight_headers(
                Some("https://app.example.com"),
                Some("POST"),
                Some("Content-Type, authorization, MCP-Param-City"),
            ),
            &cors,
        );
        assert_eq!(valid.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header_str(&valid, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("https://app.example.com")
        );
        assert_eq!(
            header_str(&valid, header::ACCESS_CONTROL_ALLOW_METHODS),
            Some("POST, OPTIONS")
        );
        assert_eq!(
            header_str(&valid, header::ACCESS_CONTROL_MAX_AGE),
            Some("600")
        );
        let allow_headers =
            header_str(&valid, header::ACCESS_CONTROL_ALLOW_HEADERS).expect("allow headers");
        assert!(allow_headers.contains("authorization"));
        assert!(allow_headers.contains("MCP-Param-City"));
        assert!(!allow_headers.contains("mcp-param-*"));
        assert!(header_str(&valid, header::VARY).is_some_and(|vary| {
            vary.contains("Origin")
                && vary.contains("Access-Control-Request-Method")
                && vary.contains("Access-Control-Request-Headers")
        }));

        let disallowed_method = preflight_response(
            &preflight_headers(Some("https://app.example.com"), Some("DELETE"), None),
            &cors,
        );
        assert_eq!(disallowed_method.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            header_str(&disallowed_method, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("https://app.example.com")
        );

        let disallowed_header = preflight_response(
            &preflight_headers(
                Some("https://app.example.com"),
                Some("POST"),
                Some("x-not-allowed, xmcp-param-city"),
            ),
            &cors,
        );
        assert_eq!(disallowed_header.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn cors_any_origin_preflight_allows_wildcard_and_missing_origin() {
        let cors = CorsConfig {
            allow_origins: CorsOrigins::Any,
            ..CorsConfig::default()
        };

        let missing_origin =
            preflight_response(&preflight_headers(None, Some("POST"), None), &cors);
        assert_eq!(missing_origin.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header_str(&missing_origin, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("*")
        );

        let arbitrary = preflight_response(
            &preflight_headers(
                Some("https://anything.example.com"),
                Some("POST"),
                Some("mcp-param-query"),
            ),
            &cors,
        );
        assert_eq!(arbitrary.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header_str(&arbitrary, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("*")
        );
        assert!(!header_str(&arbitrary, header::VARY)
            .unwrap_or_default()
            .contains("Origin"));
    }

    #[test]
    fn cors_normal_response_headers_follow_origin_policy() {
        let list = list_cors();
        let mut matching = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(&mut matching, Some(&list), Some("https://app.example.com"));
        assert_eq!(
            header_str(&matching, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("https://app.example.com")
        );
        assert_eq!(header_str(&matching, header::VARY), Some("Origin"));

        let mut disallowed = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(
            &mut disallowed,
            Some(&list),
            Some("https://evil.example.com"),
        );
        assert_eq!(
            header_str(&disallowed, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );
        assert_eq!(header_str(&disallowed, header::VARY), Some("Origin"));

        let mut missing = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(&mut missing, Some(&list), None);
        assert_eq!(
            header_str(&missing, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );
        assert_eq!(header_str(&missing, header::VARY), Some("Origin"));

        let any = CorsConfig {
            allow_origins: CorsOrigins::Any,
            ..CorsConfig::default()
        };
        let mut wildcard = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(
            &mut wildcard,
            Some(&any),
            Some("https://anything.example.com"),
        );
        assert_eq!(
            header_str(&wildcard, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("*")
        );
        assert_eq!(header_str(&wildcard, header::VARY), None);

        let mut wildcard_missing = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(&mut wildcard_missing, Some(&any), None);
        assert_eq!(
            header_str(&wildcard_missing, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );
    }

    #[test]
    fn cors_vary_preserves_existing_values_and_deduplicates() {
        let mut response = build_response(StatusCode::OK, Bytes::new(), None);
        response
            .headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
        apply_cors(
            &mut response,
            Some(&list_cors()),
            Some("https://app.example.com"),
        );
        apply_cors(
            &mut response,
            Some(&list_cors()),
            Some("https://app.example.com"),
        );
        assert_eq!(
            header_str(&response, header::VARY),
            Some("Accept-Encoding, Origin")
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
