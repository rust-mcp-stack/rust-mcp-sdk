use super::{build_route, store::TaskStore};
use poem::http::StatusCode;
use poem::test::TestClient;
use serde_json::Value;
use std::sync::Arc;

const DISCOVER_BODY: &str = r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#;

#[tokio::test]
async fn smoke_test_standalone_task_server() {
    let client = TestClient::new(build_route(Arc::new(TaskStore::new())));
    client
        .get("/health")
        .send()
        .await
        .assert_status(StatusCode::OK);
    let response = client
        .post("/mcp")
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", "server/discover")
        .body(DISCOVER_BODY)
        .send()
        .await;
    response.assert_status(StatusCode::OK);
    let body = response.0.into_body().into_bytes().await.unwrap();
    let text = String::from_utf8_lossy(&body);
    let data = text
        .lines()
        .find_map(|line| line.strip_prefix("data:"))
        .unwrap();
    let discover: Value = serde_json::from_str(data.trim()).unwrap();
    assert!(discover["result"]["capabilities"]["tools"].is_object());
}
