use super::{build_server, store::TaskStore};
use rocket::http::{ContentType, Header, Status};
use rocket::local::asynchronous::Client;
use serde_json::{json, Value};
use std::sync::Arc;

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
async fn smoke_test_standalone_task_server() {
    let server = build_server("127.0.0.1".into(), 8080, Arc::new(TaskStore::new()));
    let client = Client::tracked(rocket::build().mount("/", server.routes()))
        .await
        .expect("valid rocket");

    let health = client.get("/health").dispatch().await;
    assert_eq!(health.status(), Status::Ok);

    let discover = rpc(&client, "server/discover", None, json!({})).await;
    assert!(discover["result"]["capabilities"]["tools"].is_object());

    let created = rpc(
        &client,
        "tools/call",
        Some("create_task"),
        json!({"name": "create_task", "arguments": {"title": "Write Rocket smoke test", "assignee": "bob"}}),
    )
    .await;
    let id = created["result"]["structuredContent"]["id"]
        .as_str()
        .expect("created task id");

    let guide = rpc(
        &client,
        "resources/read",
        Some("taskboard://guide"),
        json!({"uri": "taskboard://guide"}),
    )
    .await;
    assert!(guide["result"]["contents"].is_array());

    let task = rpc(
        &client,
        "resources/read",
        Some(&format!("taskboard://tasks/{id}")),
        json!({"uri": format!("taskboard://tasks/{id}")}),
    )
    .await;
    assert!(task["result"]["contents"].is_array());

    let prompt = rpc(
        &client,
        "prompts/get",
        Some("triage_open_tasks"),
        json!({"name": "triage_open_tasks", "arguments": {"focus": "bob"}}),
    )
    .await;
    assert!(prompt["result"]["messages"].is_array());
}
