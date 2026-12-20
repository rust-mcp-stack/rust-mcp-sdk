use crate::filter::mcp_filter;
use rust_mcp_sdk::mcp_http::{
    resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler, McpMountOptions,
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
}

impl Default for WarpServerOptions {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 8080,
            mount_options: McpMountOptions::default(),
            dns_rebinding: DnsRebindingOptions::default(),
        }
    }
}

pub struct WarpServer {
    filter: BoxedFilter<(warp::reply::Response,)>,
    host: String,
    port: u16,
    state: Arc<McpAppState>,
}

impl WarpServer {
    pub fn state(&self) -> Arc<McpAppState> {
        Arc::clone(&self.state)
    }

    pub fn filter(&self) -> BoxedFilter<(warp::reply::Response,)> {
        self.filter.clone()
    }

    pub async fn run(self) -> io::Result<()> {
        let listener = TcpListener::bind(resolve_addr(&self.host, self.port).await?).await?;
        warp::serve(self.filter).incoming(listener).run().await;
        Ok(())
    }

    pub async fn run_with_shutdown<F>(self, shutdown: F) -> io::Result<()>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let listener = TcpListener::bind(resolve_addr(&self.host, self.port).await?).await?;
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
    let mut middlewares = Vec::new();
    if let Some(dns) =
        resolve_dns_middleware(&mut options.dns_rebinding, &options.host, options.port)
    {
        middlewares.push(Arc::new(dns) as _);
    }
    let http_handler = Arc::new(McpHttpHandler::without_auth(middlewares, None));
    let filter = mcp_filter(state.clone(), http_handler, &options.mount_options).boxed();

    WarpServer {
        filter,
        host: options.host,
        port: options.port,
        state,
    }
}

async fn resolve_addr(host: &str, port: u16) -> io::Result<SocketAddr> {
    lookup_host((host, port))
        .await?
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "could not resolve host"))
}
