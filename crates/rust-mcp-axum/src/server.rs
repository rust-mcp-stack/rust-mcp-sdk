use super::{
    error::{TransportServerError, TransportServerResult},
    routes::mcp_routes_for_server,
};
use crate::AxumRuntime;
use axum::Router;
#[cfg(feature = "ssl")]
use axum_server::tls_rustls::RustlsConfig;
use axum_server::Handle;
#[cfg(any(feature = "auth", feature = "server-auth"))]
use rust_mcp_sdk::auth::AuthProvider;
#[cfg(any(feature = "auth", feature = "server-auth"))]
use rust_mcp_sdk::mcp_http::middleware::AuthMiddleware;
use rust_mcp_sdk::mcp_http::{
    Middleware, DEFAULT_MESSAGES_ENDPOINT, DEFAULT_SSE_ENDPOINT, DEFAULT_STREAMABLE_HTTP_ENDPOINT,
};
use rust_mcp_sdk::schema::schema_utils::{ClientMessage, ServerMessage};
use rust_mcp_sdk::{
    error::SdkResult,
    id_generator::{FastIdGenerator, UuidGenerator},
    mcp_http::{
        resolve_dns_middleware, DnsRebindingOptions, HealthHandler, McpAppState, McpHttpHandler,
    },
    IdGenerator, McpObserver, McpServerHandler, ServerDetails,
};
use rust_mcp_sdk::{SessionId, TransportOptions};
use std::{
    net::{SocketAddr, ToSocketAddrs},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::signal;

// Default client ping interval (12 seconds)
const DEFAULT_CLIENT_PING_INTERVAL: Duration = Duration::from_secs(12);
const GRACEFUL_SHUTDOWN_TIMEOUT_SECS: u64 = 5;

/// Drops an http:// or https:// prefix from the configured host.
fn strip_host_scheme(host: &str) -> &str {
    let Some((prefix, rest)) = host.split_once("://") else {
        return host;
    };
    if prefix.eq_ignore_ascii_case("http") || prefix.eq_ignore_ascii_case("https") {
        rest
    } else {
        host
    }
}

/// Lightweight mount configuration for BYO-server scenarios.
///
/// Use with [`crate::mcp_routes()`] to mount MCP endpoints on an existing Axum router.
/// Unlike [`AxumServerOptions`], this does not include server-level settings
/// (host, port, SSL, task store, etc.) — it only configures the route paths.
///
/// # Example
///
/// ```ignore
/// use rust_mcp_axum::{mcp_routes, McpMountOptions};
///
/// let mount = McpMountOptions {
///     streamable_http_endpoint: "/mcp".into(),
///     sse_endpoint: "/sse".into(),
///     sse_messages_endpoint: "/messages".into(),
///     health_endpoint: Some("/health".into()),
///     ..Default::default()
/// };
///
/// let app = axum::Router::new()
///     .route("/api/custom", get(my_handler))
///     .merge(mcp_routes(state, &mount, http_handler));
/// ```
pub use rust_mcp_sdk::mcp_http::McpMountOptions;

/// Configuration struct for the Axum server
/// Used to configure the AxumServer instance.
pub struct AxumServerOptions {
    /// Hostname or IP address the server will bind to (default: "127.0.0.1")
    pub host: String,

    /// Hostname or IP address the server will bind to (default: "8080")
    pub port: u16,

    /// Optional thread-safe session id generator to generate unique session IDs.
    pub session_id_generator: Option<Arc<dyn IdGenerator<SessionId>>>,

    /// Optional custom path for the Streamable HTTP endpoint (default: `/mcp`)
    pub custom_streamable_http_endpoint: Option<String>,

    /// Shared transport configuration used by the server
    pub transport_options: Arc<TransportOptions>,

    /// This setting only applies to streamable HTTP.
    /// If true, the server will return JSON responses instead of starting an SSE stream.
    /// This can be useful for simple request/response scenarios without streaming.
    /// Default is false (SSE streams are preferred).
    pub enable_json_response: Option<bool>,

    /// Interval between automatic ping messages sent to clients to detect disconnects
    pub ping_interval: Duration,

    /// Maximum size in bytes of an incoming HTTP request body. Requests larger
    /// than this are rejected with `413 Payload Too Large`.
    /// Defaults to 4 MiB when `None`.
    pub max_request_body_size: Option<usize>,
    /// Enables SSL/TLS if set to `true` (requires the `ssl` feature; enabling it
    /// without that feature fails validation).
    pub enable_ssl: bool,

    /// Path to the SSL/TLS certificate file (e.g., "cert.pem").
    /// Required if `enable_ssl` is `true`.
    pub ssl_cert_path: Option<String>,

    /// Path to the SSL/TLS private key file (e.g., "key.pem").
    /// Required if `enable_ssl` is `true`.
    pub ssl_key_path: Option<String>,

    /// DNS rebinding protection configuration (enabled by default).
    ///
    /// When `dns_rebinding_protection` is `true` and no `allowed_hosts` or
    /// `allowed_origins` are configured, `allowed_hosts` is auto-derived from
    /// `host:port` unless the bind address is a wildcard.
    pub dns_rebinding: DnsRebindingOptions,

    /// If set to true, the SSE transport will also be supported for backward compatibility (default: true)
    pub sse_support: bool,

    /// Optional custom path for the Server-Sent Events (SSE) endpoint (default: `/sse`)
    /// Applicable only if sse_support is true
    pub custom_sse_endpoint: Option<String>,

    /// Optional custom path for the MCP messages endpoint for sse (default: `/messages`)
    /// Applicable only if sse_support is true
    pub custom_messages_endpoint: Option<String>,

    /// Optional authentication provider for protecting MCP server.
    #[cfg(any(feature = "auth", feature = "server-auth"))]
    pub auth: Option<Arc<dyn AuthProvider>>,

    /// Path for the optional health-check endpoint.
    /// Set to `None` to **disable** the health check endpoint completely
    pub health_endpoint: Option<String>,

    /// Custom handler for the health endpoint.
    /// Only used when `health_endpoint` is `Some(_)`.
    /// - `None` → fast static `200 OK` response with minimal json payload `{"status":"ok", "sdk":"rust-mcp-sdk/x.x.x"}`
    /// - `Some(...)` → user-provided handler
    pub health_handler: Option<Arc<dyn HealthHandler>>,

    /// Optional observer for incoming/outgoing messages.
    /// Implementations should be fast and preferably non-blocking.
    pub message_observer: Option<Arc<dyn McpObserver<ClientMessage, ServerMessage>>>,

    /// Maximum number of concurrently-open `subscriptions/listen` streams.
    /// New listen requests beyond this are rejected with `429 Too Many Requests`.
    /// Defaults to [`rust_mcp_sdk::mcp_http::DEFAULT_MAX_LISTEN_STREAMS`] (1024).
    pub max_listen_streams: usize,
}

impl AxumServerOptions {
    /// Validates the server configuration options
    ///
    /// Ensures that the `ssl` feature is enabled and SSL-related paths are
    /// provided and valid when SSL is enabled.
    ///
    /// # Returns
    /// * `TransportServerResult<()>` - Ok if validation passes, Err with TransportServerError if invalid
    pub fn validate(&self) -> TransportServerResult<()> {
        #[cfg(not(feature = "ssl"))]
        if self.enable_ssl {
            return Err(TransportServerError::InvalidServerOptions(
                "'enable_ssl' requires the 'ssl' feature; enable it in Cargo.toml".into(),
            ));
        }

        if self.enable_ssl {
            if self.ssl_cert_path.is_none() || self.ssl_key_path.is_none() {
                return Err(TransportServerError::InvalidServerOptions(
                    "Both 'ssl_cert_path' and 'ssl_key_path' must be provided when SSL is enabled."
                        .into(),
                ));
            }

            if !Path::new(self.ssl_cert_path.as_deref().unwrap_or("")).is_file() {
                return Err(TransportServerError::InvalidServerOptions(
                    "'ssl_cert_path' does not point to a valid or existing file.".into(),
                ));
            }

            if !Path::new(self.ssl_key_path.as_deref().unwrap_or("")).is_file() {
                return Err(TransportServerError::InvalidServerOptions(
                    "'ssl_key_path' does not point to a valid or existing file.".into(),
                ));
            }
        }

        Ok(())
    }

    /// Resolves the server address from host and port
    ///
    /// Validates the configuration and converts the host/port into a SocketAddr.
    /// Handles scheme prefixes (http:// or https://) and logs warnings for mismatches.
    ///
    /// # Returns
    /// * `TransportServerResult<SocketAddr>` - The resolved server address or an error
    pub(crate) async fn resolve_server_address(&self) -> TransportServerResult<SocketAddr> {
        self.validate()?;

        if self.enable_ssl
            && self
                .host
                .split_once("://")
                .is_some_and(|(prefix, _)| prefix.eq_ignore_ascii_case("http"))
        {
            tracing::warn!("Warning: Ignoring http:// scheme for SSL; using hostname only");
        }
        let host = strip_host_scheme(&self.host);

        let addr = {
            let mut iter = (host, self.port)
                .to_socket_addrs()
                .map_err(|err| TransportServerError::ServerStartError(err.to_string()))?;
            match iter.next() {
                Some(addr) => addr,
                None => format!("{}:{}", host, self.port).parse().map_err(
                    |err: std::net::AddrParseError| {
                        TransportServerError::ServerStartError(err.to_string())
                    },
                )?,
            }
        };
        Ok(addr)
    }

    pub fn base_url(&self) -> String {
        format!(
            "{}://{}:{}",
            if self.enable_ssl { "https" } else { "http" },
            strip_host_scheme(&self.host),
            self.port
        )
    }
    pub fn streamable_http_url(&self) -> String {
        format!("{}{}", self.base_url(), self.streamable_http_endpoint())
    }
    pub fn sse_url(&self) -> String {
        format!("{}{}", self.base_url(), self.sse_endpoint())
    }
    pub fn sse_message_url(&self) -> String {
        format!("{}{}", self.base_url(), self.sse_messages_endpoint())
    }

    pub fn sse_endpoint(&self) -> &str {
        self.custom_sse_endpoint
            .as_deref()
            .unwrap_or(DEFAULT_SSE_ENDPOINT)
    }

    pub fn sse_messages_endpoint(&self) -> &str {
        self.custom_messages_endpoint
            .as_deref()
            .unwrap_or(DEFAULT_MESSAGES_ENDPOINT)
    }

    pub fn streamable_http_endpoint(&self) -> &str {
        self.custom_streamable_http_endpoint
            .as_deref()
            .unwrap_or(DEFAULT_STREAMABLE_HTTP_ENDPOINT)
    }

    /// Maximum incoming HTTP request body size in bytes, falling back to the
    /// default (4 MiB) when not configured.
    pub fn max_request_body_size(&self) -> usize {
        self.max_request_body_size
            .unwrap_or(rust_mcp_sdk::mcp_http::DEFAULT_MAX_REQUEST_BODY_SIZE)
    }

    /// Resolves the mount options from this server configuration.
    ///
    /// Prepares [`McpMountOptions`] by resolving custom endpoints to their
    /// default values when they are `None`.
    pub fn resolve_mount_options(&self) -> McpMountOptions {
        McpMountOptions {
            streamable_http_endpoint: self.streamable_http_endpoint().to_string(),
            sse_endpoint: self.sse_endpoint().to_string(),
            sse_messages_endpoint: self.sse_messages_endpoint().to_string(),
            health_endpoint: self.health_endpoint.clone(),
            max_request_body_size: self.max_request_body_size(),
        }
    }
}

/// Default implementation for AxumServerOptions
///
/// Provides default values for the server configuration, including 127.0.0.1 address,
/// port 8080, default Streamable HTTP endpoint, and 12-second ping interval.
impl Default for AxumServerOptions {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8080,
            custom_sse_endpoint: None,
            custom_streamable_http_endpoint: None,
            custom_messages_endpoint: None,
            ping_interval: DEFAULT_CLIENT_PING_INTERVAL,
            max_request_body_size: None,
            transport_options: Default::default(),
            enable_ssl: false,
            ssl_cert_path: None,
            ssl_key_path: None,
            session_id_generator: None,
            enable_json_response: None,
            sse_support: true,
            dns_rebinding: DnsRebindingOptions::default(),
            #[cfg(any(feature = "auth", feature = "server-auth"))]
            auth: None,
            health_endpoint: None,
            health_handler: None,
            message_observer: None,
            max_listen_streams: rust_mcp_sdk::mcp_http::DEFAULT_MAX_LISTEN_STREAMS,
        }
    }
}

