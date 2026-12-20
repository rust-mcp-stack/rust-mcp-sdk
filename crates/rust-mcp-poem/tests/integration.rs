use poem::http::StatusCode;
use poem::test::TestClient;
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler, McpMountOptions};
use rust_mcp_sdk::mcp_server::ServerHandler;
use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
use rust_mcp_sdk::{ServerDetails, ToMcpServerHandler};
use std::sync::Arc;

struct TestHandler;
impl ServerHandler for TestHandler {}

fn server_details() -> ServerDetails {
    ServerDetails {
        server_info: Implementation {
            name: "poem-test".into(),
            version: "0.1.0".into(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities::default(),
        instructions: None,
        meta: None,
    }
}

fn mount_default() -> McpMountOptions {
    McpMountOptions {
        health_endpoint: Some("/health".into()),
        ..Default::default()
    }
}

fn route(mount: &McpMountOptions) -> poem::Route {
    let state = Arc::new(McpAppState::new(
        server_details(),
        TestHandler.to_mcp_server_handler(),
    ));
    let handler = Arc::new(McpHttpHandler::without_auth(vec![], None));
    rust_mcp_poem::mcp_route(state, handler, mount)
}

const DISCOVER_BODY: &str = r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#;

#[tokio::test]
async fn health_endpoint_returns_ok() {
    let client = TestClient::new(route(&mount_default()));
    let response = client.get("/health").send().await;
    response.assert_status_is_ok();
    let body = response.0.into_body().into_bytes().await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "ok");
}

#[tokio::test]
async fn mcp_discover_accepts_sse_response() {
    let client = TestClient::new(route(&mount_default()));
    let response = client
        .post("/mcp")
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", "server/discover")
        .body(DISCOVER_BODY)
        .send()
        .await;
    response.assert_status_is_ok();
    let content_type = response
        .0
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(content_type.starts_with("text/event-stream"));
}

#[tokio::test]
async fn mcp_methods_and_body_errors() {
    let mount = McpMountOptions {
        max_request_body_size: 32,
        ..mount_default()
    };
    let client = TestClient::new(route(&mount));
    for method in ["GET", "DELETE", "PATCH"] {
        let response = client
            .request(
                poem::http::Method::from_bytes(method.as_bytes()).unwrap(),
                "/mcp",
            )
            .send()
            .await;
        response.assert_status(StatusCode::METHOD_NOT_ALLOWED);
    }
    let too_large = client.post("/mcp").body("x".repeat(64)).send().await;
    too_large.assert_status(StatusCode::PAYLOAD_TOO_LARGE);
    let invalid_utf8 = client.post("/mcp").body(vec![0xff, 0xfe]).send().await;
    invalid_utf8.assert_status(StatusCode::BAD_REQUEST);
}

#[cfg(feature = "sse")]
#[tokio::test]
async fn sse_message_route_is_mounted() {
    let client = TestClient::new(route(&mount_default()));
    let response = client.post("/messages").body("{}").send().await;
    assert_ne!(response.0.status(), StatusCode::NOT_FOUND);
}

#[cfg(feature = "auth")]
#[tokio::test]
async fn oauth_flow_authorizes_mcp_request() {
    use async_trait::async_trait;
    use rust_mcp_sdk::auth::{AuthInfo, AuthProvider, AuthenticationError, OauthEndpoint};
    use rust_mcp_sdk::mcp_http::middleware::AuthMiddleware;
    use rust_mcp_sdk::mcp_http::{GenericBody, GenericBodyExt, McpHttpError};
    use std::collections::HashMap;

    struct MockAuthProvider {
        endpoints: HashMap<String, OauthEndpoint>,
    }

    #[async_trait]
    impl AuthProvider for MockAuthProvider {
        async fn verify_token(&self, token: String) -> Result<AuthInfo, AuthenticationError> {
            if token == "valid-token" {
                Ok(AuthInfo {
                    token_unique_id: "token-1".into(),
                    client_id: Some("client-1".into()),
                    user_id: Some("user-1".into()),
                    scopes: None,
                    expires_at: Some(
                        std::time::SystemTime::now() + std::time::Duration::from_secs(3600),
                    ),
                    audience: None,
                    extra: None,
                })
            } else {
                Err(AuthenticationError::InactiveToken)
            }
        }

        fn auth_endpoints(&self) -> Option<&HashMap<String, OauthEndpoint>> {
            Some(&self.endpoints)
        }

        async fn handle_request(
            &self,
            request: http::Request<&str>,
            _state: Arc<McpAppState>,
        ) -> Result<http::Response<GenericBody>, McpHttpError> {
            let (body, content_type) = match request.uri().path() {
                "/oauth/token" => (
                    serde_json::json!({
                        "access_token": "valid-token",
                        "token_type": "Bearer",
                        "expires_in": 3600
                    })
                    .to_string(),
                    "application/json",
                ),
                _ => ("authorize-ok".to_string(), "text/plain"),
            };
            Ok(http::Response::builder()
                .status(200)
                .header("content-type", content_type)
                .body(GenericBody::from_string(body))
                .unwrap())
        }

        fn protected_resource_metadata_url(&self) -> Option<&str> {
            Some("http://127.0.0.1/.well-known/oauth-protected-resource")
        }
    }

    let provider = Arc::new(MockAuthProvider {
        endpoints: HashMap::from([
            (
                "/oauth/authorize".into(),
                OauthEndpoint::AuthorizationEndpoint,
            ),
            ("/oauth/token".into(), OauthEndpoint::TokenEndpoint),
        ]),
    });
    let state = Arc::new(McpAppState::new(
        server_details(),
        TestHandler.to_mcp_server_handler(),
    ));
    let handler = Arc::new(McpHttpHandler::new(
        Some(provider.clone()),
        vec![Arc::new(AuthMiddleware::new(provider))],
        None,
    ));
    let route = rust_mcp_poem::mcp_route(state, handler, &mount_default());
    let client = TestClient::new(route);

    let unauthorized = client
        .post("/mcp")
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", "server/discover")
        .body(DISCOVER_BODY)
        .send()
        .await;
    unauthorized.assert_status(StatusCode::UNAUTHORIZED);

    let authorize = client.get("/oauth/authorize").send().await;
    authorize.assert_status_is_ok();
    let body = authorize.0.into_body().into_bytes().await.unwrap();
    assert_eq!(String::from_utf8_lossy(&body), "authorize-ok");

    let token_response = client
        .post("/oauth/token")
        .body("grant_type=client_credentials")
        .send()
        .await;
    token_response.assert_status_is_ok();
    let body = token_response.0.into_body().into_bytes().await.unwrap();
    let token: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let access_token = token["access_token"].as_str().unwrap();

    let authorized = client
        .post("/mcp")
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", "server/discover")
        .header("Authorization", format!("Bearer {access_token}"))
        .body(DISCOVER_BODY)
        .send()
        .await;
    authorized.assert_status_is_ok();
}
