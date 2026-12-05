//! Regression test for https://github.com/rust-mcp-stack/rust-mcp-filesystem/issues/104
//!
//! A JSON-RPC server must answer every request. Before this fix,
//! `ServerRuntime::handle_message` returned an `Err` for any handler failure
//! while `!is_initialized()` and `start()` logged and discarded it, so a
//! client probing with `server/discover` before `initialize` received nothing
//! at all (and eventually timed out).

#[path = "common/common.rs"]
pub mod common;

mod pre_initialize_error {
    use async_trait::async_trait;
    use rust_mcp_sdk::mcp_server::{
        server_runtime::create_server, McpServerOptions, ToMcpServerHandler,
    };
    use rust_mcp_sdk::schema::schema_utils::{
        ClientMessage, ClientMessages, MessageFromServer, ServerMessage, ServerMessages,
    };
    use rust_mcp_sdk::schema::RequestId;
    use rust_mcp_sdk::{
        IoStream, McpDispatch, McpServer, MessageDispatcher, Transport, TransportDispatcher,
        TransportResult,
    };
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::sync::{mpsc, oneshot, Mutex, RwLock};
    use tokio::task::JoinHandle;
    use tokio::time::timeout;
    use tokio_stream::wrappers::ReceiverStream;

    use crate::common::task_runner::McpTaskRunner;
    use crate::common::test_server_common::{test_server_details, TestServerHandler};

    /// In-memory transport: pushes parsed client messages into the runtime and
    /// records everything the runtime sends back.
    struct MockTransport {
        inbound: Mutex<Option<mpsc::Receiver<ClientMessages>>>,
        outbound: mpsc::UnboundedSender<ServerMessages>,
        message_sender: Arc<RwLock<Option<MessageDispatcher<ClientMessage>>>>,
        error_stream: RwLock<Option<IoStream>>,
    }

    #[async_trait]
    impl Transport<ClientMessages, MessageFromServer, ClientMessage, ServerMessages, ServerMessage>
        for MockTransport
    {
        async fn start(&self) -> TransportResult<ReceiverStream<ClientMessages>> {
            let receiver = self
                .inbound
                .lock()
                .await
                .take()
                .expect("MockTransport::start called more than once");
            Ok(ReceiverStream::new(receiver))
        }

        fn message_sender(&self) -> Arc<RwLock<Option<MessageDispatcher<ClientMessage>>>> {
            self.message_sender.clone()
        }

        fn error_stream(&self) -> &RwLock<Option<IoStream>> {
            &self.error_stream
        }

        async fn shut_down(&self) -> TransportResult<()> {
            Ok(())
        }

        async fn is_shut_down(&self) -> bool {
            false
        }

        async fn consume_string_payload(&self, _payload: &str) -> TransportResult<()> {
            Ok(())
        }

        async fn pending_request_tx(
            &self,
            _request_id: &RequestId,
        ) -> Option<oneshot::Sender<ClientMessage>> {
            None
        }

        async fn keep_alive(
            &self,
            _interval: Duration,
            _disconnect_tx: oneshot::Sender<()>,
        ) -> TransportResult<JoinHandle<()>> {
            Ok(tokio::spawn(async {}))
        }
    }

    #[async_trait]
    impl McpDispatch<ClientMessages, ServerMessages, ClientMessage, ServerMessage> for MockTransport {
        async fn send_message(
            &self,
            message: ServerMessages,
            _request_timeout: Option<Duration>,
        ) -> TransportResult<Option<ClientMessages>> {
            let _ = self.outbound.send(message);
            Ok(None)
        }

        async fn send(
            &self,
            _message: ServerMessage,
            _timeout: Option<Duration>,
        ) -> TransportResult<Option<ClientMessage>> {
            Ok(None)
        }

        async fn send_batch(
            &self,
            _message: Vec<ServerMessage>,
            _timeout: Option<Duration>,
        ) -> TransportResult<Option<Vec<ClientMessage>>> {
            Ok(None)
        }

