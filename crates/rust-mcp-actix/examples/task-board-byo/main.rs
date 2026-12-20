mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use actix_web::{middleware::Logger, App, HttpServer};
use rust_mcp_actix::{mcp_configure, McpMountOptions};
use rust_mcp_sdk::{
    mcp_http::{
        resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler, Middleware,
    },
    ToMcpServerHandler,
};
use std::sync::Arc;
use store::TaskStore;

struct McpLayer {
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    mount_opts: McpMountOptions,
}

impl McpLayer {
    fn new(store: Arc<TaskStore>, host: &str, port: u16) -> Self {
        let state = Arc::new(McpAppState::new(
            mcp::server_details(),
            mcp::TaskBoardHandler::new(store).to_mcp_server_handler(),
        ));

        // Match create_actix_server's default DNS-rebinding protection.
        // Wildcard binds need explicit allowed_hosts.
        let mut dns_opts = DnsRebindingOptions::default();
        let mut middlewares: Vec<Arc<dyn Middleware>> = vec![];
        if let Some(dns) = resolve_dns_middleware(&mut dns_opts, host, port) {
            middlewares.push(Arc::new(dns));
        }

        let http_handler = Arc::new(McpHttpHandler::without_auth(middlewares, None));
        let mount_opts = McpMountOptions {
            health_endpoint: Some("/health".into()),
            ..Default::default()
        };

        Self {
            state,
            http_handler,
            mount_opts,
        }
    }
}

/// Mounts MCP alongside the host app's routes and 404 handler.
fn configure_app(cfg: &mut actix_web::web::ServiceConfig, store: Arc<TaskStore>, mcp: &McpLayer) {
    mcp_configure(
        cfg,
        mcp.state.clone(),
        mcp.http_handler.clone(),
        &mcp.mount_opts,
    );
    web::configure_routes(cfg, store);
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt::init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(8080);

    let store = Arc::new(TaskStore::seeded().await);
    let mcp = Arc::new(McpLayer::new(store.clone(), &host, port));

    tracing::info!("BYO Actix app listening on http://{host}:{port}");
    tracing::info!("  • Ordinary API: http://{host}:{port}/api/tasks");
    tracing::info!("  • MCP (POST):   http://{host}:{port}/mcp");
    tracing::info!("  • Health:       http://{host}:{port}/health");

    let mcp_state = mcp.state.clone();
    let server = HttpServer::new(move || {
        let store = store.clone();
        let mcp = mcp.clone();
        App::new()
            .wrap(Logger::default())
            .configure(move |cfg| configure_app(cfg, store, &mcp))
            .default_service(actix_web::web::route().to(web::not_found))
    })
    .bind((host.as_str(), port))?
    .run();

    let handle = server.handle();
    let shutdown_task = tokio::spawn(async move {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
        mcp_state.shutdown_all_listen_streams().await;
        handle.stop(true).await;
    });

    let res = server.await;
    let _ = shutdown_task.await;
    res
}
