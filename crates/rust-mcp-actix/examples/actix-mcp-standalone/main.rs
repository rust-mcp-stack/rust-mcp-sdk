mod mcp;
#[cfg(test)]
mod smoke;
mod store;

use rust_mcp_actix::{create_actix_server, ActixServer, ActixServerOptions};
use rust_mcp_sdk::{error::SdkResult, ToMcpServerHandler};
use std::sync::Arc;
use store::NoteStore;

fn build_server(host: String, port: u16, store: Arc<NoteStore>) -> ActixServer {
    let handler = mcp::NotesHandler::new(store).to_mcp_server_handler();

    create_actix_server(
        mcp::server_details(),
        handler,
        ActixServerOptions {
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
    let runtime = server.start_runtime().await?;
    tracing::info!("MCP notes server listening on http://{host}:{port}/mcp (health: /health)");

    tokio::signal::ctrl_c()
        .await
        .expect("failed to install Ctrl+C handler");
    tracing::info!("Shutdown signal received, stopping server");
    runtime.graceful_shutdown(None);
    runtime.await_server().await
}
