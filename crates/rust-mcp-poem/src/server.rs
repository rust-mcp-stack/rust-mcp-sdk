use crate::routes::mcp_route_with_sse;
use poem::listener::TcpListener;
#[cfg(feature = "ssl")]
use poem::listener::{Listener, RustlsCertificate, RustlsConfig};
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

pub struct PoemServerOptions {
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

impl Default for PoemServerOptions {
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

pub struct PoemServer {
    route: poem::Route,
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

impl PoemServer {
    pub fn state(&self) -> Arc<McpAppState> {
        Arc::clone(&self.state)
    }

    pub async fn run(self) -> io::Result<()> {
        let addr = resolve_addr(&self.host, self.port).await?;
        let route = self.route;
        #[cfg(feature = "ssl")]
        if self.enable_ssl {
            let listener = tls_listener(
                addr,
                self.ssl_cert_path.as_deref(),
                self.ssl_key_path.as_deref(),
            )?;
            return poem::Server::new(listener).run(route).await;
        }
        let listener = TcpListener::bind(addr);
        poem::Server::new(listener).run(route).await
    }

    pub async fn run_with_shutdown<F>(self, shutdown: F) -> io::Result<()>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let addr = resolve_addr(&self.host, self.port).await?;
        let state = self.state.clone();
        let route = self.route;
        let signal = async move {
            shutdown.await;
            state.shutdown_all_listen_streams().await;
        };
        #[cfg(feature = "ssl")]
        if self.enable_ssl {
            let listener = tls_listener(
                addr,
                self.ssl_cert_path.as_deref(),
                self.ssl_key_path.as_deref(),
            )?;
            return poem::Server::new(listener)
                .run_with_graceful_shutdown(route, signal, None)
                .await;
        }
        let listener = TcpListener::bind(addr);
        poem::Server::new(listener)
            .run_with_graceful_shutdown(route, signal, None)
            .await
    }
}

pub fn create_poem_server(
    server_details: ServerDetails,
    handler: Arc<dyn McpServerHandler + 'static>,
    mut options: PoemServerOptions,
) -> PoemServer {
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
    let route = mcp_route_with_sse(
        Arc::clone(&state),
        http_handler,
        &options.mount_options,
        options.sse_support,
    );
    PoemServer {
        route,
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

#[cfg(feature = "ssl")]
fn tls_listener(
    addr: SocketAddr,
    cert_path: Option<&str>,
    key_path: Option<&str>,
) -> io::Result<impl Listener> {
    let cert = std::fs::read(cert_path.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "ssl_cert_path is required")
    })?)?;
    let key =
        std::fs::read(key_path.ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "ssl_key_path is required")
        })?)?;
    let config = RustlsConfig::new().fallback(RustlsCertificate::new().cert(cert).key(key));
    Ok(TcpListener::bind(addr).rustls(config))
}

async fn resolve_addr(host: &str, port: u16) -> io::Result<SocketAddr> {
    lookup_host((host, port))
        .await?
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "could not resolve host"))
}
