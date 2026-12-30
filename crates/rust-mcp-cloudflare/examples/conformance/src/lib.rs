use conformance_server::{server_details, ConformanceHandler};
use rust_mcp_cloudflare::{
    DnsRebindingConfig, McpWorker, McpWorkerConfig, WorkerStreamingResponse,
};
use std::sync::{Arc, OnceLock};
use worker::{event, Context, Env, HttpRequest};

static WORKER: OnceLock<McpWorker> = OnceLock::new();

fn worker_config() -> McpWorkerConfig {
    McpWorkerConfig {
        health_path: Some("/health".to_string()),
        dns_rebinding: Some(DnsRebindingConfig {
            allowed_hosts: vec![
                "127.0.0.1".to_string(),
                "localhost".to_string(),
                "[::1]".to_string(),
            ],
            allowed_origins: vec![
                "http://127.0.0.1".to_string(),
                "http://localhost".to_string(),
                "http://[::1]".to_string(),
            ],
        }),
        enable_subscriptions: true,
        ..McpWorkerConfig::default()
    }
}

fn worker() -> &'static McpWorker {
    WORKER.get_or_init(|| McpWorker::with_config(Arc::new(server_details()), worker_config()))
}

#[event(fetch)]
pub async fn fetch(
    req: HttpRequest,
    _env: Env,
    _ctx: Context,
) -> worker::Result<WorkerStreamingResponse> {
    Ok(worker().handle_streaming(req, ConformanceHandler).await)
}
