use super::ClientRuntime;
use super::McpClientOptions;
#[cfg(feature = "transport-streamable-http-client")]
use crate::mcp_traits::ClientDetails;
use crate::schema::{
    schema_utils::{
        ClientMessage, ClientMessages, MessageFromClient, NotificationFromServer, ResultFromClient,
        ServerMessage, ServerMessages,
    },
    RpcError,
};
#[cfg(feature = "transport-streamable-http-client")]
use crate::McpObserver;
use crate::{error::SdkResult, mcp_client::ClientHandler, mcp_traits::McpClientHandler, McpClient};
use async_trait::async_trait;
use rust_mcp_schema::schema_utils::ServerJsonrpcRequest;
use rust_mcp_transport::TransportDispatcher;
#[cfg(feature = "transport-streamable-http-client")]
use rust_mcp_transport::{HttpClient, StreamableTransportOptions};
use std::sync::Arc;

/// Creates a new MCP client runtime with the specified configuration.
///
/// This function initializes a client for (MCP) by accepting , client details, a transport ,
/// and a handler for client-side logic.
///
/// The resulting `ClientRuntime` is wrapped in an `Arc` for shared ownership across threads.
///
/// # Arguments
/// * `client_details` - Client name , version and capabilities.
/// * `transport` - An implementation of the `Transport` trait facilitating communication with the MCP server.
/// * `handler` - An implementation of the `ClientHandler` trait that defines the client's
///   core behavior and response logic.
///
/// # Returns
/// An `Arc<ClientRuntime>` representing the initialized client, enabling shared access and
/// asynchronous operation.
///
/// # Examples
/// You can find a detailed example of how to use this function in the repository:
///
/// [Repository Example](https://github.com/rust-mcp-stack/rust-mcp-sdk/tree/main/examples/simple-mcp-client-stdio)
pub fn create_client<T>(options: McpClientOptions<T>) -> Arc<ClientRuntime>
where
    T: TransportDispatcher<
        ServerMessages,
        MessageFromClient,
        ServerMessage,
        ClientMessages,
        ClientMessage,
    >,
{
    let runtime = Arc::new(ClientRuntime::new(
        options.client_details,
        Arc::new(options.transport),
        options.handler,
        options.message_observer,
    ));
    if let Some(cache_config) = options.response_cache_config {
        runtime.init_response_cache(cache_config);
    }
    runtime
}

#[cfg(feature = "transport-streamable-http-client-reqwest")]
pub fn with_transport_options(
    client_details: ClientDetails,
    transport_options: StreamableTransportOptions,
    handler: impl ClientHandler,
    message_observer: Option<Arc<dyn McpObserver<ServerMessage, ClientMessage>>>,
) -> Arc<ClientRuntime> {
    Arc::new(ClientRuntime::new_instance(
        client_details,
        transport_options,
        Box::new(ClientInternalHandler::new(Box::new(handler))),
        message_observer,
        None,
    ))
}

#[cfg(feature = "transport-streamable-http-client-reqwest")]
pub fn with_transport_options_and_cache(
    client_details: ClientDetails,
    transport_options: StreamableTransportOptions,
    handler: impl ClientHandler,
    message_observer: Option<Arc<dyn McpObserver<ServerMessage, ClientMessage>>>,
    cache_config: super::response_cache::ResponseCacheConfig,
) -> Arc<ClientRuntime> {
    let runtime = Arc::new(ClientRuntime::new_instance(
        client_details,
        transport_options,
        Box::new(ClientInternalHandler::new(Box::new(handler))),
        message_observer,
        None,
    ));
    runtime.init_response_cache(cache_config);
    runtime
}

/// Like [`with_transport_options`], but uses a custom [`HttpClient`] instead of the reqwest backend.
#[cfg(feature = "transport-streamable-http-client")]
pub fn with_transport_options_with_client(
    client_details: ClientDetails,
    transport_options: StreamableTransportOptions,
    handler: impl ClientHandler,
    message_observer: Option<Arc<dyn McpObserver<ServerMessage, ClientMessage>>>,
    http_client: Arc<dyn HttpClient>,
) -> Arc<ClientRuntime> {
    Arc::new(ClientRuntime::new_instance(
        client_details,
        transport_options,
        Box::new(ClientInternalHandler::new(Box::new(handler))),
        message_observer,
        Some(http_client),
    ))
}

#[cfg(feature = "transport-streamable-http-client")]
pub fn with_transport_options_and_cache_with_client(
    client_details: ClientDetails,
    transport_options: StreamableTransportOptions,
    handler: impl ClientHandler,
    message_observer: Option<Arc<dyn McpObserver<ServerMessage, ClientMessage>>>,
    cache_config: super::response_cache::ResponseCacheConfig,
    http_client: Arc<dyn HttpClient>,
) -> Arc<ClientRuntime> {
    let runtime = Arc::new(ClientRuntime::new_instance(
        client_details,
        transport_options,
        Box::new(ClientInternalHandler::new(Box::new(handler))),
        message_observer,
        Some(http_client),
    ));
    runtime.init_response_cache(cache_config);
    runtime
}

