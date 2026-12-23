mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use std::sync::Arc;

use poem::{EndpointExt, Route};
use rust_mcp_poem::{mcp_route_with_sse, McpMountOptions};
use rust_mcp_sdk::mcp_http::{
    resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler, Middleware,
};
use rust_mcp_sdk::ToMcpServerHandler;
use store::NoteStore;

pub fn build_route(
    store: Arc<NoteStore>,
    host: &str,
    port: u16,
) -> (impl poem::Endpoint, Arc<McpAppState>) {
    let state = Arc::new(McpAppState::new(
        mcp::server_details(),
        mcp::NotesHandler::new(store.clone()).to_mcp_server_handler(),
    ));

    let mut dns_opts = DnsRebindingOptions::default();
    let mut middlewares: Vec<Arc<dyn Middleware>> = Vec::new();
    if let Some(dns) = resolve_dns_middleware(&mut dns_opts, host, port) {
        middlewares.push(Arc::new(dns) as _);
    }
    let handler = Arc::new(McpHttpHandler::without_auth(middlewares, None));
    let mcp = mcp_route_with_sse(
        state.clone(),
        handler,
        &McpMountOptions {
            health_endpoint: Some("/health".into()),
            ..Default::default()
        },
        false,
    );
    let route = Route::new()
        .nest("/", mcp)
        .at("/api/notes", web::list_notes)
        .at("/api/notes/:id", web::get_note)
        .data(store);
    (route, state)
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
    let (route, state) = build_route(store, &host, port);
    let listener = poem::listener::TcpListener::bind(format!("{host}:{port}"));

    tracing::info!("Notes app listening on http://{host}:{port}");
    tracing::info!("  API:    GET /api/notes, GET /api/notes/{{id}}");
    tracing::info!("  MCP:    POST /mcp");
    tracing::info!("  Health: GET /health");

    poem::Server::new(listener)
        .run_with_graceful_shutdown(
            route,
            async move {
                let _ = tokio::signal::ctrl_c().await;
                state.shutdown_all_listen_streams().await;
            },
            None,
        )
        .await
}