/// Axum server struct for managing the Axum-based web server
pub struct AxumServer {
    app: Router,
    state: Arc<McpAppState>,
    pub(crate) options: AxumServerOptions,
    handle: Handle<SocketAddr>,
}

impl AxumServer {
    /// Creates a new AxumServer instance
    ///
    /// Initializes the server with the provided server details, handler, and options.
    ///
    /// # Arguments
    /// * `server_details` - Server identity, capabilities and instructions
    /// * `handler` - Shared MCP server handler with static lifetime
    /// * `server_options` - Server configuration options
    ///
    /// # Returns
    /// * `Self` - A new AxumServer instance
    pub fn new(
        server_details: ServerDetails,
        handler: Arc<dyn McpServerHandler + 'static>,
        mut server_options: AxumServerOptions,
    ) -> Self {
        let state: Arc<McpAppState> = Arc::new(McpAppState {
            id_generator: server_options
                .session_id_generator
                .take()
                .map_or(Arc::new(UuidGenerator {}), |g| Arc::clone(&g)),
            stream_id_gen: Arc::new(FastIdGenerator::new(Some("s_"))),
            server_details: Arc::new(server_details),
            handler,
            ping_interval: server_options.ping_interval,
            transport_options: Arc::clone(&server_options.transport_options),
            enable_json_response: server_options.enable_json_response.unwrap_or(false),
            message_observer: server_options.message_observer.take(),
            extensions: Arc::new(tokio::sync::RwLock::new(None)),
            active_listen_streams: Arc::new(tokio::sync::Mutex::new(Vec::new())),
            max_listen_streams: server_options.max_listen_streams,
            listen_hub: Default::default(),
        });

        // populate middlewares
        let mut middlewares: Vec<Arc<dyn Middleware>> = vec![];

        if let Some(dns) = resolve_dns_middleware(
            &mut server_options.dns_rebinding,
            &server_options.host,
            server_options.port,
        ) {
            middlewares.push(Arc::new(dns));
        }

        let http_handler = {
            #[cfg(any(feature = "auth", feature = "server-auth"))]
            {
                let auth_provider = server_options.auth.take();
                if let Some(auth_provider) = auth_provider.as_ref() {
                    middlewares.push(Arc::new(AuthMiddleware::new(auth_provider.clone())))
                }
                McpHttpHandler::new(
                    auth_provider,
                    middlewares,
                    server_options.health_handler.clone(),
                )
            }
            #[cfg(not(any(feature = "auth", feature = "server-auth")))]
            {
                McpHttpHandler::without_auth(middlewares, server_options.health_handler.clone())
            }
        };

        let mount_options = server_options.resolve_mount_options();
        let app = mcp_routes_for_server(
            Arc::clone(&state),
            &mount_options,
            http_handler,
            server_options.sse_support,
        );

        Self {
            app,
            state,
            options: server_options,
            handle: Handle::new(),
        }
    }

