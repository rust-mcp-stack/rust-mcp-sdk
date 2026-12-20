mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use bytes::Bytes;
use rust_mcp_sdk::mcp_http::{
    resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler,
};
use rust_mcp_sdk::ToMcpServerHandler;
use rust_mcp_warp::{mcp_filter_with_sse, McpMountOptions};
use serde_json::json;
use std::io;
use std::sync::Arc;
use store::TaskStore;
use warp::{Filter, Rejection, Reply};

fn build_filter(
    store: Arc<TaskStore>,
    host: &str,
    port: u16,
) -> impl Filter<Extract = (warp::reply::Response,), Error = Rejection> + Clone {
    let state = Arc::new(McpAppState::new(
        mcp::server_details(),
        mcp::TaskBoardHandler::new(store.clone()).to_mcp_server_handler(),
    ));

    let mut dns_opts = DnsRebindingOptions::default();
    let mut middlewares = Vec::new();
    if let Some(dns) = resolve_dns_middleware(&mut dns_opts, host, port) {
        middlewares.push(Arc::new(dns) as _);
    }
    let http_handler = Arc::new(McpHttpHandler::without_auth(middlewares, None));
    let mount = McpMountOptions {
        health_endpoint: Some("/health".into()),
        ..Default::default()
    };

    mcp_filter_with_sse(state, http_handler, &mount, false)
        .or(web::routes(store))
        .unify()
}

async fn handle_rejection(error: Rejection) -> Result<warp::reply::Response, Rejection> {
    if error.is_not_found() {
        let body = serde_json::to_vec(&json!({ "error": "host-404" })).unwrap();
        return Ok(http::Response::builder()
            .status(http::StatusCode::NOT_FOUND)
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(Bytes::from(body))
            .unwrap()
            .into_response());
    }
    Err(error)
}

#[tokio::main]
async fn main() -> io::Result<()> {
    tracing_subscriber::fmt::init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8080);

    let store = Arc::new(TaskStore::seeded().await);
    let filter = build_filter(store, &host, port).recover(handle_rejection);
    let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;

    tracing::info!("BYO Warp app listening on http://{host}:{port}");
    tracing::info!("  • Ordinary API: http://{host}:{port}/api/tasks");
    tracing::info!("  • MCP (POST):   http://{host}:{port}/mcp");
    tracing::info!("  • Health:       http://{host}:{port}/health");

    warp::serve(filter)
        .incoming(listener)
        .graceful(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .run()
        .await;
    Ok(())
}
