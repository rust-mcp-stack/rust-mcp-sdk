use axum::{routing::get, Router};
use rust_mcp_axum::{McpMountOptions, mcp_routes_without_fallback};
use rust_mcp_sdk::{
    id_generator::{FastIdGenerator, UuidGenerator},
    mcp_http::{McpAppState, McpHttpHandler},
    mcp_server::ServerHandler,
    schema::{Implementation, ServerCapabilities, ServerCapabilitiesTools},
    ServerDetails, ToMcpServerHandler,
};
use std::sync::Arc;

struct AppHandler;

#[async_trait::async_trait]
impl ServerHandler for AppHandler {}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt::init();

    let state = Arc::new(McpAppState {
        id_generator: Arc::new(UuidGenerator {}),
        stream_id_gen: Arc::new(FastIdGenerator::new(Some("s_"))),
        server_details: Arc::new(ServerDetails {
            server_info: Implementation {
                name: "{{project_name}}".into(),
                version: "0.1.0".into(),
                title: Some("{{project_name}}".into()),
                description: Some("{{description}}".into()),
                icons: vec![],
                website_url: None,
            },
            capabilities: ServerCapabilities {
                tools: Some(ServerCapabilitiesTools { list_changed: None }),
                ..Default::default()
            },
            meta: None,
            instructions: None,
        }),
        handler: AppHandler.to_mcp_server_handler(),
        ping_interval: std::time::Duration::from_secs(12),
        transport_options: Default::default(),
        enable_json_response: false,
        message_observer: None,
        extensions: Arc::new(tokio::sync::RwLock::new(None)),
        active_listen_streams: Arc::new(tokio::sync::Mutex::new(Vec::new())),
        max_listen_streams: rust_mcp_sdk::mcp_http::DEFAULT_MAX_LISTEN_STREAMS,
        listen_hub: Default::default(),
    });

    let http_handler = McpHttpHandler::new(None, vec![], None);
    let mount_opts = McpMountOptions {
        streamable_http_endpoint: "/mcp".into(),
        sse_endpoint: "/sse".into(),
        sse_messages_endpoint: "/messages".into(),
        health_endpoint: Some("/health".into()),
        ..Default::default()
    };

    let app = Router::new()
        .route("/api/hello", get(|| async { "Hello from my custom API!" }))
        .fallback(|| async { (axum::http::StatusCode::NOT_FOUND, "not found") })
        .merge(mcp_routes_without_fallback(state, &mount_opts, http_handler));

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8080);
    let addr = format!("{host}:{port}");
    println!("Starting {{project_name}} at http://{addr}");
    axum_server::bind(addr.parse::<std::net::SocketAddr>().unwrap())
        .serve(app.into_make_service())
        .await
}
