use async_trait::async_trait;
use rust_mcp_sdk::{
    error::SdkResult,
    mcp_client::{client_runtime, ClientHandler, McpClientOptions, ToMcpClientHandler},
    schema::*,
    *,
};

pub struct MyClientHandler;

#[async_trait]
impl ClientHandler for MyClientHandler {}

#[tokio::main]
async fn main() -> SdkResult<()> {
    let client_details = ClientDetails {
        client_info: Implementation {
            name: "{{project_name}}".into(),
            version: "0.1.0".into(),
            description: Some("{{description}}".into()),
            icons: vec![],
            title: Some("{{project_name}}".into()),
            website_url: None,
        },
        capabilities: ClientCapabilities::default(),
    };

    let transport = StdioTransport::create_with_server_launch(
        "npx",
        vec![
            "-y".to_string(),
            "@modelcontextprotocol/server-everything@latest".to_string(),
        ],
        None,
        TransportOptions::default(),
    )?;

    let client = client_runtime::create_client(McpClientOptions::new(
        client_details,
        transport,
        MyClientHandler {}.to_mcp_client_handler(),
    ));
    client.clone().start().await?;

    let _ = client.request_discover(Default::default()).await?;
    let tools = client.request_tool_list(None).await?.tools;
    println!("Discovered {} tools", tools.len());
    for (i, tool) in tools.iter().enumerate() {
        println!(
            "  {}. {} : {}",
            i + 1,
            tool.name,
            tool.description.clone().unwrap_or_default()
        );
    }

    let params = serde_json::json!({"a": 100, "b": 28})
        .as_object()
        .unwrap()
        .clone();
    let request = CallToolRequestParams {
        name: "add".to_string(),
        arguments: Some(params),
        meta: RequestMetaObject::default(),
        input_responses: None,
        request_state: None,
    };
    let result = client.request_tool_call(request).await?;
    println!(
        "{}",
        result.content.first().unwrap().as_text_content()?.text
    );

    client.shut_down().await?;
    Ok(())
}
