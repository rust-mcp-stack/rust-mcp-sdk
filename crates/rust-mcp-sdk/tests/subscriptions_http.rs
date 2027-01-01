#![cfg(all(feature = "server", feature = "streamable-http"))]

use async_trait::async_trait;
use mcp_axum::axum::serve;
use mcp_axum::{mcp_routes, McpMountOptions};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler};
use rust_mcp_sdk::mcp_server::{ServerHandler, ToMcpServerHandler};
use rust_mcp_sdk::schema::schema_utils::CallToolError;
use rust_mcp_sdk::schema::{
    CallToolRequestParams, CallToolResult, ContentBlock, Implementation, ListResourcesResult,
    ResourceUpdatedNotificationParams, ResultType, RpcError, ServerCapabilities, ServerResult,
    TextContent,
};
use rust_mcp_sdk::{McpServer, ServerDetails};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

#[derive(Default)]
struct UpdateHandler;

#[async_trait]
impl ServerHandler for UpdateHandler {
    async fn handle_call_tool_request(
        &self,
        params: CallToolRequestParams,
        _context: &rust_mcp_sdk::RequestContext,
        runtime: Arc<dyn McpServer>,
    ) -> Result<ServerResult, CallToolError> {
        let uri = params
            .arguments
            .as_ref()
            .and_then(|arguments| arguments.get("uri"))
            .and_then(Value::as_str)
            .expect("uri argument")
            .to_string();
        runtime
            .notify_resource_updated(ResourceUpdatedNotificationParams { uri, meta: None })
            .await
            .expect("send resource update");
        let content: ContentBlock = TextContent::new("ok".to_string(), None, None).into();
        Ok(ServerResult::CallToolResult(CallToolResult {
            content: vec![content],
            is_error: None,
            meta: None,
            result_type: ResultType::COMPLETE.to_string(),
            structured_content: None,
        }))
    }

    async fn handle_list_resources_request(
        &self,
        _params: Option<rust_mcp_sdk::schema::PaginatedRequestParams>,
        _context: &rust_mcp_sdk::RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListResourcesResult, RpcError> {
        Ok(ListResourcesResult {
            resources: vec![],
            meta: None,
            next_cursor: None,
            cache_scope: rust_mcp_sdk::schema::ListResourcesResultCacheScope::Private,
            result_type: ResultType::COMPLETE.to_string(),
            ttl_ms: 0,
        })
    }
}

fn request_meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    })
}

async fn read_sse_json(response: &mut reqwest::Response, pending: &mut String) -> Value {
    loop {
        while let Some(newline) = pending.find('\n') {
            let line = pending[..newline].trim_end_matches('\r').to_string();
            pending.drain(..=newline);
            if let Some(data) = line.strip_prefix("data: ") {
                return serde_json::from_str(data).expect("SSE data must be JSON");
            }
        }
        let chunk = response
            .chunk()
            .await
            .expect("read SSE chunk")
            .expect("SSE stream ended");
        pending.push_str(&String::from_utf8_lossy(&chunk));
    }
}

#[tokio::test]
async fn listen_stream_receives_notifications_from_other_requests() {
    let details = ServerDetails {
        server_info: Implementation {
            name: "subscription-test".to_string(),
            version: "0.1.0".to_string(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities::default(),
        meta: None,
        instructions: None,
    };
    let state = Arc::new(McpAppState::new(
        details,
        UpdateHandler.to_mcp_server_handler(),
    ));
    let mount = McpMountOptions::default();
    let app = mcp_routes(state, &mount, McpHttpHandler::without_auth(vec![], None));
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test listener");
    let addr = listener.local_addr().expect("listener address");
    let server = tokio::spawn(async move {
        serve(listener, app).await.expect("serve test app");
    });
    let mcp_url = format!("http://{addr}/mcp");
    let http = reqwest::Client::new();

    let listen = json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "subscriptions/listen",
        "params": {
            "notifications": {
                "resourceSubscriptions": ["notes://notes"]
            },
            "_meta": request_meta()
        }
    });
    let mut response = http
        .post(&mcp_url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", "subscriptions/listen")
        .json(&listen)
        .send()
        .await
        .expect("POST subscriptions/listen");
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("text/event-stream")
    );

    let mut pending = String::new();
    let ack = tokio::time::timeout(
        Duration::from_secs(5),
        read_sse_json(&mut response, &mut pending),
    )
    .await
    .expect("timed out waiting for subscription ack");
    assert_eq!(
        ack["method"],
        json!("notifications/subscriptions/acknowledged")
    );
    assert_eq!(
        ack["params"]["notifications"]["resourceSubscriptions"],
        json!(["notes://notes"])
    );
    assert_eq!(
        ack["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
        json!(10)
    );

    let result = tokio::time::timeout(
        Duration::from_secs(5),
        read_sse_json(&mut response, &mut pending),
    )
    .await
    .expect("timed out waiting for listen result");
    assert_eq!(result["id"], json!(10));

    let call = json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/call",
        "params": {
            "name": "touch",
            "arguments": { "uri": "notes://notes/note-1" },
            "_meta": request_meta()
        }
    });
    let call_response = http
        .post(&mcp_url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", "tools/call")
        .header("Mcp-Name", "touch")
        .json(&call)
        .send()
        .await
        .expect("POST tools/call");
    assert_eq!(call_response.status(), reqwest::StatusCode::OK);
    let call_body = call_response.text().await.expect("tools/call body");
    assert!(call_body.contains("\"id\":11"), "body: {call_body}");

    let update = tokio::time::timeout(
        Duration::from_secs(5),
        read_sse_json(&mut response, &mut pending),
    )
    .await
    .expect("timed out waiting for resource update");
    assert_eq!(update["method"], json!("notifications/resources/updated"));
    assert_eq!(update["params"]["uri"], json!("notes://notes/note-1"));

    drop(response);
    server.abort();
}
