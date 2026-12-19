mod handler;
mod tools;

use handler::AppHandler;
use rust_mcp_sdk::{
    error::SdkResult,
    mcp_server::{server_runtime, McpServerOptions, ToMcpServerHandler},
    schema::{Implementation, ServerCapabilities, ServerCapabilitiesTools},
    McpServer, ServerDetails, StdioTransport, TransportOptions,
};

#[tokio::main]
async fn main() -> SdkResult<()> {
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
        instructions: Some("A small rust-mcp-sdk server over stdio.".into()),
        meta: None,
    };

    let transport = StdioTransport::new(TransportOptions::default())?;
    let server = server_runtime::create_server(McpServerOptions {
        server_details,
        transport,
        handler: AppHandler {}.to_mcp_server_handler(),
        message_observer: None,
    });

    server.start().await
}