    /// Returns a shared reference to the application state
    ///
    /// # Returns
    /// * `Arc<McpAppState>` - Shared application state
    pub fn state(&self) -> Arc<McpAppState> {
        Arc::clone(&self.state)
    }

    /// Adds a new route to the server
    ///
    /// # Arguments
    /// * `path` - The route path (static string)
    /// * `route` - The Axum MethodRouter for handling the route
    ///
    /// # Returns
    /// * `Self` - The modified AxumServer instance
    pub fn with_route(mut self, path: &'static str, route: axum::routing::MethodRouter) -> Self {
        self.app = self.app.route(path, route);
        self
    }

    /// Generates server information string
    ///
    /// Constructs a string describing the server type, protocol, address, and SSE endpoint.
    ///
    /// # Arguments
    /// * `addr` - Optional SocketAddr; if None, resolves from options
    ///
    /// # Returns
    /// * `TransportServerResult<String>` - The server information string or an error
    pub async fn server_info(&self, addr: Option<SocketAddr>) -> TransportServerResult<String> {
        let addr = addr.unwrap_or(self.options.resolve_server_address().await?);
        let server_type = if self.options.enable_ssl {
            "SSL server"
        } else {
            "Server"
        };
        let protocol = if self.options.enable_ssl {
            "https"
        } else {
            "http"
        };

        let mut server_url = format!(
            "\n• Streamable HTTP {} is available at {}://{}{}",
            server_type,
            protocol,
            addr,
            self.options.streamable_http_endpoint()
        );

        if self.options.sse_support {
            let sse_url = format!(
                "\n• SSE {} is available at {}://{}{}",
                server_type,
                protocol,
                addr,
                self.options.sse_endpoint()
            );
            server_url.push_str(&sse_url);
        };

        Ok(server_url)
    }

