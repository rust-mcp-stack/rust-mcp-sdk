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
use crate::{
    error::SdkResult,
    mcp_handlers::mcp_client_handler_core::ClientHandlerCore,
    mcp_traits::{McpClient, McpClientHandler},
};
use async_trait::async_trait;
use rust_mcp_schema::schema_utils::ServerJsonrpcRequest;
use rust_mcp_transport::TransportDispatcher;
#[cfg(feature = "transport-streamable-http-client")]
use rust_mcp_transport::{HttpClient, StreamableTransportOptions};
use std::sync::Arc;

/// Creates a new MCP client runtime with the specified options.
///
/// This function initializes an MCP client runtime by taking a bundled `McpClientOptions<T>` struct
/// that contains all necessary configuration components.
///
/// The resulting `ClientRuntime` is wrapped in an `Arc` to enable safe sharing and concurrent use
/// across asynchronous tasks.
///
/// # Arguments
///
/// * `options` - A `McpClientOptions<T>` struct containing:
///   - `client_details`: Details about the client, including name, version, and capabilities.
///   - `transport`: An implementation of the `TransportDispatcher` trait for communication with the MCP server.
///   - `handler`: The client's core handler (typically a boxed `dyn ClientHandlerCore` or similar)
///     that defines the client's behavior and response logic.
///
/// # Returns
///
/// An `Arc<ClientRuntime>` representing the initialized client runtime, ready for shared ownership
/// and asynchronous operation.
///
/// # Examples
///
/// You can find a detailed example of how to use this function in the repository:
///
/// [Repository Example](https://github.com/rust-mcp-stack/rust-mcp-sdk/tree/main/examples/simple-mcp-client-stdio-core)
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
    Arc::new(ClientRuntime::new(
        options.client_details,
        Arc::new(options.transport),
        options.handler,
        options.message_observer,
    ))
}

/// Builder for a streamable HTTP [`ClientRuntime`] using a [`ClientHandlerCore`].
///
/// Required inputs (`client_details`, `transport_options`, and `handler`) are passed to [`new`](Self::new);
/// optional dependencies (custom [`HttpClient`] and message observer) are set with chainable
/// `with_*` methods. When no custom client is supplied, a reqwest transport feature must be
/// enabled or starting the runtime returns an error.
#[cfg(feature = "transport-streamable-http-client")]
#[must_use = "build the client runtime with .build()"]
pub struct StreamableHttpClientBuilder {
    inner: super::StreamableHttpClientBuilderBase,
}

#[cfg(feature = "transport-streamable-http-client")]
impl StreamableHttpClientBuilder {
    /// Starts building a streamable HTTP client runtime using the supplied core handler.
    pub fn new(
        client_details: ClientDetails,
        transport_options: StreamableTransportOptions,
        handler: impl ClientHandlerCore,
    ) -> Self {
        Self {
            inner: super::StreamableHttpClientBuilderBase::new(
                client_details,
                transport_options,
                Box::new(ClientCoreInternalHandler::new(Box::new(handler))),
            ),
        }
    }

    /// Use a custom [`HttpClient`] instead of the default reqwest-backed client.
    pub fn with_http_client(mut self, client: Arc<dyn HttpClient>) -> Self {
        self.inner = self.inner.with_http_client(client);
        self
    }

    /// Enable response caching for list/read/discover results.
    pub fn with_response_cache(
        mut self,
        config: super::response_cache::ResponseCacheConfig,
    ) -> Self {
        self.inner = self.inner.with_response_cache(config);
        self
    }

    /// Install a message observer for telemetry and debugging.
    pub fn with_message_observer(
        mut self,
        observer: Arc<dyn McpObserver<ServerMessage, ClientMessage>>,
    ) -> Self {
        self.inner = self.inner.with_message_observer(observer);
        self
    }

    /// Builds the client runtime.
    pub fn build(self) -> Arc<ClientRuntime> {
        self.inner.build()
    }
}

/// Creates a streamable HTTP client runtime using the default reqwest-backed client.
#[cfg(feature = "transport-streamable-http-client-reqwest")]
pub fn with_transport_options(
    client_details: ClientDetails,
    transport_options: StreamableTransportOptions,
    handler: impl ClientHandlerCore,
    message_observer: Option<Arc<dyn McpObserver<ServerMessage, ClientMessage>>>,
) -> Arc<ClientRuntime> {
    let mut builder = StreamableHttpClientBuilder::new(client_details, transport_options, handler);
    if let Some(observer) = message_observer {
        builder = builder.with_message_observer(observer);
    }
    builder.build()
}

pub(crate) struct ClientCoreInternalHandler<H> {
    handler: H,
}

impl ClientCoreInternalHandler<Box<dyn ClientHandlerCore>> {
    pub fn new(handler: Box<dyn ClientHandlerCore>) -> Self {
        Self { handler }
    }
}

#[async_trait]
impl McpClientHandler for ClientCoreInternalHandler<Box<dyn ClientHandlerCore>> {
    async fn handle_request(
        &self,
        server_jsonrpc_request: ServerJsonrpcRequest,
        runtime: &dyn McpClient,
    ) -> std::result::Result<ResultFromClient, RpcError> {
        // handle request and get the result
        self.handler
            .handle_request(server_jsonrpc_request, runtime)
            .await
    }

    async fn handle_error(
        &self,
        jsonrpc_error: &RpcError,
        runtime: &dyn McpClient,
    ) -> SdkResult<()> {
        self.handler.handle_error(jsonrpc_error, runtime).await?;
        Ok(())
    }
    async fn handle_notification(
        &self,
        server_jsonrpc_notification: NotificationFromServer,
        runtime: &dyn McpClient,
    ) -> SdkResult<()> {
        // handle notification
        self.handler
            .handle_notification(server_jsonrpc_notification, runtime)
            .await?;
        Ok(())
    }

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
