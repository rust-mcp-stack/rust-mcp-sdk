mod mcp;
#[cfg(test)]
mod smoke;
mod store;

use rust_mcp_rocket::{create_rocket_server, McpMountOptions, RocketServer, RocketServerOptions};
use rust_mcp_sdk::ToMcpServerHandler;
use std::sync::Arc;
use store::NoteStore;

fn build_server(host: String, port: u16, store: Arc<NoteStore>) -> RocketServer {
    let handler = mcp::NotesHandler::new(store).to_mcp_server_handler();
    create_rocket_server(
        mcp::server_details(),
        handler,
        RocketServerOptions {
            host,
            port,
            mount_options: McpMountOptions {
                health_endpoint: Some("/health".into()),
                ..Default::default()
            },
            sse_support: false,
            ..Default::default()
        },
    )
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8080);

    let store = Arc::new(NoteStore::seeded());
    let server = build_server(host.clone(), port, store);
    tracing::info!("MCP notes server listening on http://{host}:{port}/mcp (health: /health)");

    server
        .run_with_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
