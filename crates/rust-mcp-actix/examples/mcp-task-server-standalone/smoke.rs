use super::{build_server, store::TaskStore};
use rust_mcp_sdk::{
    mcp_client::{client_runtime, ClientHandler},
    schema::{
        CallToolRequestParams, ClientCapabilities, GetPromptRequestParams, Implementation,
        ReadResourceRequestParams, RequestMetaObject, RequestParams,
    },
    ClientDetails, McpClient, RequestOptions, StreamableTransportOptions,
};
use serde_json::json;
use std::sync::Arc;

struct TestClientHandler;
impl ClientHandler for TestClientHandler {}

fn pick_unused_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().expect("local addr").port()
}

#[tokio::test]
async fn smoke_test_standalone_task_server() {
    let port = pick_unused_port();
    let mcp_url = format!("http://127.0.0.1:{port}/mcp");
    let health_url = format!("http://127.0.0.1:{port}/health");

    let store = Arc::new(TaskStore::new());
    let server = build_server("127.0.0.1".into(), port, store);
    let runtime = server.start_runtime().await.expect("start server runtime");

    let http = reqwest::Client::new();

    // Wait briefly until the listener accepts connections.
    for _ in 0..50 {
        if http.get(&health_url).send().await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let get_mcp = http.get(&mcp_url).send().await.expect("GET /mcp");
    assert_eq!(get_mcp.status(), reqwest::StatusCode::METHOD_NOT_ALLOWED);

    let raw_discover = http
        .post(&mcp_url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", "server/discover")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        }))
        .send()
        .await
        .expect("POST /mcp server/discover");
    assert!(raw_discover.status().is_success());

    let client_details = ClientDetails {
        client_info: Implementation {
            name: "mcp-task-server-smoke-client".into(),
            version: "0.1.0".into(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ClientCapabilities::default(),
    };

    let client = client_runtime::with_transport_options(
        client_details,
        StreamableTransportOptions {
            mcp_url: mcp_url.clone(),
            request_options: RequestOptions::default(),
        },
        TestClientHandler,
        None,
    );
    client.clone().start().await.expect("start client");

    let discover = client
        .request_discover(RequestParams::default())
        .await
        .expect("discover");
    assert!(discover.capabilities.tools.is_some());
    assert!(discover.capabilities.resources.is_some());
    assert!(discover.capabilities.prompts.is_some());

    let tools = client.request_tool_list(None).await.expect("list tools");
    assert_eq!(tools.tools.len(), 3);

    let created = client
        .request_tool_call(CallToolRequestParams {
            name: "create_task".into(),
            arguments: json!({
                "title": "Write Actix smoke test",
                "description": "Cover tools, resources, and prompts.",
                "assignee": "bob"
            })
            .as_object()
            .cloned(),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("create_task");
    assert_ne!(created.is_error, Some(true));
    let created_id = created
        .structured_content
        .as_ref()
        .and_then(|m| m.get("id"))
        .and_then(|v| v.as_str())
        .expect("created task id")
        .to_string();

    let blank_err = client
        .request_tool_call(CallToolRequestParams {
            name: "create_task".into(),
            arguments: json!({ "title": "   " }).as_object().cloned(),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("blank title returns CallToolResult error");
    assert_eq!(blank_err.is_error, Some(true));

    let found = client
        .request_tool_call(CallToolRequestParams {
            name: "search_tasks".into(),
            arguments: json!({ "query": "actix" }).as_object().cloned(),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("search_tasks");
    assert_ne!(found.is_error, Some(true));

    let updated = client
        .request_tool_call(CallToolRequestParams {
            name: "update_task_status".into(),
            arguments: json!({ "id": created_id, "status": "in_progress" })
                .as_object()
                .cloned(),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("update_task_status");
    assert_ne!(updated.is_error, Some(true));

    let missing_err = client
        .request_tool_call(CallToolRequestParams {
            name: "update_task_status".into(),
            arguments: json!({ "id": "task-999", "status": "done" })
                .as_object()
                .cloned(),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("missing task returns CallToolResult error");
    assert_eq!(missing_err.is_error, Some(true));

    let resources = client
        .request_resource_list(None)
        .await
        .expect("list resources");
    assert_eq!(resources.resources.len(), 1);

    let templates = client
        .request_resource_template_list(None)
        .await
        .expect("list resource templates");
    assert_eq!(templates.resource_templates.len(), 1);

    let guide = client
        .request_resource_read(ReadResourceRequestParams {
            uri: "taskboard://guide".into(),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("read guide");
    assert_eq!(guide.contents.len(), 1);

    let task_res = client
        .request_resource_read(ReadResourceRequestParams {
            uri: format!("taskboard://tasks/{created_id}"),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("read created task resource");
    assert_eq!(task_res.contents.len(), 1);

    let missing_res = client
        .request_resource_read(ReadResourceRequestParams {
            uri: "taskboard://tasks/does-not-exist".into(),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await;
    assert!(missing_res.is_err());

    let prompts = client
        .request_prompt_list(None)
        .await
        .expect("list prompts");
    assert_eq!(prompts.prompts.len(), 1);

    let prompt = client
        .request_prompt(GetPromptRequestParams {
            name: "triage_open_tasks".into(),
            arguments: Some(std::collections::BTreeMap::from([(
                "focus".to_string(),
                "bob".to_string(),
            )])),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("get prompt");
    assert!(!prompt.messages.is_empty());

    client.shut_down().await.expect("client shutdown");
    runtime.graceful_shutdown(None);
    runtime.await_server().await.expect("server shutdown");
}
