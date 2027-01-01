//! Minimal hello-world MCP server using rust-mcp-sdk and Rocket.

use async_trait::async_trait;
use rust_mcp_rocket::{create_rocket_server, McpMountOptions, RocketServerOptions};
use rust_mcp_sdk::{
    macros, mcp_icon,
    mcp_server::{ServerHandler, ToMcpServerHandler},
    schema::*,
    McpServer, RequestContext, ServerDetails,
};

#[macros::mcp_tool(
    name = "say_hello",
    description = "Returns a \"Hello from Rust MCP SDK!\" message"
)]
#[derive(Debug, serde::Deserialize, serde::Serialize, macros::JsonSchema)]
pub struct SayHelloTool {}

#[derive(Default)]
struct HelloHandler;

#[async_trait]
impl ServerHandler for HelloHandler {
    async fn handle_list_tools_request(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: std::sync::Arc<dyn McpServer>,
    ) -> std::result::Result<ListToolsResult, RpcError> {
        Ok(ListToolsResult::new(vec![SayHelloTool::tool()]))
    }

    async fn handle_call_tool_request(
        &self,
        params: CallToolRequestParams,
        _context: &RequestContext,
        _runtime: std::sync::Arc<dyn McpServer>,
    ) -> std::result::Result<ServerResult, CallToolError> {
        if params.name == "say_hello" {
            Ok(ServerResult::from(CallToolResult::text_content(vec![
                "Hello from Rust MCP SDK (Rocket)!".into(),
            ])))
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
            name: "Hello World MCP Server (Rocket)".into(),
            version: "0.1.0".into(),
            title: Some("Hello World MCP (Rocket)".into()),
            description: Some("Minimal Rocket MCP server by rust-mcp-sdk".into()),
            icons: vec![mcp_icon!(
                src = "https://raw.githubusercontent.com/rust-mcp-stack/rust-mcp-sdk/main/assets/rust-mcp-icon.png",
                mime_type = "image/png",
                sizes = ["128x128"],
                theme = "dark"
            )],
            website_url: Some("https://github.com/rust-mcp-stack/rust-mcp-sdk".into()),
        },
        capabilities: ServerCapabilities {
            tools: Some(ServerCapabilitiesTools { list_changed: None }),
            ..Default::default()
        },
        meta: None,
        instructions: Some(
            "Minimal hello-world MCP server built with rust-mcp-sdk and Rocket.".into(),
        ),
    };

    let server = create_rocket_server(
        server_details,
        HelloHandler.to_mcp_server_handler(),
        RocketServerOptions {
            host: "127.0.0.1".into(),
            mount_options: McpMountOptions {
                health_endpoint: Some("/health".into()),
                ..Default::default()
            },
            sse_support: false,
            ..Default::default()
        },
    );

    server.run().await?;
    Ok(())
}
