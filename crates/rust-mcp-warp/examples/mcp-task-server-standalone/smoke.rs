use super::{build_server, store::TaskStore};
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
async fn smoke_test_standalone_task_server() {
    let server = build_server("127.0.0.1".into(), 8080, Arc::new(TaskStore::new()));
    let filter = server.filter();

    let health = warp::test::request()
        .method("GET")
        .path("/health")
        .header("Host", "127.0.0.1:8080")
        .reply(&filter)
        .await;
    assert_eq!(health.status(), 200);

    let discover = rpc(filter.clone(), "server/discover", None, json!({})).await;
    assert!(discover["result"]["capabilities"]["tools"].is_object());

    let created = rpc(
        filter.clone(),
        "tools/call",
        Some("create_task"),
        json!({"name": "create_task", "arguments": {"title": "Write Warp smoke test", "assignee": "bob"}}),
    )
    .await;
    let id = created["result"]["structuredContent"]["id"]
        .as_str()
        .expect("created task id");

    let guide = rpc(
        filter.clone(),
        "resources/read",
        Some("taskboard://guide"),
        json!({"uri": "taskboard://guide"}),
    )
    .await;
    assert!(guide["result"]["contents"].is_array());

    let task = rpc(
        filter.clone(),
        "resources/read",
        Some(&format!("taskboard://tasks/{id}")),
        json!({"uri": format!("taskboard://tasks/{id}")}),
    )
    .await;
    assert!(task["result"]["contents"].is_array());

    let prompt = rpc(
        filter,
        "prompts/get",
        Some("triage_open_tasks"),
        json!({"name": "triage_open_tasks", "arguments": {"focus": "bob"}}),
    )
    .await;
    assert!(prompt["result"]["messages"].is_array());
}
