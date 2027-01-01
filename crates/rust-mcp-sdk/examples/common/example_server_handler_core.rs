use crate::common::resources::{BlobResource, PlainTextResource, PokemonImageResource};

use super::tools::GreetingTools;
use async_trait::async_trait;
use rust_mcp_sdk::{
    mcp_server::ServerHandlerCore,
    schema::{
        schema_utils::CallToolError, CompleteResult, DiscoverResult, ListResourceTemplatesResult,
        ListResourcesResult, ListToolsResult, NotificationFromClient, RequestFromClient, RpcError,
        ServerResult,
    },
    McpServer, RequestContext,
};
use std::sync::Arc;

pub struct ExampleServerHandlerCore;

#[async_trait]
#[allow(unused)]
impl ServerHandlerCore for ExampleServerHandlerCore {
    async fn handle_request(
        &self,
        request: RequestFromClient,
        _context: &RequestContext,
        runtime: Arc<dyn McpServer>,
    ) -> std::result::Result<ServerResult, RpcError> {
        let method_name = request.method().to_owned();
        match request {
            RequestFromClient::DiscoverRequest(_params) => {
                let details = runtime.server_details();
                let mut result = DiscoverResult::new(
                    details.capabilities.clone(),
                    vec![rust_mcp_sdk::schema::ProtocolVersion::V2026_07_28.to_string()],
                )
                .with_meta(details.meta.clone());
                if let Some(instructions) = details.instructions.clone() {
                    result = result.with_instructions(instructions);
                }
                Ok(ServerResult::DiscoverResult(result))
            }

            RequestFromClient::ListToolsRequest(_params) => {
                Ok(ListToolsResult::new(GreetingTools::tools()).into())
            }

            RequestFromClient::CallToolRequest(params) => {
                let tool_name = params.name.to_string();
                let tool_params = GreetingTools::try_from(params)
                    .map_err(|_| CallToolError::unknown_tool(tool_name.clone()))?;
                let result = match tool_params {
                    GreetingTools::SayHelloTool(say_hello_tool) => say_hello_tool
                        .call_tool()
                        .map_err(|err| RpcError::internal_error().with_message(err.to_string()))?,
                    GreetingTools::SayGoodbyeTool(say_goodbye_tool) => say_goodbye_tool
                        .call_tool()
                        .map_err(|err| RpcError::internal_error().with_message(err.to_string()))?,
                };
                Ok(result.into())
            }

            RequestFromClient::ListResourcesRequest(_params) => Ok(ListResourcesResult::new(vec![
                PlainTextResource::resource(),
                BlobResource::resource(),
            ])
            .into()),

            RequestFromClient::ListResourceTemplatesRequest(_params) => Ok(
                ListResourceTemplatesResult::new(vec![PokemonImageResource::resource_template()])
                    .into(),
            ),

            RequestFromClient::ReadResourceRequest(params) => {
                if PlainTextResource::resource_uri().starts_with(&params.uri) {
                    return PlainTextResource::get_resource().await.map(|r| r.into());
                }
                if BlobResource::resource_uri().starts_with(&params.uri) {
                    return BlobResource::get_resource().await.map(|r| r.into());
                }
                if PokemonImageResource::matches_url(&params.uri) {
                    return PokemonImageResource::get_resource(&params.uri)
                        .await
                        .map(|r| r.into());
                }
                Err(RpcError::invalid_request()
                    .with_message(format!("No resource was found for '{}'.", params.uri)))
            }

            RequestFromClient::CompleteRequest(params) => {
                if params.argument.name.eq("pokemon-id") {
                    Ok(CompleteResult::new(PokemonImageResource::completion(
                        &params.argument.value,
                    ))
                    .into())
                } else {
                    Err(RpcError::method_not_found().with_message(format!(
                        "No handler is implemented for '{}'.",
                        params.argument.name,
                    )))
                }
            }

            _ => Err(RpcError::method_not_found()
                .with_message(format!("No handler is implemented for '{method_name}'.",))),
        }
    }

    async fn handle_notification(
        &self,
        _notification: NotificationFromClient,
        _: Arc<dyn McpServer>,
    ) -> std::result::Result<(), RpcError> {
        Ok(())
    }

    async fn handle_error(
        &self,
        _error: &RpcError,
        _: Arc<dyn McpServer>,
    ) -> std::result::Result<(), RpcError> {
        Ok(())
    }
}
