mod mcp;
#[cfg(test)]
mod smoke;
mod store;
mod web;

use rocket::Rocket;
use rust_mcp_rocket::{mcp_routes_with_sse, McpMountOptions};
use rust_mcp_sdk::mcp_http::{
    resolve_dns_middleware, DnsRebindingOptions, McpAppState, McpHttpHandler,
};
use rust_mcp_sdk::ToMcpServerHandler;
use std::net::SocketAddr;
use std::sync::Arc;
use store::TaskStore;

fn build_rocket(store: Arc<TaskStore>, addr: SocketAddr) -> Rocket<rocket::Build> {
    let state = Arc::new(McpAppState::new(
        mcp::server_details(),
        mcp::TaskBoardHandler::new(store.clone()).to_mcp_server_handler(),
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

    let mut routes = mcp_routes_with_sse(state, http_handler, &mount, false);
    routes.extend(web::routes());

    rocket::build()
        .configure(
            rocket::Config::figment()
                .merge(("address", addr.ip()))
                .merge(("port", addr.port())),
        )
        .manage(store)
        .mount("/", routes)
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
    let store = Arc::new(TaskStore::seeded().await);
    let rocket = build_rocket(store, addr).ignite().await?;
    let shutdown = rocket.shutdown();

    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        shutdown.notify();
    });

    rocket.launch().await?;
    Ok(())
}