    pub fn options(&self) -> &AxumServerOptions {
        &self.options
    }

    /// Starts the server with SSL support (available when "ssl" feature is enabled)
    ///
    /// # Arguments
    /// * `addr` - The server address to bind to
    ///
    /// # Returns
    /// * `TransportServerResult<()>` - Ok if the server starts successfully, Err otherwise
    #[cfg(feature = "ssl")]
    pub(crate) async fn start_ssl(self, addr: SocketAddr) -> TransportServerResult<()> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

        let config = RustlsConfig::from_pem_file(
            self.options.ssl_cert_path.as_deref().unwrap_or_default(),
            self.options.ssl_key_path.as_deref().unwrap_or_default(),
        )
        .await
        .map_err(|err| TransportServerError::SslCertError(err.to_string()))?;

        tracing::info!("{}", self.server_info(Some(addr)).await?);

        // Spawn a task to trigger shutdown on signal
        let handle_clone = self.handle.clone();
        let state_clone = self.state().clone();
        tokio::spawn(async move {
            shutdown_signal(handle_clone, state_clone).await;
        });

        let handle_clone = self.handle.clone();
        axum_server::bind_rustls(addr, config)
            .handle(handle_clone)
            .serve(self.app.into_make_service())
            .await
            .map_err(|err| TransportServerError::ServerStartError(err.to_string()))
    }

    /// Returns server handle that could be used for graceful shutdown
    pub fn server_handle(&self) -> Handle<SocketAddr> {
        self.handle.clone()
    }

    /// Starts the server without SSL
    ///
    /// # Arguments
    /// * `addr` - The server address to bind to
    ///
    /// # Returns
    /// * `TransportServerResult<()>` - Ok if the server starts successfully, Err otherwise
    pub(crate) async fn start_http(self, addr: SocketAddr) -> TransportServerResult<()> {
        tracing::info!("{}", self.server_info(Some(addr)).await?);

        // Spawn a task to trigger shutdown on signal
        let handle_clone = self.handle.clone();
        tokio::spawn(async move {
            shutdown_signal(handle_clone, self.state.clone()).await;
        });

        let handle_clone = self.handle.clone();
        axum_server::bind(addr)
            .handle(handle_clone)
            .serve(self.app.into_make_service())
            .await
            .map_err(|err| TransportServerError::ServerStartError(err.to_string()))
    }

    /// Starts the server, choosing SSL or HTTP based on configuration
    ///
    /// Resolves the server address and starts the server in either SSL or HTTP mode.
    /// Returns an error if SSL is requested but the "ssl" feature is not enabled.
    ///
    /// # Returns
    /// * `SdkResult<()>` - Ok if the server starts successfully, Err otherwise
    pub async fn start(self) -> SdkResult<()> {
        let runtime = AxumRuntime::create(self).await?;
        runtime.await_server().await
    }

    /// Similar to start() , but returns a AxumRuntime after server started
    ///
    /// AxumRuntime could be used to access sessions and send server initiated messages if needed
    ///
    /// # Returns
    /// * `SdkResult<AxumRuntime>` - Ok if the server starts successfully, Err otherwise
    pub async fn start_runtime(self) -> SdkResult<AxumRuntime> {
        AxumRuntime::create(self).await
    }
}

