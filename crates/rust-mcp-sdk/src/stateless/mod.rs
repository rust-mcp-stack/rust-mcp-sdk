//! Runtime-free stateless MCP dispatch and HTTP service.

use crate::auth::AuthInfo;
use crate::error::{McpSdkError, SdkResult};
use crate::mcp_handlers::mcp_server_handler::ServerHandler;
use crate::mcp_traits::{
    is_subscription_scoped, McpServer, McpServerHandler, RequestContext, ServerDetails,
};
use crate::schema::{
    schema_utils::{
        ClientJsonrpcNotification, ClientJsonrpcRequest, ClientMessage, FromMessage,
        MessageFromServer, ServerJsonrpcResponse, ServerMessage,
    },
    ClientRequest, JsonrpcErrorResponse, LoggingLevel, NotificationFromServer, RequestId,
    RequestMetaObject, RpcError, ServerResult, SubscriptionFilter, HEADER_MISMATCH, INVALID_PARAMS,
    METHOD_NOT_FOUND, MISSING_REQUIRED_CLIENT_CAPABILITY, UNSUPPORTED_PROTOCOL_VERSION,
};
use ::http::StatusCode;
use async_trait::async_trait;
use bytes::{Bytes, BytesMut};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{RwLock, RwLockReadGuard};

pub mod http;
pub mod hub;
pub mod stream;
pub use http::{StatelessHttpConfig, StatelessHttpService};
pub use hub::SubscriptionHub;
use stream::{close_stream, push_event, LocalBoxFuture, StreamState};
pub use stream::{StatelessEventStream, StatelessStreamResponse};

/// Result of processing one stateless request or notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatelessResponse {
    /// JSON response (`application/json`).
    Json { status: StatusCode, body: Bytes },
    /// Empty `202 Accepted` response for notifications and other no-response messages.
    Accepted,
    /// Buffered `text/event-stream` response: notification events followed by the final response.
    Sse {
        status: StatusCode,
        events: Vec<Bytes>,
    },
    /// Non-JSON error response.
    Error { status: StatusCode, body: Bytes },
}

/// Shared per-request state used by [`InlineMcpServer`].
#[derive(Clone)]
pub struct StatelessServerState {
    server_details: Arc<ServerDetails>,
    auth_info: Option<AuthInfo>,
    subscription_hub: Option<Arc<SubscriptionHub>>,
    #[cfg(feature = "server-http")]
    message_observer: Option<Arc<dyn crate::McpObserver<ClientMessage, ServerMessage>>>,
}

impl StatelessServerState {
    /// Creates state backed by the given server details.
    pub fn new(server_details: Arc<ServerDetails>) -> Self {
        Self {
            server_details,
            auth_info: None,
            subscription_hub: None,
            #[cfg(feature = "server-http")]
            message_observer: None,
        }
    }

    /// Sets the validated authentication info exposed to the handler.
    pub fn with_auth_info(mut self, auth_info: Option<AuthInfo>) -> Self {
        self.auth_info = auth_info;
        self
    }

    /// Enables isolate-local subscriptions/listen streams backed by `hub`.
    pub fn with_subscription_hub(mut self, hub: Arc<SubscriptionHub>) -> Self {
        self.subscription_hub = Some(hub);
        self
    }

    /// Sets the message observer used by the native JSON-response path.
    #[cfg(feature = "server-http")]
    pub fn with_message_observer(
        mut self,
        message_observer: Option<Arc<dyn crate::McpObserver<ClientMessage, ServerMessage>>>,
    ) -> Self {
        self.message_observer = message_observer;
        self
    }
}

/// Minimal [`McpServer`] implementation for a single stateless request.
pub struct InlineMcpServer {
    server_details: Arc<ServerDetails>,
    auth_info: RwLock<Option<AuthInfo>>,
    subscriptions: Mutex<Option<SubscriptionFilter>>,
    notifications: Mutex<Vec<Bytes>>,
    active_log_level: Mutex<Option<LoggingLevel>>,
    subscription_hub: Option<Arc<SubscriptionHub>>,
    stream_state: Option<Arc<Mutex<StreamState>>>,
    is_listen_stream: bool,
    listen_request_id: Option<RequestId>,
    #[cfg(feature = "server-http")]
    message_observer: Option<Arc<dyn crate::McpObserver<ClientMessage, ServerMessage>>>,
}

