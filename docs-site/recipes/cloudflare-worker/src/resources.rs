use rust_mcp_sdk::{
    macros::mcp_resource,
    schema::{ReadResourceResult, ReadResourceResultCacheScope, RpcError, TextResourceContents},
};

#[mcp_resource(
    name = "greeting",
    title = "Server Greeting",
    description = "The canonical greeting text served by the starter",
    mime_type = "text/plain",
    uri = "hello://greeting"
)]
pub(crate) struct GreetingResource {}

impl GreetingResource {
    pub(crate) async fn get_resource() -> Result<ReadResourceResult, RpcError> {
        let uri = Self::resource_uri().to_string();
        Ok(ReadResourceResult {
            contents: vec![TextResourceContents {
                text: "Hello from Rust MCP SDK!".to_string(),
                uri,
                mime_type: Some("text/plain".to_string()),
                meta: None,
            }
            .into()],
            cache_scope: ReadResourceResultCacheScope::Public,
            result_type: "complete".to_string(),
            ttl_ms: 3_600_000,
            meta: None,
        })
    }
}
