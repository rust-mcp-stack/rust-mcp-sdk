mod mcp;
#[cfg(test)]
mod smoke;
mod store;

use rust_mcp_axum::{create_axum_server, AxumServer, AxumServerOptions};
use rust_mcp_sdk::{error::SdkResult, ToMcpServerHandler};
use std::sync::Arc;
use store::NoteStore;

fn build_server(host: String, port: u16, store: Arc<NoteStore>) -> AxumServer {
    let handler = mcp::NotesHandler::new(store).to_mcp_server_handler();

    create_axum_server(
        mcp::server_details(),
        handler,
        AxumServerOptions {
            host,
            port,
            sse_support: false,
            health_endpoint: Some("/health".into()),
            ..Default::default()
        },
    )
}

#[tokio::main]
async fn main() -> SdkResult<()> {
    tracing_subscriber::fmt::init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8080);

    let store = Arc::new(NoteStore::seeded());
    let server = build_server(host.clone(), port, store);

    // DNS-rebinding protection is on by default; wildcard binds need explicit
    // `DnsRebindingOptions::allowed_hosts`.
    tracing::info!("MCP notes server listening on http://{host}:{port}/mcp (health: /health)");
    server.start().await
}
