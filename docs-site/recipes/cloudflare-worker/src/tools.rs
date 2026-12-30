use rust_mcp_sdk::{
    macros::{mcp_tool, JsonSchema},
    schema::{schema_utils::CallToolError, CallToolResult, TextContent},
};

#[mcp_tool(
    name = "say_hello",
    title = "Say Hello",
    description = "Say hello to a person",
    read_only_hint = true,
    destructive_hint = false,
    idempotent_hint = true,
    open_world_hint = false,
    meta = r#"{"starter": "cloudflare-worker"}"#,
    icons = [
        (
            src = "https://raw.githubusercontent.com/rust-mcp-stack/rust-mcp-sdk/main/assets/hello_icon.png",
            mime_type = "image/png",
            sizes = ["128x128"],
        ),
    ],
)]
#[derive(Debug, serde::Deserialize, serde::Serialize, JsonSchema)]
pub(crate) struct SayHelloTool {
    /// The name of the person to greet.
    pub(crate) name: String,
}

impl SayHelloTool {
    pub(crate) fn call_tool(&self) -> Result<CallToolResult, CallToolError> {
        Ok(CallToolResult::text_content(vec![TextContent::new(
            format!("Hello, {}!", self.name),
            None,
            None,
        )]))
    }
}
