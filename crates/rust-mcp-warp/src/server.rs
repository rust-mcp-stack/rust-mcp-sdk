use crate::filter::build_mcp_filter;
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
use tokio::net::{lookup_host, TcpListener};
use warp::filters::BoxedFilter;
use warp::Filter;

pub struct WarpServerOptions {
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

impl Default for WarpServerOptions {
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

pub struct WarpServer {
    filter: BoxedFilter<(warp::reply::Response,)>,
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

impl WarpServer {
    pub fn state(&self) -> Arc<McpAppState> {
        Arc::clone(&self.state)
    }

    pub fn filter(&self) -> BoxedFilter<(warp::reply::Response,)> {
        self.filter.clone()
    }

    pub async fn run(self) -> io::Result<()> {
        let addr = resolve_addr(&self.host, self.port).await?;
        #[cfg(feature = "ssl")]
        if self.enable_ssl {
            let cert = self.ssl_cert_path.clone().unwrap_or_default();
            let key = self.ssl_key_path.clone().unwrap_or_default();
            return run_tls(self.filter, addr, &cert, &key, std::future::pending::<()>()).await;
        }
        let listener = TcpListener::bind(addr).await?;
        warp::serve(self.filter).incoming(listener).run().await;
        Ok(())
    }

    pub async fn run_with_shutdown<F>(self, shutdown: F) -> io::Result<()>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let state = self.state.clone();
        let shutdown = async move {
            shutdown.await;
            state.shutdown_all_listen_streams().await;
        };
        let addr = resolve_addr(&self.host, self.port).await?;
        #[cfg(feature = "ssl")]
        if self.enable_ssl {
            let cert = self.ssl_cert_path.clone().unwrap_or_default();
            let key = self.ssl_key_path.clone().unwrap_or_default();
            return run_tls(self.filter, addr, &cert, &key, shutdown).await;
        }
        let listener = TcpListener::bind(addr).await?;
        warp::serve(self.filter)
            .incoming(listener)
            .graceful(shutdown)
            .run()
            .await;
        Ok(())
    }
}

pub fn create_warp_server(
    server_details: ServerDetails,
    handler: Arc<dyn McpServerHandler + 'static>,
    mut options: WarpServerOptions,
) -> WarpServer {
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
    let filter = build_mcp_filter(
        state.clone(),
        http_handler,
        &options.mount_options,
        options.sse_support,
    )
    .boxed();

    WarpServer {
        filter,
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

async fn resolve_addr(host: &str, port: u16) -> io::Result<SocketAddr> {
    lookup_host((host, port))
        .await?
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "could not resolve host"))
}

#[cfg(feature = "ssl")]
async fn run_tls<F>(
    filter: BoxedFilter<(warp::reply::Response,)>,
    addr: SocketAddr,
    cert_path: &str,
    key_path: &str,
    shutdown: F,
) -> io::Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let config = load_rustls_config(cert_path, key_path)?;
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind(addr).await?;
    let mut shutdown = Box::pin(shutdown);
    let mut connections = tokio::task::JoinSet::new();
    let graceful = hyper_util::server::graceful::GracefulShutdown::new();

    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            result = listener.accept() => {
                let (stream, _) = result?;
                let acceptor = acceptor.clone();
                let filter = filter.clone();
                let watcher = graceful.watcher();
                connections.spawn(async move {
                    let Ok(stream) = acceptor.accept(stream).await else {
                        return;
                    };
                    let service = hyper_util::service::TowerToHyperService::new(
                        warp::service(filter),
                    );
                    let io = hyper_util::rt::TokioIo::new(stream);
                    let builder = hyper_util::server::conn::auto::Builder::new(
                        hyper_util::rt::TokioExecutor::new(),
                    );
                    let connection = builder.serve_connection_with_upgrades(io, service);
                    let _ = watcher.watch(connection).await;
                });
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }

    graceful.shutdown().await;
    while connections.join_next().await.is_some() {}
    Ok(())
}

#[cfg(feature = "ssl")]
fn load_rustls_config(cert_path: &str, key_path: &str) -> io::Result<rustls::ServerConfig> {
    use rustls::pki_types::pem::{Error as PemError, PemObject};
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use std::io::{Error, ErrorKind};

    let map_err = |e: PemError| match e {
        PemError::Io(io) => io,
        other => Error::new(ErrorKind::InvalidData, other),
    };

    let certs = CertificateDer::pem_file_iter(cert_path)
        .map_err(map_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(map_err)?;
    let key = PrivateKeyDer::from_pem_file(key_path).map_err(map_err)?;

    let provider = rustls::crypto::aws_lc_rs::default_provider();
    rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::new(ErrorKind::InvalidInput, e))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| Error::new(ErrorKind::InvalidInput, e))
}

#[cfg(all(test, feature = "ssl"))]
mod tests {
    use super::*;

    #[test]
    fn missing_tls_files_return_error() {
        assert!(load_rustls_config("", "").is_err());
    }
}
