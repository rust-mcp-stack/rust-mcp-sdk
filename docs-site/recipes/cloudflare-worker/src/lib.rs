use async_trait::async_trait;
use rust_mcp_cloudflare::{
    CorsConfig, CorsOrigins, DnsRebindingConfig, McpWorker, McpWorkerConfig,
    WorkerStreamingResponse,
};
use rust_mcp_sdk::{
    macros::{mcp_tool, JsonSchema},
    mcp_server::ServerHandler,
    schema::{
        schema_utils::CallToolError, CallToolRequestParams, CallToolResult, Implementation,
        ListToolsResult, ListToolsResultCacheScope, PaginatedRequestParams, RpcError,
        ServerCapabilities, ServerCapabilitiesTools, ServerResult, TextContent,
    },
    McpServer, RequestContext, ServerDetails,
};
use std::sync::{Arc, OnceLock};
use worker::{event, Context, Env, HttpRequest};

#[mcp_tool(name = "say_hello", description = "Say hello to a person")]
#[derive(Debug, serde::Deserialize, serde::Serialize, JsonSchema)]
struct SayHelloTool {
    name: String,
}

impl SayHelloTool {
    fn call_tool(&self) -> Result<CallToolResult, CallToolError> {
        Ok(CallToolResult::text_content(vec![TextContent::new(
            format!("Hello, {}!", self.name),
            None,
            None,
        )]))
    }
}

struct HelloHandler;

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl ServerHandler for HelloHandler {
    async fn handle_list_tools_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListToolsResult, RpcError> {
        Ok(ListToolsResult {
            cache_scope: ListToolsResultCacheScope::Private,
            meta: None,
            next_cursor: None,
            result_type: "complete".to_string(),
            ttl_ms: 0,
            tools: vec![SayHelloTool::tool()],
        })
    }

    async fn handle_call_tool_request(
        &self,
        params: CallToolRequestParams,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ServerResult, CallToolError> {
        if params.name != "say_hello" {
            return Err(CallToolError::unknown_tool(params.name));
        }
        let args = serde_json::Value::Object(params.arguments.unwrap_or_default());
        let tool: SayHelloTool = serde_json::from_value(args)
            .map_err(|error| CallToolError::from_message(format!("Invalid arguments: {error}")))?;
        Ok(tool.call_tool()?.into())
    }
}

fn server_details() -> ServerDetails {
    ServerDetails {
        server_info: Implementation {
            name: "{{project_name}}".to_string(),
            version: "0.1.0".to_string(),
            ..Implementation::default()
        },
        capabilities: ServerCapabilities {
            tools: Some(ServerCapabilitiesTools {
                list_changed: Some(false),
            }),
            ..ServerCapabilities::default()
        },
        instructions: Some("Minimal MCP server running on Cloudflare Workers.".to_string()),
        meta: None,
    }
}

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