impl InlineMcpServer {
    /// Creates a request-scoped runtime from `state`.
    pub fn new(state: StatelessServerState) -> Self {
        Self {
            server_details: state.server_details,
            auth_info: RwLock::new(state.auth_info),
            subscriptions: Mutex::new(None),
            notifications: Mutex::new(Vec::new()),
            active_log_level: Mutex::new(None),
            subscription_hub: state.subscription_hub,
            stream_state: None,
            is_listen_stream: false,
            listen_request_id: None,
            #[cfg(feature = "server-http")]
            message_observer: state.message_observer,
        }
    }

    fn new_streaming(
        state: StatelessServerState,
        stream_state: Arc<Mutex<StreamState>>,
        listen_request_id: Option<RequestId>,
        is_listen_stream: bool,
    ) -> Self {
        Self {
            server_details: state.server_details,
            auth_info: RwLock::new(state.auth_info),
            subscriptions: Mutex::new(None),
            notifications: Mutex::new(Vec::new()),
            active_log_level: Mutex::new(None),
            subscription_hub: state.subscription_hub,
            stream_state: Some(stream_state),
            is_listen_stream,
            listen_request_id,
            #[cfg(feature = "server-http")]
            message_observer: state.message_observer,
        }
    }

    /// Removes and returns serialized JSON-RPC notifications emitted by the handler.
    pub fn drain_notifications(&self) -> Vec<Bytes> {
        let mut notifications = self
            .notifications
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *notifications)
    }

    fn active_request_allows_logging(&self) -> bool {
        self.active_log_level
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }
}

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl McpServer for InlineMcpServer {
    async fn start(self: Arc<Self>) -> SdkResult<()> {
        Ok(())
    }

    async fn auth_info(&self) -> RwLockReadGuard<'_, Option<AuthInfo>> {
        self.auth_info.read().await
    }

    async fn auth_info_cloned(&self) -> Option<AuthInfo> {
        self.auth_info.read().await.clone()
    }

    async fn update_auth_info(&self, auth_info: Option<AuthInfo>) {
        *self.auth_info.write().await = auth_info;
    }

    async fn stderr_message(&self, message: String) -> SdkResult<()> {
        tracing::debug!("stateless server stderr: {message}");
        Ok(())
    }

    fn session_id(&self) -> Option<rust_mcp_transport::SessionId> {
        None
    }

    fn server_details(&self) -> &ServerDetails {
        &self.server_details
    }

    fn store_subscription(&self, filter: SubscriptionFilter) {
        *self
            .subscriptions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(filter);
    }

    fn clear_subscription(&self) {
        *self
            .subscriptions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    fn subscription_filter(&self) -> Option<SubscriptionFilter> {
        self.subscriptions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn set_active_log_level(&self, level: Option<LoggingLevel>) {
        *self
            .active_log_level
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = level;
    }

    fn register_notification_transport(&self) {
        if !self.is_listen_stream {
            return;
        }
        let (Some(hub), Some(stream), Some(listen_request_id), Some(filter)) = (
            self.subscription_hub.as_ref(),
            self.stream_state.as_ref(),
            self.listen_request_id.as_ref(),
            self.subscription_filter(),
        ) else {
            return;
        };
        hub.subscribe(listen_request_id.clone(), filter, Arc::clone(stream));
    }

    async fn send(
        &self,
        message: MessageFromServer,
        _request_id: Option<RequestId>,
        _request_timeout: Option<Duration>,
    ) -> SdkResult<Option<ClientMessage>> {
        let MessageFromServer::NotificationFromServer(notification) = message else {
            return Err(McpSdkError::Internal {
                description: "server-initiated messages are not supported in stateless mode"
                    .to_string(),
            });
        };

        if matches!(
            &notification,
            NotificationFromServer::LoggingMessageNotification(_)
        ) && !self.active_request_allows_logging()
        {
            return Ok(None);
        }
        if !self.is_subscribed_to(&notification) {
            return Ok(None);
        }
        if is_subscription_scoped(&notification) && !self.is_listen_stream {
            if let Some(hub) = self.subscription_hub.as_ref() {
                hub.publish(notification);
            }
            return Ok(None);
        }

        let message = ServerMessage::from_message(
            MessageFromServer::NotificationFromServer(notification),
            None,
        )?;
        #[cfg(feature = "server-http")]
        if let Some(observer) = self.message_observer.as_ref() {
            observer.on_send(&message);
        }
        let bytes = serde_json::to_vec(&message).map_err(|error| McpSdkError::Internal {
            description: format!("failed to serialize server notification: {error}"),
        })?;
        if let Some(stream_state) = self.stream_state.as_ref() {
            push_event(stream_state, &bytes);
        } else {
            self.notifications
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(Bytes::from(bytes));
        }
        Ok(None)
    }
}

struct StatelessServerHandlerAdapter<'a, H: ServerHandler + ?Sized> {
    handler: &'a H,
}

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl<H: ServerHandler + ?Sized> McpServerHandler for StatelessServerHandlerAdapter<'_, H> {
    async fn handle_request(
        &self,
        client_jsonrpc_request: ClientJsonrpcRequest,
        runtime: Arc<dyn McpServer>,
    ) -> std::result::Result<ServerResult, RpcError> {
        dispatch_request(self.handler, client_jsonrpc_request, runtime, false).await
    }

    async fn handle_error(
        &self,
        jsonrpc_error: &RpcError,
        runtime: Arc<dyn McpServer>,
    ) -> SdkResult<()> {
        dispatch_error(self.handler, jsonrpc_error, runtime).await
    }

    async fn handle_notification(
        &self,
        client_jsonrpc_notification: ClientJsonrpcNotification,
        runtime: Arc<dyn McpServer>,
    ) -> SdkResult<()> {
        dispatch_notification(self.handler, client_jsonrpc_notification, runtime).await
    }

    fn tool_header_annotations(
        &self,
        tool_name: &str,
    ) -> Vec<crate::tool_param_headers::ToolParamHeader> {
        self.handler.tool_header_annotations(tool_name)
    }
}

