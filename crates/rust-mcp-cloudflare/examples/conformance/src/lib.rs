use conformance_server::{server_details, ConformanceHandler};
use rust_mcp_cloudflare::{
    DnsRebindingConfig, McpWorker, McpWorkerConfig, WorkerResponse,
};
use std::sync::Arc;
use worker::{event, Context, Env, HttpRequest};

fn worker_server_details() -> rust_mcp_sdk::ServerDetails {
    let mut details = server_details();
    if let Some(tools) = details.capabilities.tools.as_mut() {
        tools.list_changed = Some(false);
    }
    if let Some(prompts) = details.capabilities.prompts.as_mut() {
        prompts.list_changed = Some(false);
    }
    if let Some(resources) = details.capabilities.resources.as_mut() {
        resources.list_changed = Some(false);
        resources.subscribe = Some(false);
    }
    details
}

fn worker_config() -> McpWorkerConfig {
    McpWorkerConfig {
        health_path: Some("/health".to_string()),
        dns_rebinding: Some(DnsRebindingConfig {
            allowed_hosts: vec![
                "127.0.0.1:8787".to_string(),
                "localhost:8787".to_string(),
                "[::1]:8787".to_string(),
            ],
            allowed_origins: vec![
                "http://127.0.0.1:8787".to_string(),
                "http://localhost:8787".to_string(),
                "http://[::1]:8787".to_string(),
            ],
        }),
        ..McpWorkerConfig::default()
    }
}

#[event(fetch)]
pub async fn fetch(req: HttpRequest, _env: Env, _ctx: Context) -> worker::Result<WorkerResponse> {
    let worker = McpWorker::with_config(Arc::new(worker_server_details()), worker_config());
    Ok(worker.handle(req, &ConformanceHandler).await)
}