// Shutdown signal handler
async fn shutdown_signal(handle: Handle<SocketAddr>, state: Arc<McpAppState>) {
    // Wait for a Ctrl+C or SIGTERM signal. If registering a handler fails,
    // log it and keep waiting on the other signal rather than panicking.
    let ctrl_c = async {
        if let Err(error) = signal::ctrl_c().await {
            tracing::error!("Failed to install Ctrl+C handler: {error}");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match signal::unix::signal(signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!("Failed to install SIGTERM handler: {error}");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("Signal received, starting graceful shutdown");

    // Close long-lived `subscriptions/listen` streams first so the server can
    // finish draining in-flight requests without hanging on open SSE bodies.
    state.shutdown_all_listen_streams().await;

    // Trigger graceful shutdown with a timeout
    handle.graceful_shutdown(Some(Duration::from_secs(GRACEFUL_SHUTDOWN_TIMEOUT_SECS)));
}

#[cfg(test)]
mod tests {
    use super::*;

    use tempfile::NamedTempFile;

    #[test]
    fn test_server_options_base_url_custom() {
        let options = AxumServerOptions {
            host: String::from("127.0.0.1"),
            port: 8081,
            enable_ssl: true,
            ..Default::default()
        };
        assert_eq!(options.base_url(), "https://127.0.0.1:8081");
    }

    #[test]
    fn test_server_options_base_url_strips_scheme_prefix() {
        let options = AxumServerOptions {
            host: String::from("http://127.0.0.1"),
            port: 8081,
            ..Default::default()
        };
        assert_eq!(options.base_url(), "http://127.0.0.1:8081");

        let options = AxumServerOptions {
            host: String::from("HTTPS://api.example.com"),
            port: 443,
            enable_ssl: true,
            ..Default::default()
        };
        assert_eq!(options.base_url(), "https://api.example.com:443");
    }

    #[test]
    fn test_server_options_streamable_http_custom() {
        let options = AxumServerOptions {
            custom_streamable_http_endpoint: Some(String::from("/abcd/mcp")),
            host: String::from("127.0.0.1"),
            port: 8081,
            enable_ssl: true,
            ..Default::default()
        };
        assert_eq!(
            options.streamable_http_url(),
            "https://127.0.0.1:8081/abcd/mcp"
        );
        assert_eq!(options.streamable_http_endpoint(), "/abcd/mcp");
    }

    #[test]
    fn test_server_options_sse_custom() {
        let options = AxumServerOptions {
            custom_sse_endpoint: Some(String::from("/abcd/sse")),
            host: String::from("127.0.0.1"),
            port: 8081,
            enable_ssl: true,
            ..Default::default()
        };
        assert_eq!(options.sse_url(), "https://127.0.0.1:8081/abcd/sse");
        assert_eq!(options.sse_endpoint(), "/abcd/sse");
    }

    #[test]
    fn test_server_options_sse_messages_custom() {
        let options = AxumServerOptions {
            custom_messages_endpoint: Some(String::from("/abcd/messages")),
            ..Default::default()
        };
        assert_eq!(
            options.sse_message_url(),
            "http://127.0.0.1:8080/abcd/messages"
        );
        assert_eq!(options.sse_messages_endpoint(), "/abcd/messages");
    }

    #[test]
    fn test_server_options_validate() {
        let options = AxumServerOptions::default();
        assert!(options.validate().is_ok());

        // with ssl enabled but no cert or key provided, validate should fail
        let options = AxumServerOptions {
            enable_ssl: true,
            ..Default::default()
        };
        assert!(options.validate().is_err());

        // with ssl enabled and invalid cert/key paths, validate should fail
        let options = AxumServerOptions {
            enable_ssl: true,
            ssl_cert_path: Some(String::from("/invalid/path/to/cert.pem")),
            ssl_key_path: Some(String::from("/invalid/path/to/key.pem")),
            ..Default::default()
        };
        assert!(options.validate().is_err());

        // with ssl enabled and valid cert/key paths, validate should succeed
        let cert_file =
            NamedTempFile::with_suffix(".pem").expect("Expected to create test cert file");
        let ssl_cert_path = cert_file
            .path()
            .to_str()
            .expect("Expected to get cert path")
            .to_string();
        let key_file =
            NamedTempFile::with_suffix(".pem").expect("Expected to create test key file");
        let ssl_key_path = key_file
            .path()
            .to_str()
            .expect("Expected to get key path")
            .to_string();

        let options = AxumServerOptions {
            enable_ssl: true,
            ssl_cert_path: Some(ssl_cert_path),
            ssl_key_path: Some(ssl_key_path),
            ..Default::default()
        };
        #[cfg(feature = "ssl")]
        assert!(options.validate().is_ok());
        #[cfg(not(feature = "ssl"))]
        assert!(matches!(
            options.validate(),
            Err(TransportServerError::InvalidServerOptions(message))
                if message.contains("'ssl' feature")
        ));
    }

    #[tokio::test]
    async fn test_server_options_resolve_server_address() {
        let options = AxumServerOptions::default();
        assert!(options.resolve_server_address().await.is_ok());

        // valid host should still work
        let options = AxumServerOptions {
            host: String::from("8.6.7.5"),
            port: 309,
            ..Default::default()
        };
        assert!(options.resolve_server_address().await.is_ok());

        // valid host (prepended with http://) should still work
        let options = AxumServerOptions {
            host: String::from("http://8.6.7.5"),
            port: 309,
            ..Default::default()
        };
        assert!(options.resolve_server_address().await.is_ok());

        // invalid host should raise an error
        let options = AxumServerOptions {
            host: String::from("invalid-host"),
            port: 309,
            ..Default::default()
        };
        assert!(options.resolve_server_address().await.is_err());
    }

    #[cfg(feature = "ssl")]
    #[test]
    fn install_crypto_provider_idempotent() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    }
}