/// Dispatches a parsed client message using a user [`ServerHandler`].
pub async fn dispatch_message<H: ServerHandler + ?Sized>(
    handler: &H,
    message: ClientMessage,
    state: &StatelessServerState,
) -> StatelessResponse {
    let adapter = StatelessServerHandlerAdapter { handler };
    dispatch_mcp_server_message(&adapter, message, state).await
}

/// Returns true when `message` is a `subscriptions/listen` request.
#[cfg(feature = "server-http")]
pub(crate) fn is_listen_message(message: &ClientMessage) -> bool {
    matches!(
        message,
        ClientMessage::Request(request) if request.method() == "subscriptions/listen"
    )
}

/// Returns true when the request opted into out-of-band notifications.
pub(crate) fn request_wants_streaming(request: &ClientRequest) -> bool {
    let meta = request_meta(request);
    #[allow(deprecated)]
    {
        meta.progress_token.is_some() || meta.log_level.is_some()
    }
}

/// Starts an owned handler request that produces a live SSE event stream.
pub(crate) fn stream_request<H: ServerHandler + 'static>(
    handler: H,
    request: ClientJsonrpcRequest,
    state: StatelessServerState,
    stream_state: Arc<Mutex<StreamState>>,
    is_listen: bool,
    hub: Option<Arc<SubscriptionHub>>,
) -> StatelessEventStream {
    let request_id = request.request_id().clone();
    let listen_request_id = is_listen.then(|| request_id.clone());
    let inline = Arc::new(InlineMcpServer::new_streaming(
        state,
        Arc::clone(&stream_state),
        listen_request_id,
        is_listen,
    ));
    let runtime: Arc<dyn McpServer> = inline.clone();
    let allow_subscriptions = is_listen && hub.is_some();
    let future_stream_state = Arc::clone(&stream_state);

    let future: LocalBoxFuture = Box::pin(async move {
        let result = dispatch_request(&handler, request, runtime, allow_subscriptions).await;
        if is_listen {
            match result {
                Ok(_) if inline.subscription_filter().is_some() => {
                    // Keep the listen stream open for notifications; its result
                    // is only sent when the stream is torn down gracefully.
                    return;
                }
                Ok(result) => {
                    let body = serialize_success_body(result, request_id);
                    push_event(&future_stream_state, &body);
                    close_stream(&future_stream_state);
                }
                Err(error) => {
                    let body = serialize_error_body(error, Some(request_id));
                    push_event(&future_stream_state, &body);
                    close_stream(&future_stream_state);
                }
            }
            return;
        }
        let body = match result {
            Ok(result) => serialize_success_body(result, request_id),
            Err(error) => serialize_error_body(error, Some(request_id)),
        };
        push_event(&future_stream_state, &body);
        close_stream(&future_stream_state);
    });

    StatelessEventStream::new(stream_state, future, if is_listen { hub } else { None })
}

