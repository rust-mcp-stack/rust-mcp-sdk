mod mcp;
#[cfg(test)]
mod smoke;
mod store;

use rust_mcp_sdk::ToMcpServerHandler;
use rust_mcp_warp::{create_warp_server, McpMountOptions, WarpServer, WarpServerOptions};
use std::io;
use std::sync::Arc;
use store::NoteStore;

fn build_server(host: String, port: u16, store: Arc<NoteStore>) -> WarpServer {
    let handler = mcp::NotesHandler::new(store).to_mcp_server_handler();
    create_warp_server(
        mcp::server_details(),
        handler,
        WarpServerOptions {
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
async fn main() -> io::Result<()> {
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
        .await
}
