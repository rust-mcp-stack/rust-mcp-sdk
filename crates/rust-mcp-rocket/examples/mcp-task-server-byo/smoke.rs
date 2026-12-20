use super::{build_rocket, store::TaskStore};
use rocket::http::{ContentType, Header, Status};
use rocket::local::asynchronous::Client;
use serde_json::{json, Value};
use std::sync::Arc;

fn request_body(method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
}

async fn rpc(client: &Client, method: &str, name: Option<&str>, params: Value) -> Value {
    let body = request_body(method, params).to_string();
    let mut request = client
        .post("/mcp")
        .header(ContentType::JSON)
        .header(Header::new("Host", "127.0.0.1:8080"))
        .header(Header::new("Accept", "application/json, text/event-stream"))
        .header(Header::new("Mcp-Method", method.to_owned()));
    if let Some(name) = name {
        request = request.header(Header::new("Mcp-Name", name.to_owned()));
    }
    let response = request.body(body).dispatch().await;
    assert_eq!(response.status(), Status::Ok);
    let text = response.into_string().await.expect("response body");
    let data = text
        .lines()
        .find_map(|line| line.strip_prefix("data:"))
        .expect("SSE data line");
    serde_json::from_str(data.trim()).expect("JSON-RPC response")
}

#[tokio::test]
async fn smoke_and_coexistence_test_byo_task_server() {
    let store = Arc::new(TaskStore::new());
    let rocket = build_rocket(store, "127.0.0.1:8080".parse().unwrap());
    let client = Client::tracked(rocket).await.expect("valid rocket");

    let created = rpc(
        &client,
        "tools/call",
        Some("create_task"),
        json!({"name": "create_task", "arguments": {"title": "Verify BYO coexistence", "assignee": "carol"}}),
    )
    .await;
    let id = created["result"]["structuredContent"]["id"]
        .as_str()
        .expect("created task id")
        .to_string();

    let list = client.get("/api/tasks").dispatch().await;
    assert_eq!(list.status(), Status::Ok);
    let body: Value = serde_json::from_str(&list.into_string().await.unwrap()).unwrap();
    assert!(body["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|task| task["id"] == id));

    let one = client.get(format!("/api/tasks/{id}")).dispatch().await;
    assert_eq!(one.status(), Status::Ok);

    let prompt = rpc(
        &client,
        "prompts/get",
        Some("triage_open_tasks"),
        json!({"name": "triage_open_tasks", "arguments": {"focus": "carol"}}),
    )
    .await;
    assert!(prompt["result"]["messages"].is_array());

    let missing = client.get("/does-not-exist").dispatch().await;
    assert_eq!(missing.status(), Status::NotFound);
}
