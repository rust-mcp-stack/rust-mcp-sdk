mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use actix_web::{dev::Server, middleware::DefaultHeaders, middleware::Logger, App, HttpServer};
use rust_mcp_actix::{mcp_configure, McpMountOptions};
use rust_mcp_sdk::{
    mcp_http::{
        resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler, Middleware,
    },
    ToMcpServerHandler,
};
use std::sync::Arc;
use store::NoteStore;

struct McpLayer {
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    mount_opts: McpMountOptions,
}

impl McpLayer {
    /// Builds MCP state for `store` with the DNS-rebinding defaults of
    /// `create_actix_server`. Wildcard binds need explicit allowed hosts.
    fn new(store: Arc<NoteStore>, host: &str, port: u16) -> Self {
        let state = Arc::new(McpAppState::new(
            mcp::server_details(),
            mcp::NotesHandler::new(store).to_mcp_server_handler(),
        ));

        let mut dns_opts = DnsRebindingOptions::default();
        let mut middlewares: Vec<Arc<dyn Middleware>> = Vec::new();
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

fn configure_app(cfg: &mut actix_web::web::ServiceConfig, store: Arc<NoteStore>, mcp: &McpLayer) {
    mcp_configure(
        cfg,
        mcp.state.clone(),
        mcp.http_handler.clone(),
        &mcp.mount_opts,
    );
    web::configure_routes(cfg, store);
}

fn build_http_server(
    host: &str,
    port: u16,
    store: Arc<NoteStore>,
) -> std::io::Result<(Server, Arc<McpAppState>)> {
    let mcp = Arc::new(McpLayer::new(store.clone(), host, port));
    let state = mcp.state.clone();
    let server = HttpServer::new(move || {
        let store = store.clone();
        let mcp = mcp.clone();
        App::new()
            .wrap(Logger::default())
            .wrap(DefaultHeaders::new().add(("x-notes-example", "byo")))
            .configure(move |cfg| configure_app(cfg, store.clone(), &mcp))
            .default_service(actix_web::web::route().to(web::not_found))
    })
    .bind((host, port))?
    .run();
    Ok((server, state))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt::init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8080);

    let store = Arc::new(NoteStore::seeded());
    let (server, state) = build_http_server(&host, port, store)?;
    let handle = server.handle();

    tracing::info!("Notes app listening on http://{host}:{port}");
    tracing::info!("  API:    GET /api/notes, GET /api/notes/{{id}}");
    tracing::info!("  MCP:    POST /mcp");
    tracing::info!("  Health: GET /health");

    let shutdown_task = tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        state.shutdown_all_listen_streams().await;
        handle.stop(true).await;
    });

    let result = server.await;
    let _ = shutdown_task.await;
    result
}
