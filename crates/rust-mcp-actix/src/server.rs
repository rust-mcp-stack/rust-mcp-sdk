use crate::options::ActixServerOptions;
use crate::ActixRuntime;
#[cfg(any(feature = "auth", feature = "server-auth"))]
use rust_mcp_sdk::mcp_http::middleware::AuthMiddleware;
use rust_mcp_sdk::mcp_http::{resolve_dns_middleware, Middleware};
use rust_mcp_sdk::{
    error::SdkResult,
    id_generator::{FastIdGenerator, UuidGenerator},
    mcp_http::McpAppState,
    mcp_http::McpHttpHandler,
    mcp_server::McpServerHandler,
    ServerDetails,
};
use std::sync::Arc;

/// Turnkey Actix MCP server.
///
/// Created via [`create_actix_server()`](crate::create_actix_server) and started
/// with `.start()` or `.start_runtime()`.
pub struct ActixServer {
    pub(crate) state: Arc<McpAppState>,
    pub(crate) handler: Arc<McpHttpHandler>,
    pub(crate) options: ActixServerOptions,
}

impl ActixServer {
    /// Creates a new `ActixServer` instance.
    pub fn new(
        server_details: ServerDetails,
        handler: Arc<dyn McpServerHandler + 'static>,
        mut server_options: ActixServerOptions,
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

        let mut middlewares: Vec<Arc<dyn Middleware>> = vec![];

        if let Some(dns) = resolve_dns_middleware(
            &mut server_options.dns_rebinding,
            &server_options.host,
            server_options.port,
        ) {
            middlewares.push(Arc::new(dns));
        }

        let http_handler = Arc::new({
            #[cfg(any(feature = "auth", feature = "server-auth"))]
            {
                let auth_provider = server_options.auth.take();
                if let Some(auth_provider) = auth_provider.as_ref() {
                    middlewares.push(Arc::new(AuthMiddleware::new(auth_provider.clone())));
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
        });

        ActixServer {
            state,
            handler: http_handler,
            options: server_options,
        }
    }

    /// Returns a shared reference to the application state.
    pub fn state(&self) -> Arc<McpAppState> {
        self.state.clone()
    }

    /// Returns the server configuration.
    pub fn options(&self) -> &ActixServerOptions {
        &self.options
    }

    /// Generates the server info string for startup logging.
    pub fn server_info(&self, addr: Option<std::net::SocketAddr>) -> Result<String, String> {
        let addr = addr.unwrap_or(self.options.resolve_server_address()?);
        let mut info = format!(
            "\n  Streamable HTTP Server is available at http://{}{}",
            addr,
            self.options.streamable_http_endpoint()
        );
        if self.options.sse_support {
            info.push_str(&format!(
                "\n  SSE Server is available at http://{}{}",
                addr,
                self.options.sse_endpoint()
            ));
        }
        Ok(info)
    }

    /// Starts the server and blocks until shutdown.
    pub async fn start(self) -> SdkResult<()> {
        let runtime = ActixRuntime::create(self).await?;
        runtime.await_server().await
    }

    /// Starts the server and returns a runtime handle.
    pub async fn start_runtime(self) -> SdkResult<ActixRuntime> {
        ActixRuntime::create(self).await
    }
}
