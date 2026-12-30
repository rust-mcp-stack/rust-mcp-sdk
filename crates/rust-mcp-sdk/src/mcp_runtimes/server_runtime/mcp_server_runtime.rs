use super::ServerRuntime;
#[cfg(feature = "server-http")]
use crate::auth::AuthInfo;
#[cfg(feature = "server-http")]
use crate::mcp_traits::ServerDetails;
#[cfg(feature = "server-http")]
use crate::McpObserver;
use crate::{
    error::SdkResult,
    mcp_handlers::mcp_server_handler::ServerHandler,
    mcp_traits::{McpServer, McpServerHandler},
};
use crate::{
    mcp_runtimes::server_runtime::McpServerOptions,
    schema::{
        schema_utils::{
            ClientMessage, ClientMessages, MessageFromServer, ServerMessage, ServerMessages,
        },
        RpcError, ServerResult,
    },
};
use async_trait::async_trait;
use rust_mcp_schema::schema_utils::{ClientJsonrpcNotification, ClientJsonrpcRequest};
#[cfg(feature = "server-http")]
use rust_mcp_transport::SessionId;
use rust_mcp_transport::TransportDispatcher;
use std::sync::Arc;

///
/// This function initializes a server for (MCP) by accepting server details, transport ,
/// and a handler for server-side logic.
/// The resulting `ServerRuntime` manages the server's operation and communication with MCP clients.
///
/// # Arguments
/// * `server_details` - Server name , version and capabilities.
/// * `transport` - An implementation of the `Transport` trait facilitating communication with the MCP clients.
/// * `handler` - An implementation of the `ServerHandler` trait that defines the server's core behavior and response logic.
///
/// # Returns
/// A `ServerRuntime` instance representing the initialized server, ready for asynchronous operation.
///
/// # Examples
/// You can find a detailed example of how to use this function in the repository:
///
/// [Repository Example](https://github.com/rust-mcp-stack/rust-mcp-sdk/tree/main/examples/hello-world-mcp-server-stdio)
pub fn create_server<T>(options: McpServerOptions<T>) -> Arc<ServerRuntime>
where
    T: TransportDispatcher<
        ClientMessages,
        MessageFromServer,
        ClientMessage,
        ServerMessages,
        ServerMessage,
    >,
{
    ServerRuntime::new(options)
}

#[cfg(feature = "server-http")]
pub(crate) fn create_server_instance(
    server_details: Arc<ServerDetails>,
    handler: Arc<dyn McpServerHandler>,
    session_id: SessionId,
    auth_info: Option<AuthInfo>,
    message_observer: Option<Arc<dyn McpObserver<ClientMessage, ServerMessage>>>,
    subscription_hub: Option<Arc<crate::mcp_http::ListenHub>>,
) -> Arc<ServerRuntime> {
    ServerRuntime::new_instance(
        server_details,
        handler,
        session_id,
        auth_info,
        message_observer,
        subscription_hub,
    )
}

pub(crate) struct ServerRuntimeInternalHandler<H> {
    handler: H,
}
impl ServerRuntimeInternalHandler<Box<dyn ServerHandler>> {
    pub fn new(handler: Box<dyn ServerHandler>) -> Self {
        Self { handler }
    }
}

#[async_trait]
impl McpServerHandler for ServerRuntimeInternalHandler<Box<dyn ServerHandler>> {
    async fn handle_request(
        &self,
        client_jsonrpc_request: ClientJsonrpcRequest,
        runtime: Arc<dyn McpServer>,
    ) -> std::result::Result<ServerResult, RpcError> {
        crate::stateless::dispatch_request(
            self.handler.as_ref(),
            client_jsonrpc_request,
            runtime,
            true,
        )
        .await
    }

    async fn handle_error(
        &self,
        jsonrpc_error: &RpcError,
        runtime: Arc<dyn McpServer>,
    ) -> SdkResult<()> {
        crate::stateless::dispatch_error(self.handler.as_ref(), jsonrpc_error, runtime).await
    }

    async fn handle_notification(
        &self,
        client_jsonrpc_notification: ClientJsonrpcNotification,
        runtime: Arc<dyn McpServer>,
    ) -> SdkResult<()> {
        crate::stateless::dispatch_notification(
            self.handler.as_ref(),
            client_jsonrpc_notification,
            runtime,
        )
        .await
    }

    fn tool_header_annotations(
        &self,
        tool_name: &str,
    ) -> Vec<crate::tool_param_headers::ToolParamHeader> {
        self.handler.tool_header_annotations(tool_name)
    }
}
