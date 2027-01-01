use rust_mcp_cloudflare::{
    CorsConfig, CorsOrigins, DnsRebindingConfig, McpWorker, McpWorkerConfig,
    WorkerStreamingResponse,
};
use std::sync::{Arc, OnceLock};
use worker::{event, Context, Env, HttpRequest};

mod handler;
mod prompts;
mod resources;
mod tools;

use handler::{server_details, HelloHandler};

static WORKER: OnceLock<McpWorker> = OnceLock::new();

fn var_list(env: &Env, name: &str) -> Vec<String> {
    env.var(name)
        .map(|value| {
            value
                .to_string()
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn worker(env: &Env) -> &'static McpWorker {
    WORKER.get_or_init(|| {
        // Empty ALLOWED_HOSTS skips host validation; empty ALLOWED_ORIGINS
        // skips DNS origin validation while keeping CORS closed.
        let allowed_hosts = var_list(env, "ALLOWED_HOSTS");
        let allowed_origins = var_list(env, "ALLOWED_ORIGINS");
        McpWorker::with_config(
            Arc::new(server_details()),
            McpWorkerConfig {
                health_path: Some("/health".to_string()),
                // Tighten body limit for small starter payloads (crate default is 2 MiB).
                max_request_body_size: 32 * 1024,
                // Starter advertises no subscriptions or list_changed notifications.
                enable_subscriptions: false,
                cors: Some(CorsConfig {
                    allow_origins: CorsOrigins::List(allowed_origins.clone()),
                    ..CorsConfig::default()
                }),
                dns_rebinding: Some(DnsRebindingConfig {
                    allowed_hosts,
                    allowed_origins,
                }),
                ..McpWorkerConfig::default()
            },
        )
    })
}

#[event(fetch)]
pub async fn fetch(
    req: HttpRequest,
    env: Env,
    _ctx: Context,
) -> worker::Result<WorkerStreamingResponse> {
    Ok(worker(&env).handle_streaming(req, HelloHandler).await)
}
