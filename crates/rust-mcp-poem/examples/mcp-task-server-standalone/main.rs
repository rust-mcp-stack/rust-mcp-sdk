mod mcp;
#[cfg(test)]
mod smoke;
mod store;

use poem::Route;
use rust_mcp_poem::{create_poem_server, mcp_route_with_sse, McpMountOptions, PoemServerOptions};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler};
use rust_mcp_sdk::ToMcpServerHandler;
use std::sync::Arc;
use store::TaskStore;

#[cfg_attr(not(test), allow(dead_code))]
fn build_route(store: Arc<TaskStore>) -> Route {
    let state = Arc::new(McpAppState::new(
        mcp::server_details(),
        mcp::TaskBoardHandler::new(store).to_mcp_server_handler(),
    ));
    let handler = Arc::new(McpHttpHandler::without_auth(vec![], None));
    mcp_route_with_sse(
        state,
        handler,
        &McpMountOptions {
            health_endpoint: Some("/health".into()),
            ..Default::default()
        },
        false,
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
    let store = Arc::new(TaskStore::seeded().await);
    let handler = mcp::TaskBoardHandler::new(store).to_mcp_server_handler();
    let server = create_poem_server(
        mcp::server_details(),
        handler,
        PoemServerOptions {
            host,
            port,
            mount_options: McpMountOptions {
                health_endpoint: Some("/health".into()),
                ..Default::default()
            },
            sse_support: false,
            ..Default::default()
        },
    );
    server
        .run_with_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
