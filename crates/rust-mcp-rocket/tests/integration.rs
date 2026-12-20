use rocket::http::{ContentType, Header, Status};
use rocket::local::asynchronous::Client;
use rocket::Rocket;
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
            name: "rocket-test".into(),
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

fn test_rocket(mount: McpMountOptions) -> Rocket<rocket::Build> {
    let state = Arc::new(McpAppState::new(
        server_details(),
        TestHandler.to_mcp_server_handler(),
    ));
    let handler = Arc::new(McpHttpHandler::without_auth(vec![], None));
    let routes = rust_mcp_rocket::mcp_routes(state, handler, &mount);
    rocket::build().mount("/", routes)
}

const DISCOVER_BODY: &str = r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#;

#[tokio::test]
async fn health_endpoint_returns_ok() {
    let client = Client::tracked(test_rocket(mount_default())).await.unwrap();
    let response = client.get("/health").dispatch().await;
    assert_eq!(response.status(), Status::Ok);
    let body: serde_json::Value =
        serde_json::from_str(&response.into_string().await.unwrap()).unwrap();
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn mcp_discover_accepts_sse_response() {
    let client = Client::tracked(test_rocket(mount_default())).await.unwrap();
    let response = client
        .post("/mcp")
        .header(ContentType::JSON)
        .header(Header::new("Accept", "application/json, text/event-stream"))
        .header(Header::new("Mcp-Method", "server/discover"))
        .body(DISCOVER_BODY)
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::Ok);
    let content_type = response
        .headers()
        .get_one("content-type")
        .unwrap_or_default();
    assert!(content_type.starts_with("text/event-stream"));
    let body = response.into_string().await.unwrap();
    assert!(body.contains("capabilities"));
}

#[tokio::test]
async fn mcp_get_and_delete_return_method_not_allowed() {
    let client = Client::tracked(test_rocket(mount_default())).await.unwrap();
    for method in ["GET", "DELETE", "PATCH"] {
        let request = match method {
            "GET" => client.get("/mcp"),
            "DELETE" => client.delete("/mcp"),
            _ => client.patch("/mcp"),
        };
        assert_eq!(
            request.dispatch().await.status(),
            Status::MethodNotAllowed,
            "method: {method}"
        );
    }
}

#[tokio::test]
async fn rejects_oversized_and_invalid_bodies() {
    let mount = McpMountOptions {
        max_request_body_size: 32,
        ..mount_default()
    };
    let client = Client::tracked(test_rocket(mount)).await.unwrap();
    let too_large = client
        .post("/mcp")
        .header(ContentType::JSON)
        .body("x".repeat(64))
        .dispatch()
        .await;
    assert_eq!(too_large.status(), Status::PayloadTooLarge);

    let invalid_utf8 = client
        .post("/mcp")
        .header(ContentType::JSON)
        .body(vec![0xff, 0xfe])
        .dispatch()
        .await;
    assert_eq!(invalid_utf8.status(), Status::BadRequest);
}

#[tokio::test]
async fn unmatched_path_returns_not_found() {
    let client = Client::tracked(test_rocket(mount_default())).await.unwrap();
    let response = client.get("/does-not-exist").dispatch().await;
    assert_eq!(response.status(), Status::NotFound);
}

#[cfg(feature = "sse")]
#[tokio::test]
async fn sse_message_route_is_mounted_when_enabled() {
    let client = Client::tracked(test_rocket(mount_default())).await.unwrap();
    let response = client.post("/messages").body("{}").dispatch().await;
    assert_ne!(response.status(), Status::NotFound);
}

#[cfg(feature = "auth")]
#[tokio::test]
async fn oauth_flow_authorizes_mcp_request() {
    use async_trait::async_trait;
    use rocket::local::asynchronous::Client;
    use rust_mcp_sdk::auth::{AuthInfo, AuthProvider, AuthenticationError, OauthEndpoint};
    use rust_mcp_sdk::mcp_http::middleware::AuthMiddleware;
    use rust_mcp_sdk::mcp_http::{GenericBody, GenericBodyExt, McpHttpError};

    struct MockAuthProvider {
        endpoints: std::collections::HashMap<String, OauthEndpoint>,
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

        fn auth_endpoints(&self) -> Option<&std::collections::HashMap<String, OauthEndpoint>> {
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
        endpoints: std::collections::HashMap::from([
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
    let routes = rust_mcp_rocket::mcp_routes(state, handler, &mount_default());
    let client = Client::tracked(rocket::build().mount("/", routes))
        .await
        .unwrap();

    let unauthorized = client
        .post("/mcp")
        .header(ContentType::JSON)
        .header(Header::new("Mcp-Method", "server/discover"))
        .body(DISCOVER_BODY)
        .dispatch()
        .await;
    assert_eq!(unauthorized.status(), Status::Unauthorized);

    let authorize = client.get("/oauth/authorize").dispatch().await;
    assert_eq!(authorize.status(), Status::Ok);
    assert_eq!(authorize.into_string().await.unwrap(), "authorize-ok");

    let token_response = client
        .post("/oauth/token")
        .body("grant_type=client_credentials")
        .dispatch()
        .await;
    assert_eq!(token_response.status(), Status::Ok);
    let token: serde_json::Value =
        serde_json::from_str(&token_response.into_string().await.unwrap()).unwrap();
    let access_token = token["access_token"].as_str().unwrap();

    let authorized = client
        .post("/mcp")
        .header(ContentType::JSON)
        .header(Header::new("Accept", "application/json, text/event-stream"))
        .header(Header::new("Mcp-Method", "server/discover"))
        .header(Header::new(
            "Authorization",
            format!("Bearer {access_token}"),
        ))
        .body(DISCOVER_BODY)
        .dispatch()
        .await;
    assert_eq!(authorized.status(), Status::Ok);
}
