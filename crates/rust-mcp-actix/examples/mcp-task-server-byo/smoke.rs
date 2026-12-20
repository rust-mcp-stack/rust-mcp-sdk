use super::{configure_app, store::TaskStore, web, McpLayer};
use actix_web::{App, HttpServer};
use rust_mcp_sdk::{
    mcp_client::{client_runtime, ClientHandler},
    schema::{
        CallToolRequestParams, ClientCapabilities, GetPromptRequestParams, Implementation,
        ReadResourceRequestParams, RequestMetaObject, RequestParams,
    },
    ClientDetails, McpClient, RequestOptions, StreamableTransportOptions,
};
use serde_json::{json, Value};
use std::sync::Arc;

struct TestClientHandler;
impl ClientHandler for TestClientHandler {}

#[tokio::test]
async fn smoke_and_coexistence_test_byo_task_server() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let port = listener.local_addr().expect("local addr").port();

    let store = Arc::new(TaskStore::new());
    let mcp = Arc::new(McpLayer::new(store.clone(), "127.0.0.1", port));
    let mcp_state = mcp.state.clone();

    let server = HttpServer::new(move || {
        let store = store.clone();
        let mcp = mcp.clone();
        App::new()
            .configure(move |cfg| configure_app(cfg, store, &mcp))
            .default_service(actix_web::web::route().to(web::not_found))
    })
    .listen(listener)
    .expect("listen")
    .run();

    let handle = server.handle();
    let server_task = tokio::spawn(server);

    let base_url = format!("http://127.0.0.1:{port}");
    let mcp_url = format!("{base_url}/mcp");
    let http = reqwest::Client::new();

    // Wait briefly until the listener accepts connections.
    for _ in 0..50 {
        if http.get(format!("{base_url}/health")).send().await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let missing = http
        .get(format!("{base_url}/does-not-exist"))
        .send()
        .await
        .expect("GET unknown path");
    assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
    let missing_json: Value = missing.json().await.expect("missing json");
    assert_eq!(missing_json["error"], "host-404");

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
            name: "mcp-task-server-byo-smoke-client".into(),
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
            mcp_url,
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

    let created = client
        .request_tool_call(CallToolRequestParams {
            name: "create_task".into(),
            arguments: json!({
                "title": "Verify BYO coexistence",
                "description": "Created via MCP, read via GET /api/tasks.",
                "assignee": "carol"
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
        .expect("created id")
        .to_string();

    let api_list: Value = http
        .get(format!("{base_url}/api/tasks"))
        .send()
        .await
        .expect("GET /api/tasks")
        .json()
        .await
        .expect("tasks json");
    let tasks = api_list["tasks"].as_array().expect("tasks array");
    assert!(tasks.iter().any(|t| t["id"] == created_id));

    let api_single: Value = http
        .get(format!("{base_url}/api/tasks/{created_id}"))
        .send()
        .await
        .expect("GET /api/tasks/{id}")
        .json()
        .await
        .expect("single task json");
    assert_eq!(api_single["title"], "Verify BYO coexistence");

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
        .expect("read task resource");
    assert_eq!(task_res.contents.len(), 1);

    let prompt = client
        .request_prompt(GetPromptRequestParams {
            name: "triage_open_tasks".into(),
            arguments: Some(std::collections::BTreeMap::from([(
                "focus".to_string(),
                "carol".to_string(),
            )])),
            meta: RequestMetaObject::default(),
            input_responses: None,
            request_state: None,
        })
        .await
        .expect("get prompt");
    assert!(!prompt.messages.is_empty());

    client.shut_down().await.expect("client shutdown");
    mcp_state.shutdown_all_listen_streams().await;
    handle.stop(true).await;
    server_task.await.expect("join server").expect("server ok");
}
