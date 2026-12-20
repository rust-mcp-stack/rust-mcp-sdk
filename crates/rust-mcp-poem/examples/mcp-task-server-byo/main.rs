mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use poem::{EndpointExt, Route};
use rust_mcp_poem::{mcp_route_with_sse, McpMountOptions};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler};
use rust_mcp_sdk::ToMcpServerHandler;
use std::sync::Arc;
use store::TaskStore;

pub fn build_route(store: Arc<TaskStore>) -> impl poem::Endpoint {
    let state = Arc::new(McpAppState::new(
        mcp::server_details(),
        mcp::TaskBoardHandler::new(store.clone()).to_mcp_server_handler(),
    ));
    let handler = Arc::new(McpHttpHandler::without_auth(vec![], None));
    let mcp = mcp_route_with_sse(
        state,
        handler,
        &McpMountOptions {
            health_endpoint: Some("/health".into()),
            ..Default::default()
        },
        false,
    );
    Route::new()
        .nest("/", mcp)
        .at("/api/tasks", web::list_tasks)
        .at("/api/tasks/:id", web::get_task)
        .data(store)
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt::init();
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8080);
    let store = Arc::new(TaskStore::seeded().await);
    let route = build_route(store);
    let listener = poem::listener::TcpListener::bind(format!("{host}:{port}"));
    poem::Server::new(listener)
        .run_with_graceful_shutdown(
            route,
            async {
                let _ = tokio::signal::ctrl_c().await;
            },
            None,
        )
        .await
}