/// Dispatches a parsed message using the internal [`McpServerHandler`] wrapper.
pub(crate) async fn dispatch_mcp_server_message(
    handler: &dyn McpServerHandler,
    message: ClientMessage,
    state: &StatelessServerState,
) -> StatelessResponse {
    #[cfg(feature = "server-http")]
    if let Some(observer) = state.message_observer.as_ref() {
        observer.on_receive(&message);
    }

    let inline = Arc::new(InlineMcpServer::new(state.clone()));
    let runtime: Arc<dyn McpServer> = inline.clone();

    match message {
        ClientMessage::Request(request) => {
            let request_id = request.request_id().clone();
            let result = handler.handle_request(request, runtime).await;
            let notifications = inline.drain_notifications();

            match result {
                Ok(result) => {
                    match serde_json::to_vec(&ServerJsonrpcResponse::new(
                        request_id.clone(),
                        result,
                    )) {
                        Ok(body) => {
                            finalize_response(StatusCode::OK, Bytes::from(body), notifications)
                        }
                        Err(error) => {
                            let error = RpcError::internal_error()
                                .with_message(format!("Failed to serialize response: {error}"));
                            build_error_response(error, Some(request_id), notifications)
                        }
                    }
                }
                Err(error) => build_error_response(error, Some(request_id), notifications),
            }
        }
        ClientMessage::Notification(notification) => {
            if let Err(error) = handler.handle_notification(notification, runtime).await {
                tracing::error!("Error handling notification: {error}");
            }
            StatelessResponse::Accepted
        }
        ClientMessage::Error(error) => {
            if let Err(handler_error) = handler.handle_error(&error.error, runtime).await {
                tracing::error!("Error handling client error response: {handler_error}");
            }
            StatelessResponse::Accepted
        }
        ClientMessage::Response(response) => {
            tracing::debug!(
                request_id = %response.id,
                "Ignoring client response in stateless mode"
            );
            StatelessResponse::Accepted
        }
    }
}

/// Builds a JSON-RPC error response with status derived from its error code.
pub fn jsonrpc_error_response(error: RpcError, request_id: Option<RequestId>) -> StatelessResponse {
    jsonrpc_error_response_with_status(status_for_rpc_error_code(error.code), error, request_id)
}

pub(crate) fn jsonrpc_error_response_with_status(
    status: StatusCode,
    error: RpcError,
    request_id: Option<RequestId>,
) -> StatelessResponse {
    let body = serialize_error(error, request_id).unwrap_or_else(|_| {
        Bytes::from_static(
            br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Failed to serialize error response"}}"#,
        )
    });
    StatelessResponse::Json { status, body }
}

fn build_error_response(
    error: RpcError,
    request_id: Option<RequestId>,
    notifications: Vec<Bytes>,
) -> StatelessResponse {
    let status = status_for_rpc_error_code(error.code);
    let body = serialize_error(error, request_id).unwrap_or_else(|_| {
        Bytes::from_static(
            br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Failed to serialize error response"}}"#,
        )
    });
    finalize_response(status, body, notifications)
}

fn serialize_error(
    error: RpcError,
    request_id: Option<RequestId>,
) -> std::result::Result<Bytes, serde_json::Error> {
    match request_id {
        Some(request_id) => {
            serde_json::to_vec(&JsonrpcErrorResponse::new(error, Some(request_id))).map(Bytes::from)
        }
        None => serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": serde_json::Value::Null,
            "error": error,
        }))
        .map(Bytes::from),
    }
}

fn serialize_success_body(result: ServerResult, request_id: RequestId) -> Bytes {
    let response = ServerJsonrpcResponse::new(request_id, result);
    match serde_json::to_vec(&response) {
        Ok(bytes) => Bytes::from(bytes),
        Err(error) => serialize_error_body(
            RpcError::internal_error()
                .with_message(format!("Failed to serialize response: {error}")),
            Some(response.id),
        ),
    }
}

fn serialize_error_body(error: RpcError, request_id: Option<RequestId>) -> Bytes {
    serialize_error(error, request_id).unwrap_or_else(|_| {
        Bytes::from_static(
            br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Failed to serialize error response"}}"#,
        )
    })
}

