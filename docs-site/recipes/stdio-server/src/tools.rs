use rust_mcp_sdk::{
    macros::{mcp_tool, JsonSchema},
    tool_box,
    schema::{schema_utils::CallToolError, CallToolResult, TextContent},
};

#[mcp_tool(
    name = "say_hello",
    title = "Say Hello",
    description = "Returns a friendly greeting",
    read_only_hint = true,
    idempotent_hint = true,
    open_world_hint = false,
    destructive_hint = false
)]
#[derive(Debug, ::serde::Deserialize, ::serde::Serialize, JsonSchema)]
pub struct SayHelloTool {
    /// Optional name to greet.
    #[serde(default)]
    pub name: Option<String>,
}

impl SayHelloTool {
    pub fn call_tool(&self) -> Result<CallToolResult, CallToolError> {
        let who = self.name.as_deref().unwrap_or("world");
        Ok(CallToolResult::text_content(vec![TextContent::from(
            format!("Hello, {who}! (from rust-mcp-sdk)"),
        )]))
    }
}

tool_box!(AppTools, [SayHelloTool]);