        async fn write_str(&self, _payload: &str, _skip_store: bool) -> TransportResult<()> {
            Ok(())
        }
    }

    impl
        TransportDispatcher<
            ClientMessages,
            MessageFromServer,
            ClientMessage,
            ServerMessages,
            ServerMessage,
        > for MockTransport
    {
    }

    fn mock_transport() -> (
        MockTransport,
        mpsc::Sender<ClientMessages>,
        mpsc::UnboundedReceiver<ServerMessages>,
    ) {
        let (inbound_tx, inbound_rx) = mpsc::channel(8);
        let (outbound_tx, outbound_rx) = mpsc::unbounded_channel();

        let transport = MockTransport {
            inbound: Mutex::new(Some(inbound_rx)),
            outbound: outbound_tx,
            message_sender: Arc::new(RwLock::new(None)),
            error_stream: RwLock::new(None),
        };

        (transport, inbound_tx, outbound_rx)
    }

    struct RunningServer {
        inbound: mpsc::Sender<ClientMessages>,
        outbound: mpsc::UnboundedReceiver<ServerMessages>,
    }

    fn spawn_runtime() -> RunningServer {
        let (transport, inbound, outbound) = mock_transport();

        let runtime = create_server(McpServerOptions {
            server_details: test_server_details(),
            transport,
            handler: TestServerHandler {
                mcp_task_runner: McpTaskRunner::new(),
            }
            .to_mcp_server_handler(),
            task_store: None,
            client_task_store: None,
            message_observer: None,
        });

        tokio::spawn(runtime.clone().start());

        RunningServer { inbound, outbound }
    }

    async fn send_and_receive(
        server: &mut RunningServer,
        message: serde_json::Value,
    ) -> ServerMessage {
        let client_message: ClientMessages =
            serde_json::from_value(message).expect("test message must be valid JSON-RPC");

        server
            .inbound
            .send(client_message)
            .await
            .expect("runtime inbound channel closed");

        let response = timeout(Duration::from_secs(2), server.outbound.recv())
            .await
            .expect("server sent no JSON-RPC response within 2s (message was dropped)")
            .expect("runtime outbound channel closed");

        match response {
            ServerMessages::Single(message) => message,
            ServerMessages::Batch(_) => panic!("expected a single response, got a batch"),
        }
    }

    fn assert_method_not_found(response: ServerMessage, expected_id: i64) {
        match response {
            ServerMessage::Error(error) => {
                assert_eq!(error.id, Some(RequestId::Integer(expected_id)));
                assert_eq!(
                    error.error.code, -32601,
                    "expected METHOD_NOT_FOUND, got: {:?}",
                    error.error
                );
            }
            other => panic!("expected a JSON-RPC error response, got: {other:?}"),
        }
    }

    #[tokio::test]
    async fn server_discover_before_initialize_gets_error_response() {
        let mut server = spawn_runtime();

        let response = send_and_receive(
            &mut server,
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 42,
                "method": "server/discover",
                "params": { "_meta": { "protocolVersion": "2026-07-28" } }
            }),
        )
        .await;

        assert_method_not_found(response, 42);
    }

    #[tokio::test]
    async fn unknown_method_before_initialize_gets_error_response() {
        let mut server = spawn_runtime();

        let response = send_and_receive(
            &mut server,
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "foo/bar",
                "params": {}
            }),
        )
        .await;

        assert_method_not_found(response, 1);
    }

    #[tokio::test]
    async fn server_keeps_working_after_pre_initialize_error() {
        let mut server = spawn_runtime();

        let error = send_and_receive(
            &mut server,
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "foo/bar",
                "params": {}
            }),
        )
        .await;
        assert_method_not_found(error, 1);

        let response = send_and_receive(
            &mut server,
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": { "name": "test-client", "version": "0.1.0" }
                }
            }),
        )
        .await;

        assert!(
            matches!(response, ServerMessage::Response(_)),
            "initialize must still succeed, got: {response:?}"
        );
    }
}
