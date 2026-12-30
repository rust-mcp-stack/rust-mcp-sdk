use async_trait::async_trait;

#[cfg(any(feature = "server", feature = "server-stateless"))]
use rust_mcp_schema::schema_utils::{ClientJsonrpcNotification, ClientJsonrpcRequest};

#[cfg(feature = "client")]
use rust_mcp_schema::schema_utils::ServerJsonrpcRequest;

#[cfg(any(feature = "server", feature = "server-stateless"))]
use crate::schema::ServerResult;

#[cfg(feature = "client")]
use crate::schema::schema_utils::{NotificationFromServer, ResultFromClient};

use crate::error::SdkResult;
use crate::schema::RpcError;
#[cfg(any(feature = "server", feature = "server-stateless"))]
use std::sync::Arc;

#[cfg(feature = "client")]
use super::mcp_client::McpClient;
#[cfg(any(feature = "server", feature = "server-stateless"))]
use super::mcp_server::McpServer;
#[cfg(any(feature = "server", feature = "server-stateless"))]
use super::MaybeSendSync;

#[cfg(any(feature = "server", feature = "server-stateless"))]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
pub trait McpServerHandler: MaybeSendSync {
    async fn handle_request(
        &self,
        client_jsonrpc_request: ClientJsonrpcRequest,
        runtime: Arc<dyn McpServer>,
    ) -> std::result::Result<ServerResult, RpcError>;
    async fn handle_error(
        &self,
        jsonrpc_error: &RpcError,
        runtime: Arc<dyn McpServer>,
    ) -> SdkResult<()>;
    async fn handle_notification(
        &self,
        client_jsonrpc_notification: ClientJsonrpcNotification,
        runtime: Arc<dyn McpServer>,
    ) -> SdkResult<()>;

    /// SEP-2243 custom-header validation: returns the `x-mcp-header`
    /// annotations of the given tool known to this handler, so the HTTP
    /// layer can validate `Mcp-Param-*` headers against the request body.
    ///
    /// Defaults to empty (no annotated tools). Override this in the
    /// user-facing `ServerHandler` trait; the internal implementation
    /// delegates to it via `ServerRuntimeInternalHandler`.
    fn tool_header_annotations(
        &self,
        _tool_name: &str,
    ) -> Vec<crate::tool_param_headers::ToolParamHeader> {
        Vec::new()
    }
}

// Custom trait for converting ServerHandler
#[cfg(feature = "server")]
pub trait ToMcpServerHandler {
    fn to_mcp_server_handler(self) -> Arc<dyn McpServerHandler + 'static>;
}

// Custom trait for converting ServerHandlerCore
#[cfg(feature = "server")]
pub trait ToMcpServerHandlerCore {
    fn to_mcp_server_handler(self) -> Arc<dyn McpServerHandler + 'static>;
}

#[cfg(feature = "client")]
#[async_trait]
pub trait McpClientHandler: Send + Sync {
    async fn handle_request(
        &self,
        server_jsonrpc_request: ServerJsonrpcRequest,
        runtime: &dyn McpClient,
    ) -> std::result::Result<ResultFromClient, RpcError>;
    async fn handle_error(
        &self,
        jsonrpc_error: &RpcError,
        runtime: &dyn McpClient,
    ) -> SdkResult<()>;
    async fn handle_notification(
        &self,
        server_jsonrpc_notification: NotificationFromServer,
        runtime: &dyn McpClient,
    ) -> SdkResult<()>;

    async fn handle_process_error(
        &self,
        error_message: String,
        runtime: &dyn McpClient,
    ) -> SdkResult<()>;
}

// Custom trait for converting ClientHandler
#[cfg(feature = "client")]
pub trait ToMcpClientHandler {
    fn to_mcp_client_handler(self) -> Box<dyn McpClientHandler + 'static>;
}

// Custom trait for converting ClientHandlerCore
#[cfg(feature = "client")]
pub trait ToMcpClientHandlerCore {
    fn to_mcp_client_handler(self) -> Box<dyn McpClientHandler + 'static>;
}