/// Internal handler that wraps a `ClientHandler` trait object.
/// This is used to handle incoming requests and notifications for the client.
pub(crate) struct ClientInternalHandler<H> {
    handler: H,
}
impl ClientInternalHandler<Box<dyn ClientHandler>> {
    pub fn new(handler: Box<dyn ClientHandler>) -> Self {
        Self { handler }
    }
}

/// Implementation of the `McpClientHandler` trait for `ClientInternalHandler`.
/// This handles requests, notifications, and errors from the server by calling proper function of self.handler
#[async_trait]
impl McpClientHandler for ClientInternalHandler<Box<dyn ClientHandler>> {
    /// Handles a request received from the server by passing the request to self.handler
    async fn handle_request(
        &self,
        server_jsonrpc_request: ServerJsonrpcRequest,
        runtime: &dyn McpClient,
    ) -> std::result::Result<ResultFromClient, RpcError> {
        match server_jsonrpc_request {
            ServerJsonrpcRequest::CreateMessageRequest { request, .. } => self
                .handler
                .handle_create_message_request(request.params, runtime)
                .await
                .map(|value| value.into()),
            ServerJsonrpcRequest::ListRootsRequest { request, .. } => self
                .handler
                .handle_list_roots_request(request.params, runtime)
                .await
                .map(|value| value.into()),
            ServerJsonrpcRequest::ElicitRequest { request, .. } => self
                .handler
                .handle_elicit_request(request.params, runtime)
                .await
                .map(|value| value.into()),
            ServerJsonrpcRequest::CustomRequest(custom_request) => self
                .handler
                .handle_custom_request(custom_request.into(), runtime)
                .await
                .map(|value| value.into()),
        }
    }

    /// Handles errors received from the server by passing the request to self.handler
    async fn handle_error(
        &self,
        jsonrpc_error: &RpcError,
        runtime: &dyn McpClient,
    ) -> SdkResult<()> {
        self.handler.handle_error(jsonrpc_error, runtime).await?;
        Ok(())
    }

    /// Handles notifications received from the server by passing the request to self.handler
    async fn handle_notification(
        &self,
        server_jsonrpc_notification: NotificationFromServer,
        runtime: &dyn McpClient,
    ) -> SdkResult<()> {
        match server_jsonrpc_notification {
            NotificationFromServer::CancelledNotification(cancelled_notification) => {
                self.handler
                    .handle_cancelled_notification(cancelled_notification, runtime)
                    .await?;
            }
            NotificationFromServer::ProgressNotification(progress_notification) => {
                self.handler
                    .handle_progress_notification(progress_notification, runtime)
                    .await?;
            }
            NotificationFromServer::ResourceListChangedNotification(
                resource_list_changed_notification,
            ) => {
                self.handler
                    .handle_resource_list_changed_notification(
                        resource_list_changed_notification,
                        runtime,
                    )
                    .await?;
            }
            NotificationFromServer::ResourceUpdatedNotification(resource_updated_notification) => {
                self.handler
                    .handle_resource_updated_notification(resource_updated_notification, runtime)
                    .await?;
            }
            NotificationFromServer::PromptListChangedNotification(
                prompt_list_changed_notification,
            ) => {
                self.handler
                    .handle_prompt_list_changed_notification(
                        prompt_list_changed_notification,
                        runtime,
                    )
                    .await?;
            }
            NotificationFromServer::ToolListChangedNotification(tool_list_changed_notification) => {
                self.handler
                    .handle_tool_list_changed_notification(tool_list_changed_notification, runtime)
                    .await?;
            }
            NotificationFromServer::LoggingMessageNotification(logging_message_notification) => {
                self.handler
                    .handle_logging_message_notification(logging_message_notification, runtime)
                    .await?;
            }
            NotificationFromServer::SubscriptionsAcknowledgedNotification(
                subscriptions_acknowledged_notification,
            ) => {
                self.handler
                    .handle_subscriptions_acknowledged_notification(
                        subscriptions_acknowledged_notification,
                        runtime,
                    )
                    .await?;
            }

            // Handles custom notifications received from the server by passing the request to self.handler
            NotificationFromServer::CustomNotification(custom_notification) => {
                self.handler
                    .handle_custom_notification(custom_notification, runtime)
                    .await?;
            }
        }
        Ok(())
    }

    /// Handles process errors received from the server over stderr
    async fn handle_process_error(
        &self,
        error_message: String,
        runtime: &dyn McpClient,
    ) -> SdkResult<()> {
        self.handler
            .handle_process_error(error_message, runtime)
            .await
            .map_err(|err| err.into())
    }
}
