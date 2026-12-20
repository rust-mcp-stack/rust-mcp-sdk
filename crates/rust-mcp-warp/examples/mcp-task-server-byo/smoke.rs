use super::{build_filter, handle_rejection, store::TaskStore};
use serde_json::{json, Value};
use std::sync::Arc;
use warp::{Filter, Rejection};

fn request_body(method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params
    })
}

async fn rpc<F>(filter: F, method: &str, name: Option<&str>, params: Value) -> Value
where
    F: Filter<Extract = (warp::reply::Response,), Error = Rejection>
        + Clone
        + Send
        + Sync
        + 'static,
{
    let body = request_body(method, params).to_string();
    let mut req = warp::test::request()
        .method("POST")
        .path("/mcp")
        .header("Host", "127.0.0.1:8080")
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", method);
    if let Some(name) = name {
        req = req.header("Mcp-Name", name);
    }
    let response = req.body(body).reply(&filter).await;
    assert_eq!(response.status(), 200);
    let text = String::from_utf8_lossy(response.body());
    let data = text
        .lines()
        .find_map(|line| line.strip_prefix("data:"))
        .expect("SSE data line");
    serde_json::from_str(data.trim()).expect("JSON-RPC response")
}

#[tokio::test]
async fn smoke_and_coexistence_test_byo_task_server() {
    let store = Arc::new(TaskStore::new());
    let filter = build_filter(store.clone(), "127.0.0.1", 8080);

    let created = rpc(
        filter.clone(),
        "tools/call",
        Some("create_task"),
        json!({"name": "create_task", "arguments": {"title": "Verify BYO coexistence", "assignee": "carol"}}),
    )
    .await;
    let id = created["result"]["structuredContent"]["id"]
        .as_str()
        .expect("created task id")
        .to_string();

    let list = warp::test::request()
        .method("GET")
        .path("/api/tasks")
        .header("Host", "127.0.0.1:8080")
        .reply(&filter)
        .await;
    assert_eq!(list.status(), 200);
    let body: Value = serde_json::from_slice(list.body()).unwrap();
    assert!(body["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|task| task["id"] == id));

    let one = warp::test::request()
        .method("GET")
        .path(&format!("/api/tasks/{id}"))
        .header("Host", "127.0.0.1:8080")
        .reply(&filter)
        .await;
    assert_eq!(one.status(), 200);

    let prompt = rpc(
        filter.clone(),
        "prompts/get",
        Some("triage_open_tasks"),
        json!({"name": "triage_open_tasks", "arguments": {"focus": "carol"}}),
    )
    .await;
    assert!(prompt["result"]["messages"].is_array());

    let recovered = filter.recover(handle_rejection);
    let missing = warp::test::request()
        .method("GET")
        .path("/does-not-exist")
        .header("Host", "127.0.0.1:8080")
        .reply(&recovered)
        .await;
    assert_eq!(missing.status(), 404);
    let body: Value = serde_json::from_slice(missing.body()).unwrap();
    assert_eq!(body["error"], "host-404");
}