fn finalize_response(
    status: StatusCode,
    body: Bytes,
    notifications: Vec<Bytes>,
) -> StatelessResponse {
    if notifications.is_empty() {
        return StatelessResponse::Json { status, body };
    }

    let mut events = Vec::with_capacity(notifications.len() + 1);
    for notification in notifications {
        events.push(frame_sse_event(&notification));
    }
    events.push(frame_sse_event(&body));
    StatelessResponse::Sse { status, events }
}

pub(crate) fn frame_sse_event(payload: &[u8]) -> Bytes {
    let mut event = BytesMut::with_capacity(8 + payload.len() + 2);
    event.extend_from_slice(b"data: ");
    event.extend_from_slice(payload);
    event.extend_from_slice(b"\n\n");
    event.freeze()
}

/// Maps a JSON-RPC error code to the HTTP status prescribed for stateless responses.
pub(crate) fn status_for_rpc_error_code(code: i64) -> StatusCode {
    match code {
        c if c == METHOD_NOT_FOUND => StatusCode::NOT_FOUND,
        c if c == INVALID_PARAMS
            || c == HEADER_MISMATCH
            || c == MISSING_REQUIRED_CLIENT_CAPABILITY
            || c == UNSUPPORTED_PROTOCOL_VERSION =>
        {
            StatusCode::BAD_REQUEST
        }
        _ => StatusCode::OK,
    }
}

/// Extracts `_meta` from a standard 2026-07-28 request.
pub(crate) fn request_meta(request: &ClientRequest) -> &RequestMetaObject {
    match request {
        ClientRequest::DiscoverRequest(r) => &r.params.meta,
        ClientRequest::ListResourcesRequest(r) => &r.params.meta,
        ClientRequest::ListResourceTemplatesRequest(r) => &r.params.meta,
        ClientRequest::ReadResourceRequest(r) => &r.params.meta,
        ClientRequest::SubscriptionsListenRequest(r) => &r.params.meta,
        ClientRequest::ListPromptsRequest(r) => &r.params.meta,
        ClientRequest::GetPromptRequest(r) => &r.params.meta,
        ClientRequest::ListToolsRequest(r) => &r.params.meta,
        ClientRequest::CallToolRequest(r) => &r.params.meta,
        ClientRequest::CompleteRequest(r) => &r.params.meta,
    }
}

/// Maps a standard 2026-07-28 `ClientRequest` to its JSON-RPC method name.
pub(crate) fn method_name_for_request(request: &ClientRequest) -> &'static str {
    match request {
        ClientRequest::DiscoverRequest(_) => "server/discover",
        ClientRequest::ListResourcesRequest(_) => "resources/list",
        ClientRequest::ListResourceTemplatesRequest(_) => "resources/templates/list",
        ClientRequest::ReadResourceRequest(_) => "resources/read",
        ClientRequest::SubscriptionsListenRequest(_) => "subscriptions/listen",
        ClientRequest::ListPromptsRequest(_) => "prompts/list",
        ClientRequest::GetPromptRequest(_) => "prompts/get",
        ClientRequest::ListToolsRequest(_) => "tools/list",
        ClientRequest::CallToolRequest(_) => "tools/call",
        ClientRequest::CompleteRequest(_) => "completion/complete",
    }
}

fn stamp_server_info(result: &mut ServerResult, server_info: &crate::schema::Implementation) {
    use crate::schema::ResultMetaObject;
    let meta: &mut ResultMetaObject = match result {
        ServerResult::DiscoverResult(r) => r.meta.get_or_insert_with(ResultMetaObject::default),
        ServerResult::ListResourcesResult(r) => {
            r.meta.get_or_insert_with(ResultMetaObject::default)
        }
        ServerResult::ListResourceTemplatesResult(r) => {
            r.meta.get_or_insert_with(ResultMetaObject::default)
        }
        ServerResult::ReadResourceResult(r) => r.meta.get_or_insert_with(ResultMetaObject::default),
        ServerResult::ListPromptsResult(r) => r.meta.get_or_insert_with(ResultMetaObject::default),
        ServerResult::GetPromptResult(r) => r.meta.get_or_insert_with(ResultMetaObject::default),
        ServerResult::ListToolsResult(r) => r.meta.get_or_insert_with(ResultMetaObject::default),
        ServerResult::CallToolResult(r) => r.meta.get_or_insert_with(ResultMetaObject::default),
        ServerResult::CompleteResult(r) => r.meta.get_or_insert_with(ResultMetaObject::default),
        ServerResult::SubscriptionsListenResult(r) => {
            r.meta.io_modelcontextprotocol_server_info = Some(server_info.clone());
            return;
        }
        _ => return,
    };
    meta.io_modelcontextprotocol_server_info = Some(server_info.clone());
}

