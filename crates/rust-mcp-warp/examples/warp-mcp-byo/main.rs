mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use std::{io, sync::Arc};

use bytes::Bytes;
use rust_mcp_sdk::mcp_http::{
    resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler,
};
use rust_mcp_sdk::ToMcpServerHandler;
use rust_mcp_warp::{mcp_filter_with_sse, McpMountOptions};
use serde_json::json;
use store::NoteStore;
use warp::{Filter, Rejection, Reply};

fn build_filter(
    store: Arc<NoteStore>,
    host: &str,
    port: u16,
) -> (
    impl Filter<Extract = (warp::reply::Response,), Error = Rejection> + Clone,
    Arc<McpAppState>,
) {
    let state = Arc::new(McpAppState::new(
        mcp::server_details(),
        mcp::NotesHandler::new(store.clone()).to_mcp_server_handler(),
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

    let filter = mcp_filter_with_sse(state.clone(), http_handler, &mount, false)
        .or(web::routes(store))
        .unify();
    (filter, state)
}

async fn handle_rejection(error: Rejection) -> Result<warp::reply::Response, Rejection> {
    if error.is_not_found() {
        let body = serde_json::to_vec(&json!({ "error": "not found" }))
            .expect("static 404 payload serializes");
        return Ok(http::Response::builder()
            .status(http::StatusCode::NOT_FOUND)
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(Bytes::from(body))
            .expect("static 404 response is valid")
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

    let store = Arc::new(NoteStore::seeded());
    let (filter, state) = build_filter(store, &host, port);
    let filter = filter.recover(handle_rejection);
    let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;

    tracing::info!("Notes app listening on http://{host}:{port}");
    tracing::info!("  API:    GET /api/notes, GET /api/notes/{{id}}");
    tracing::info!("  MCP:    POST /mcp");
    tracing::info!("  Health: GET /health");

    warp::serve(filter)
        .incoming(listener)
        .graceful(async move {
            let _ = tokio::signal::ctrl_c().await;
            state.shutdown_all_listen_streams().await;
        })
        .run()
        .await;
    Ok(())
}
