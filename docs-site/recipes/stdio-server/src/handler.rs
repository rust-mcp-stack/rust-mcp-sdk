use crate::tools::AppTools;
use async_trait::async_trait;
use rust_mcp_sdk::{
    mcp_server::ServerHandler,
    schema::{
        schema_utils::CallToolError, CallToolRequestParams, ListToolsResult,
        PaginatedRequestParams, RpcError, ServerResult,
    },
    McpServer, RequestContext,
};
use std::sync::Arc;

pub struct AppHandler;

#[async_trait]
impl ServerHandler for AppHandler {
    async fn handle_list_tools_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListToolsResult, RpcError> {
        Ok(ListToolsResult::new(AppTools::tools()))
    }

    async fn handle_call_tool_request(
        &self,
        params: CallToolRequestParams,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ServerResult, CallToolError> {
        let tool = AppTools::try_from(params).map_err(CallToolError::new)?;
        match tool {
            AppTools::SayHelloTool(t) => t.call_tool().map(|r| r.into()),
        }
    }
}