/// Shared request dispatch for native runtimes and the stateless inline path.
pub(crate) async fn dispatch_request<H: ServerHandler + ?Sized>(
    handler: &H,
    client_jsonrpc_request: ClientJsonrpcRequest,
    runtime: Arc<dyn McpServer>,
    allow_subscriptions_listen: bool,
) -> std::result::Result<ServerResult, RpcError> {
    let server_info = runtime.server_details().server_info.clone();
    let mut result = match client_jsonrpc_request {
        ClientJsonrpcRequest::Standard(standard_request) => {
            let meta = request_meta(&standard_request);
            let context = RequestContext::from_request_meta(meta)?;
            runtime.set_active_log_level(context.log_level.clone());
            let method = method_name_for_request(&standard_request);
            context
                .ensure_capabilities(method, &handler.required_capabilities_for_method(method))?;

            let output: std::result::Result<ServerResult, RpcError> = match standard_request {
                ClientRequest::ListResourcesRequest(request) => handler
                    .handle_list_resources_request(Some(request.params), &context, runtime)
                    .await
                    .map(Into::into),
                ClientRequest::ListResourceTemplatesRequest(request) => handler
                    .handle_list_resource_templates_request(Some(request.params), &context, runtime)
                    .await
                    .map(Into::into),
                ClientRequest::ReadResourceRequest(request) => {
                    handler
                        .handle_read_resource_request(request.params, &context, runtime)
                        .await
                }
                ClientRequest::ListPromptsRequest(request) => handler
                    .handle_list_prompts_request(Some(request.params), &context, runtime)
                    .await
                    .map(Into::into),
                ClientRequest::GetPromptRequest(request) => {
                    handler
                        .handle_get_prompt_request(request.params, &context, runtime)
                        .await
                }
                ClientRequest::ListToolsRequest(request) => handler
                    .handle_list_tools_request(Some(request.params), &context, runtime)
                    .await
                    .map(Into::into),
                ClientRequest::CallToolRequest(request) => {
                    context.ensure_capabilities(
                        "tools/call",
                        &handler.required_capabilities_for_tool_call(&request.params.name),
                    )?;
                    handler
                        .handle_call_tool_request_mrtr(request.params, &context, runtime)
                        .await
                }
                ClientRequest::CompleteRequest(request) => handler
                    .handle_complete_request(request.params, &context, runtime)
                    .await
                    .map(Into::into),
                ClientRequest::DiscoverRequest(request) => handler
                    .handle_discover_request(request.params, &context, runtime)
                    .await
                    .map(Into::into),
                ClientRequest::SubscriptionsListenRequest(req) => {
                    if !allow_subscriptions_listen {
                        return Err(RpcError::method_not_found().with_message(
                            "subscriptions/listen is not supported by this stateless transport",
                        ));
                    }
                    let resource_count = req.params.notifications.resource_subscriptions.len();
                    if !runtime.is_within_subscription_limit(resource_count) {
                        return Err(RpcError::new(
                            crate::schema::schema_utils::RpcErrorCodes::MISSING_REQUIRED_CLIENT_CAPABILITY,
                            format!(
                                "Subscription limit exceeded: {resource_count} resources requested"
                            ),
                            None,
                        ));
                    }
                    let result = handler
                        .handle_subscriptions_listen_request(
                            req.id.clone(),
                            req.params,
                            &context,
                            runtime.clone(),
                        )
                        .await;
                    if result.is_ok() {
                        runtime.stream_started();
                        runtime.register_notification_transport();
                        if let Some(filter) = runtime.subscription_filter() {
                            let ack = crate::schema::SubscriptionsAcknowledgedNotificationParams {
                                notifications: filter,
                                meta: Some(crate::schema::NotificationMetaObject {
                                    io_modelcontextprotocol_subscription_id: Some(req.id),
                                    ..Default::default()
                                }),
                            };
                            let _ = runtime.notify_subscriptions_acknowledged(ack).await;
                        }
                    }
                    result.map(Into::into)
                }
            };

            if matches!(output, Ok(ServerResult::InputRequiredResult(_)))
                && !matches!(method, "tools/call" | "prompts/get" | "resources/read")
            {
                return Err(RpcError::internal_error()
                    .with_message("InputRequiredResult not allowed for this method"));
            }
            output
        }
        ClientJsonrpcRequest::Custom(custom_request) => {
            let context = RequestContext::empty();
            handler
                .handle_custom_request(custom_request.into(), &context, runtime)
                .await
                .map(Into::into)
        }
    }?;
    stamp_server_info(&mut result, &server_info);
    Ok(result)
}

