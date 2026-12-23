mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum_server::Handle;
use rust_mcp_axum::{mcp_routes_without_fallback, McpMountOptions};
use rust_mcp_sdk::{
    mcp_http::{
        resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler, Middleware,
    },
    ToMcpServerHandler,
};
use store::NoteStore;

pub struct ByoApp {
    pub router: axum::Router,
    pub state: Arc<McpAppState>,
}

pub fn build_app(store: Arc<NoteStore>, host: &str, port: u16) -> ByoApp {
    let state = Arc::new(McpAppState::new(
        mcp::server_details(),
        mcp::NotesHandler::new(store.clone()).to_mcp_server_handler(),
    ));

    let mut dns_opts = DnsRebindingOptions::default();
    let mut middlewares: Vec<Arc<dyn Middleware>> = Vec::new();
    if let Some(dns) = resolve_dns_middleware(&mut dns_opts, host, port) {
        middlewares.push(Arc::new(dns));
    }
    let http_handler = McpHttpHandler::without_auth(middlewares, None);
    let mount = McpMountOptions {
        health_endpoint: Some("/health".into()),
        ..Default::default()
    };

    let mcp = mcp_routes_without_fallback(state.clone(), &mount, http_handler);
    let router = web::routes(store).merge(mcp).fallback(web::not_found);

    ByoApp { router, state }
}

async fn resolve_addr(host: &str, port: u16) -> std::io::Result<SocketAddr> {
    tokio::net::lookup_host((host, port))
        .await?
        .next()
        .ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::AddrNotAvailable, "host did not resolve")
        })
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt::init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8080);
    let addr = resolve_addr(&host, port).await?;

    let store = Arc::new(NoteStore::seeded());
    let app = build_app(store, &host, port);
    let handle = Handle::new();
    let server_handle = handle.clone();

    tracing::info!("Notes app listening on http://{host}:{port}");
    tracing::info!("  API:    GET /api/notes, GET /api/notes/{{id}}");
    tracing::info!("  MCP:    POST /mcp");
    tracing::info!("  Health: GET /health");

    let server = tokio::spawn(async move {
        axum_server::bind(addr)
            .handle(server_handle)
            .serve(app.router.into_make_service())
            .await
    });

    let _ = tokio::signal::ctrl_c().await;
    app.state.shutdown_all_listen_streams().await;
    handle.graceful_shutdown(Some(Duration::from_secs(5)));
    server
        .await
        .map_err(std::io::Error::other)?
        .map_err(std::io::Error::other)
}
