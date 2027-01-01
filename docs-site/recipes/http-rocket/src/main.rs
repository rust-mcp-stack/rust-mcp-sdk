use async_trait::async_trait;
use rust_mcp_rocket::{create_rocket_server, RocketServerOptions};
use rust_mcp_sdk::{
    macros,
    mcp_server::{ServerHandler, ToMcpServerHandler},
    schema::*,
    McpServer, RequestContext, ServerDetails,
};

#[macros::mcp_tool(
    name = "say_hello",
    description = "Returns a \"Hello from Rust MCP SDK!\" message",
    read_only_hint = true,
    idempotent_hint = true,
    open_world_hint = false,
    destructive_hint = false
)]
#[derive(Debug, ::serde::Deserialize, ::serde::Serialize, macros::JsonSchema)]
pub struct SayHelloTool {}

#[derive(Default)]
struct HelloHandler;

#[async_trait]
impl ServerHandler for HelloHandler {
    async fn handle_list_tools_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: std::sync::Arc<dyn McpServer>,
    ) -> std::result::Result<ListToolsResult, RpcError> {
        Ok(ListToolsResult {
            tools: vec![SayHelloTool::tool()],
            meta: None,
            next_cursor: None,
            cache_scope: ListToolsResultCacheScope::Private,
            result_type: ResultType::COMPLETE.to_string(),
            ttl_ms: 0,
        })
    }

    async fn handle_call_tool_request(
        &self,
        params: CallToolRequestParams,
        _context: &RequestContext,
        _runtime: std::sync::Arc<dyn McpServer>,
    ) -> std::result::Result<ServerResult, CallToolError> {
        if params.name == "say_hello" {
            let text_content: ContentBlock =
                TextContent::new("Hello from Rust MCP SDK (Rocket)!".to_string(), None, None).into();
            Ok(ServerResult::CallToolResult(CallToolResult {
                content: vec![text_content],
                is_error: None,
                meta: None,
                result_type: ResultType::COMPLETE.to_string(),
                structured_content: None,
            }))
        } else {
            Err(CallToolError::unknown_tool(params.name))
        }
    }
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();

    let server_details = ServerDetails {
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
        instructions: Some("A stateless Streamable HTTP MCP server on Rocket.".into()),
    };

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(8080);

    let server = create_rocket_server(
        server_details,
        HelloHandler.to_mcp_server_handler(),
        RocketServerOptions {
            host,
            port,
            mount_options: rust_mcp_rocket::McpMountOptions {
                health_endpoint: Some("/health".into()),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    server.run().await?;
    Ok(())
}
