mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use std::{net::SocketAddr, sync::Arc};

use rocket::Rocket;
use rust_mcp_rocket::{mcp_routes_with_sse, McpMountOptions};
use rust_mcp_sdk::mcp_http::{
    resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler,
};
use rust_mcp_sdk::ToMcpServerHandler;
use store::NoteStore;

pub fn build_rocket(
    store: Arc<NoteStore>,
    addr: SocketAddr,
) -> (Rocket<rocket::Build>, Arc<McpAppState>) {
    let state = Arc::new(McpAppState::new(
        mcp::server_details(),
        mcp::NotesHandler::new(store.clone()).to_mcp_server_handler(),
    ));

    let mut dns_opts = DnsRebindingOptions::default();
    let mut middlewares = Vec::new();
    if let Some(dns) = resolve_dns_middleware(&mut dns_opts, &addr.ip().to_string(), addr.port()) {
        middlewares.push(Arc::new(dns) as _);
    }
    let http_handler = Arc::new(McpHttpHandler::without_auth(middlewares, None));
    let mount = McpMountOptions {
        health_endpoint: Some("/health".into()),
        ..Default::default()
    };

    let mut routes = mcp_routes_with_sse(state.clone(), http_handler, &mount, false);
    routes.extend(web::routes());

    let rocket = rocket::build()
        .configure(
            rocket::Config::figment()
                .merge(("address", addr.ip()))
                .merge(("port", addr.port())),
        )
        .manage(store)
        .mount("/", routes)
        .register("/", web::catchers());

    (rocket, state)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8080);

    let addr = tokio::net::lookup_host((host.as_str(), port))
        .await?
        .next()
        .ok_or("host did not resolve")?;
    let store = Arc::new(NoteStore::seeded());
    let (rocket, state) = build_rocket(store, addr);
    let rocket = rocket.ignite().await?;
    let shutdown = rocket.shutdown();

    tracing::info!("Notes app listening on http://{host}:{port}");
    tracing::info!("  API:    GET /api/notes, GET /api/notes/{{id}}");
    tracing::info!("  MCP:    POST /mcp");
    tracing::info!("  Health: GET /health");

    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        state.shutdown_all_listen_streams().await;
        shutdown.notify();
    });

    rocket.launch().await?;
    Ok(())
}
