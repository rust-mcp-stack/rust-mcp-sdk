use std::sync::Arc;

use async_trait::async_trait;
use rust_mcp_sdk::{
    mcp_server::ServerHandler,
    schema::{
        schema_utils::CallToolError, CallToolRequestParams, CompleteRequestParams, CompleteRequestRef,
        CompleteResult, GetPromptRequestParams, Implementation, JsonObject, ListPromptsResult,
        ListPromptsResultCacheScope, ListResourceTemplatesResult,
        ListResourceTemplatesResultCacheScope, ListResourcesResult, ListResourcesResultCacheScope,
        ListToolsResult, ListToolsResultCacheScope, PaginatedRequestParams,
        ReadResourceRequestParams, RpcError, ServerCapabilities, ServerCapabilitiesPrompts,
        ServerCapabilitiesResources, ServerCapabilitiesTools, ServerResult,
    },
    McpServer, RequestContext, ServerDetails,
};

use crate::{
    prompts::FriendlyGreeting,
    resources::{GreetingResource, LocalizedGreetingResource},
    tools::SayHelloTool,
};

pub(crate) struct HelloHandler;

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

    async fn handle_list_resources_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListResourcesResult, RpcError> {
        Ok(ListResourcesResult {
            resources: vec![GreetingResource::resource()],
            cache_scope: ListResourcesResultCacheScope::Private,
            result_type: "complete".to_string(),
            ttl_ms: 0,
            meta: None,
            next_cursor: None,
        })
    }

    async fn handle_list_resource_templates_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListResourceTemplatesResult, RpcError> {
        Ok(ListResourceTemplatesResult {
            resource_templates: vec![LocalizedGreetingResource::resource_template()],
            cache_scope: ListResourceTemplatesResultCacheScope::Private,
            result_type: "complete".to_string(),
            ttl_ms: 0,
            meta: None,
            next_cursor: None,
        })
    }

    async fn handle_read_resource_request(
        &self,
        params: ReadResourceRequestParams,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ServerResult, RpcError> {
        if params.uri == GreetingResource::resource_uri() {
            return GreetingResource::get_resource().await.map(Into::into);
        }
        if LocalizedGreetingResource::matches_url(&params.uri) {
            return LocalizedGreetingResource::get_resource(&params.uri)
                .await
                .map(Into::into);
        }
        Err(RpcError::invalid_request()
            .with_message(format!("No resource was found for '{}'.", params.uri)))
    }

    async fn handle_list_prompts_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListPromptsResult, RpcError> {
        Ok(ListPromptsResult {
            prompts: vec![FriendlyGreeting::prompt()],
            cache_scope: ListPromptsResultCacheScope::Private,
            result_type: "complete".to_string(),
            ttl_ms: 0,
            meta: None,
            next_cursor: None,
        })
    }

    async fn handle_get_prompt_request(
        &self,
        params: GetPromptRequestParams,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ServerResult, RpcError> {
        match params.name.as_str() {
            "friendly-greeting" => FriendlyGreeting::from_arguments(params.arguments.as_ref())
                .map(|prompt| prompt.render())
                .map(Into::into),
            _ => Err(RpcError::invalid_params()
                .with_message(format!("Unknown prompt: '{}'", params.name))),
        }
    }

    async fn handle_complete_request(
        &self,
        params: CompleteRequestParams,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<CompleteResult, RpcError> {
        let is_greeting_template = matches!(
            &params.ref_,
            CompleteRequestRef::ResourceTemplateReference(reference)
                if reference.uri.starts_with("hello://greeting")
        );
        if is_greeting_template && params.argument.name == "language" {
            return Ok(CompleteResult {
                completion: LocalizedGreetingResource::completion(&params.argument.value),
                result_type: "complete".to_string(),
                meta: None,
            });
        }
        Err(RpcError::method_not_found().with_message(format!(
            "No completion handler for '{}'",
            params.argument.name
        )))
    }
}

pub(crate) fn server_details() -> ServerDetails {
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
            resources: Some(ServerCapabilitiesResources {
                list_changed: Some(false),
                subscribe: None,
            }),
            prompts: Some(ServerCapabilitiesPrompts {
                list_changed: Some(false),
            }),
            completions: Some(JsonObject(std::collections::BTreeMap::new())),
            ..ServerCapabilities::default()
        },
        instructions: Some("Minimal MCP server running on Cloudflare Workers.".to_string()),
        meta: None,
    }
}
