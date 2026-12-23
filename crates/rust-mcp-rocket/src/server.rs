use crate::routes::mcp_routes_with_sse;
use rocket::fairing::{Fairing, Info, Kind};
use rocket::Route;
#[cfg(any(feature = "auth", feature = "server-auth"))]
use rust_mcp_sdk::auth::AuthProvider;
#[cfg(any(feature = "auth", feature = "server-auth"))]
use rust_mcp_sdk::mcp_http::middleware::AuthMiddleware;
use rust_mcp_sdk::mcp_http::{
    resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler, McpMountOptions,
    Middleware,
};
use rust_mcp_sdk::{McpServerHandler, ServerDetails};
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::lookup_host;

#[derive(Debug, thiserror::Error)]
pub enum RocketServerError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Rocket(#[from] Box<rocket::Error>),
    #[error("host did not resolve to an address")]
    UnresolvedHost,
    #[cfg(feature = "ssl")]
    #[error("ssl_cert_path and ssl_key_path are required when SSL is enabled")]
    MissingSslPaths,
}

pub struct RocketServerOptions {
    pub host: String,
    pub port: u16,
    pub mount_options: McpMountOptions,
    pub dns_rebinding: DnsRebindingOptions,
    pub sse_support: bool,
    #[cfg(any(feature = "auth", feature = "server-auth"))]
    pub auth: Option<Arc<dyn AuthProvider>>,
    #[cfg(feature = "ssl")]
    pub enable_ssl: bool,
    #[cfg(feature = "ssl")]
    pub ssl_cert_path: Option<String>,
    #[cfg(feature = "ssl")]
    pub ssl_key_path: Option<String>,
}

impl Default for RocketServerOptions {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 8080,
            mount_options: McpMountOptions::default(),
            dns_rebinding: DnsRebindingOptions::default(),
            sse_support: true,
            #[cfg(any(feature = "auth", feature = "server-auth"))]
            auth: None,
            #[cfg(feature = "ssl")]
            enable_ssl: false,
            #[cfg(feature = "ssl")]
            ssl_cert_path: None,
            #[cfg(feature = "ssl")]
            ssl_key_path: None,
        }
    }
}

pub struct RocketServer {
    routes: Vec<Route>,
    host: String,
    port: u16,
    state: Arc<McpAppState>,
    #[cfg(feature = "ssl")]
    enable_ssl: bool,
    #[cfg(feature = "ssl")]
    ssl_cert_path: Option<String>,
    #[cfg(feature = "ssl")]
    ssl_key_path: Option<String>,
}

impl RocketServer {
    pub fn state(&self) -> Arc<McpAppState> {
        Arc::clone(&self.state)
    }

    pub fn routes(&self) -> Vec<Route> {
        self.routes.clone()
    }

    pub async fn run(self) -> Result<(), RocketServerError> {
        let addr = resolve_addr(&self.host, self.port).await?;
        let rocket = self.build(addr)?;
        rocket.launch().await.map_err(Box::new)?;
        Ok(())
    }

    pub async fn run_with_shutdown<F>(self, shutdown: F) -> Result<(), RocketServerError>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let addr = resolve_addr(&self.host, self.port).await?;
        let rocket = self.build(addr)?.ignite().await.map_err(Box::new)?;
        let shutdown_handle = rocket.shutdown();
        let state = Arc::clone(&self.state);
        tokio::spawn(async move {
            shutdown.await;
            state.shutdown_all_listen_streams().await;
            shutdown_handle.notify();
        });
        rocket.launch().await.map_err(Box::new)?;
        Ok(())
    }

    fn build(&self, addr: SocketAddr) -> Result<rocket::Rocket<rocket::Build>, RocketServerError> {
        #[allow(unused_mut)]
        let mut figment = rocket::Config::figment()
            .merge(("address", addr.ip()))
            .merge(("port", addr.port()));

        #[cfg(feature = "ssl")]
        if self.enable_ssl {
            let cert = self
                .ssl_cert_path
                .as_deref()
                .ok_or(RocketServerError::MissingSslPaths)?;
            let key = self
                .ssl_key_path
                .as_deref()
                .ok_or(RocketServerError::MissingSslPaths)?;
            figment = figment.merge(("tls", rocket::config::TlsConfig::from_paths(cert, key)));
        }

        Ok(rocket::custom(figment)
            .attach(CloseListenStreams(Arc::clone(&self.state)))
            .mount("/", self.routes.clone()))
    }
}

pub fn create_rocket_server(
    server_details: ServerDetails,
    handler: Arc<dyn McpServerHandler + 'static>,
    mut options: RocketServerOptions,
) -> RocketServer {
    let state = Arc::new(McpAppState::new(server_details, handler));
    let mut middlewares: Vec<Arc<dyn Middleware>> = Vec::new();
    if let Some(dns) =
        resolve_dns_middleware(&mut options.dns_rebinding, &options.host, options.port)
    {
        middlewares.push(Arc::new(dns) as _);
    }

    let http_handler = Arc::new({
        #[cfg(any(feature = "auth", feature = "server-auth"))]
        {
            let auth_provider = options.auth.take();
            if let Some(auth_provider) = auth_provider.as_ref() {
                middlewares.push(Arc::new(AuthMiddleware::new(auth_provider.clone())));
            }
            McpHttpHandler::new(auth_provider, middlewares, None)
        }
        #[cfg(not(any(feature = "auth", feature = "server-auth")))]
        {
            McpHttpHandler::without_auth(middlewares, None)
        }
    });

    let routes = mcp_routes_with_sse(
        Arc::clone(&state),
        http_handler,
        &options.mount_options,
        options.sse_support,
    );

    RocketServer {
        routes,
        host: options.host,
        port: options.port,
        state,
        #[cfg(feature = "ssl")]
        enable_ssl: options.enable_ssl,
        #[cfg(feature = "ssl")]
        ssl_cert_path: options.ssl_cert_path.take(),
        #[cfg(feature = "ssl")]
        ssl_key_path: options.ssl_key_path.take(),
    }
}

struct CloseListenStreams(Arc<McpAppState>);

#[rocket::async_trait]
impl Fairing for CloseListenStreams {
    fn info(&self) -> Info {
        Info {
            name: "MCP listen stream shutdown",
            kind: Kind::Liftoff,
        }
    }

    async fn on_liftoff(&self, rocket: &rocket::Rocket<rocket::Orbit>) {
        let shutdown = rocket.shutdown();
        let state = Arc::clone(&self.0);
        tokio::spawn(async move {
            shutdown.await;
            state.shutdown_all_listen_streams().await;
        });
    }
}

async fn resolve_addr(host: &str, port: u16) -> io::Result<SocketAddr> {
    lookup_host((host, port))
        .await?
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "could not resolve host"))
}