pub(crate) async fn dispatch_notification<H: ServerHandler + ?Sized>(
    handler: &H,
    notification: ClientJsonrpcNotification,
    runtime: Arc<dyn McpServer>,
) -> SdkResult<()> {
    match notification {
        ClientJsonrpcNotification::CancelledNotification(notification) => {
            handler
                .handle_cancelled_notification(notification.params, runtime)
                .await?;
        }
        ClientJsonrpcNotification::CustomNotification(notification) => {
            handler
                .handle_custom_notification(notification.into())
                .await?;
        }
    }
    Ok(())
}

pub(crate) async fn dispatch_error<H: ServerHandler + ?Sized>(
    handler: &H,
    error: &RpcError,
    runtime: Arc<dyn McpServer>,
) -> SdkResult<()> {
    handler.handle_error(error, runtime).await?;
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::schema::{
        CancelledNotificationParams, Implementation, ListToolsResult, ListToolsResultCacheScope,
        LoggingLevel, LoggingMessageNotificationParams, PaginatedRequestParams, ProgressToken,
    };
    use serde_json::Value;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct TestHandler {
        cancelled: Arc<AtomicBool>,
    }

    impl TestHandler {
        fn new() -> Self {
            Self {
                cancelled: Arc::new(AtomicBool::new(false)),
            }
        }
    }

    #[async_trait]
    impl ServerHandler for TestHandler {
        async fn handle_list_tools_request(
            &self,
            _params: Option<PaginatedRequestParams>,
            _context: &RequestContext,
            runtime: Arc<dyn McpServer>,
        ) -> std::result::Result<ListToolsResult, RpcError> {
            runtime
                .report_progress(
                    Some(ProgressToken::String("p1".to_string())),
                    1.0,
                    Some(2.0),
                    Some("first".to_string()),
                )
                .await
                .expect("progress notification");
            runtime
                .report_progress(
                    Some(ProgressToken::String("p1".to_string())),
                    2.0,
                    Some(2.0),
                    Some("second".to_string()),
                )
                .await
                .expect("progress notification");
            Ok(ListToolsResult {
                cache_scope: ListToolsResultCacheScope::Private,
                meta: None,
                next_cursor: None,
                result_type: "complete".to_string(),
                tools: Vec::new(),
                ttl_ms: 0,
            })
        }

        async fn handle_cancelled_notification(
            &self,
            _params: CancelledNotificationParams,
            _runtime: Arc<dyn McpServer>,
        ) -> std::result::Result<(), RpcError> {
            self.cancelled.store(true, Ordering::SeqCst);
            Ok(())
        }
    }

    struct LoggingHandler;

    #[async_trait]
    impl ServerHandler for LoggingHandler {
        async fn handle_list_tools_request(
            &self,
            _params: Option<PaginatedRequestParams>,
            _context: &RequestContext,
            runtime: Arc<dyn McpServer>,
        ) -> std::result::Result<ListToolsResult, RpcError> {
            runtime
                .notify_log_message(LoggingMessageNotificationParams {
                    level: LoggingLevel::Info,
                    data: serde_json::json!("hello"),
                    logger: None,
                    meta: None,
                })
                .await
                .expect("log notification");
            Ok(ListToolsResult {
                cache_scope: ListToolsResultCacheScope::Private,
                meta: None,
                next_cursor: None,
                result_type: "complete".to_string(),
                tools: Vec::new(),
                ttl_ms: 0,
            })
        }
    }

    fn test_state() -> StatelessServerState {
        StatelessServerState::new(Arc::new(ServerDetails {
            server_info: Implementation {
                name: "test-server".to_string(),
                version: "0.1.0".to_string(),
                ..Implementation::default()
            },
            capabilities: crate::schema::ServerCapabilities::default(),
            instructions: None,
            meta: None,
        }))
    }

    fn parse_message(body: &str) -> ClientMessage {
        serde_json::from_str(body).expect("valid client message")
    }

    #[tokio::test]
    async fn dispatches_json_response_and_stamps_server_info() {
        let handler = TestHandler::new();
        let message = parse_message(
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        );
        let response = dispatch_message(&handler, message, &test_state()).await;
        let StatelessResponse::Json { status, body } = response else {
            panic!("expected JSON response");
        };
        assert_eq!(status, StatusCode::OK);
        let value: Value = serde_json::from_slice(&body).expect("valid JSON");
        assert_eq!(value["jsonrpc"], "2.0");
        assert_eq!(value["id"], 1);
        assert_eq!(value["result"]["resultType"], "complete");
        assert_eq!(
            value["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
            "test-server"
        );
    }

    #[tokio::test]
    async fn dispatches_notification_as_accepted() {
        let handler = TestHandler::new();
        let cancelled = handler.cancelled.clone();
        let message = parse_message(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#,
        );
        let response = dispatch_message(&handler, message, &test_state()).await;
        assert_eq!(response, StatelessResponse::Accepted);
        assert!(cancelled.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn maps_method_not_found_to_404_jsonrpc_error() {
        let handler = TestHandler::new();
        let message =
            parse_message(r#"{"jsonrpc":"2.0","id":7,"method":"custom/unknown","params":{}}"#);
        let response = dispatch_message(&handler, message, &test_state()).await;
        let StatelessResponse::Json { status, body } = response else {
            panic!("expected JSON error response");
        };
        assert_eq!(status, StatusCode::NOT_FOUND);
        let value: Value = serde_json::from_slice(&body).expect("valid JSON");
        assert_eq!(value["id"], 7);
        assert_eq!(value["error"]["code"], METHOD_NOT_FOUND);
    }

    #[tokio::test]
    async fn returns_buffered_sse_for_emitted_notifications() {
        let handler = TestHandler::new();
        let state = test_state();
        let message = parse_message(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        );
        let response = dispatch_message(&handler, message, &state).await;
        let StatelessResponse::Sse { status, events } = response else {
            panic!("expected SSE response");
        };
        assert_eq!(status, StatusCode::OK);
        assert_eq!(events.len(), 3);
        let first = std::str::from_utf8(&events[0]).expect("utf8");
        assert!(first.starts_with("data: "));
        assert!(first.contains("notifications/progress"));
        assert!(first.contains("\"progressToken\":\"p1\""));
        let second = std::str::from_utf8(&events[1]).expect("utf8");
        assert!(second.contains("notifications/progress"));
        let last = std::str::from_utf8(&events[2]).expect("utf8");
        assert!(last.contains("\"resultType\":\"complete\""));
    }

    #[tokio::test]
    async fn logs_are_dropped_without_log_level_and_emitted_with_it() {
        let state = test_state();
        let handler = LoggingHandler;

        let without_log_level = parse_message(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        );
        let response = dispatch_message(&handler, without_log_level, &state).await;
        assert!(matches!(response, StatelessResponse::Json { .. }));

        let with_log_level = parse_message(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{},"io.modelcontextprotocol/logLevel":"info"}}}"#,
        );
        let response = dispatch_message(&handler, with_log_level, &state).await;
        let StatelessResponse::Sse { events, .. } = response else {
            panic!("expected SSE response");
        };
        assert_eq!(events.len(), 2);
        let notification = std::str::from_utf8(&events[0]).expect("utf8");
        assert!(notification.contains("notifications/message"));
    }

    #[tokio::test]
    async fn subscriptions_listen_is_method_not_found() {
        let handler = TestHandler::new();
        let message = parse_message(
            r#"{"jsonrpc":"2.0","id":5,"method":"subscriptions/listen","params":{"notifications":{},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        );
        let response = dispatch_message(&handler, message, &test_state()).await;
        let StatelessResponse::Json { status, body } = response else {
            panic!("expected JSON error response");
        };
        assert_eq!(status, StatusCode::NOT_FOUND);
        let value: Value = serde_json::from_slice(&body).expect("valid JSON");
        assert_eq!(value["id"], 5);
        assert_eq!(value["error"]["code"], METHOD_NOT_FOUND);
    }
}
