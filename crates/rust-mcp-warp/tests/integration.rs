use rust_mcp_sdk::mcp_http::{
    McpAppState, McpHttpHandler, McpMountOptions, DEFAULT_MAX_REQUEST_BODY_SIZE,
};
use rust_mcp_sdk::mcp_server::ServerHandler;
use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
use rust_mcp_sdk::{ServerDetails, ToMcpServerHandler};
use std::sync::Arc;
use warp::{Filter, Reply};

struct TestHandler;
impl ServerHandler for TestHandler {}

fn server_details() -> ServerDetails {
    ServerDetails {
        server_info: Implementation {
            name: "warp-test".into(),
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

fn app(
    mount: McpMountOptions,
) -> impl Filter<Extract = (warp::reply::Response,), Error = warp::Rejection> + Clone {
    let state = Arc::new(McpAppState::new(
        server_details(),
        TestHandler.to_mcp_server_handler(),
    ));
    let handler = Arc::new(McpHttpHandler::without_auth(vec![], None));
    rust_mcp_warp::mcp_filter(state, handler, &mount)
}

fn default_mount() -> McpMountOptions {
    McpMountOptions {
        health_endpoint: Some("/health".into()),
        ..Default::default()
    }
}

const DISCOVER_BODY: &str = r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#;

#[tokio::test]
async fn health_endpoint_returns_ok() {
    let filter = app(default_mount());
    let response = warp::test::request()
        .method("GET")
        .path("/health")
        .reply(&filter)
        .await;

    assert_eq!(response.status(), 200);
    let body: serde_json::Value = serde_json::from_slice(response.body()).unwrap();
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn health_path_only_matches_get() {
    let filter = app(default_mount());
    let response = warp::test::request()
        .method("POST")
        .path("/health")
        .reply(&filter)
        .await;
    assert_eq!(response.status(), 404);
}

#[tokio::test]
async fn mcp_discover_accepts_sse_response() {
    let filter = app(default_mount());
    let response = warp::test::request()
        .method("POST")
        .path("/mcp")
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("Mcp-Method", "server/discover")
        .body(DISCOVER_BODY)
        .reply(&filter)
        .await;

    assert_eq!(response.status(), 200);
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert!(content_type.starts_with("text/event-stream"));
    let body = String::from_utf8_lossy(response.body());
    assert!(body.contains("capabilities"));
}

#[tokio::test]
async fn mcp_get_and_delete_return_method_not_allowed() {
    let filter = app(default_mount());
    for method in ["GET", "DELETE", "PATCH"] {
        let response = warp::test::request()
            .method(method)
            .path("/mcp")
            .reply(&filter)
            .await;
        assert_eq!(response.status(), 405, "method: {method}");
    }
}

#[tokio::test]
async fn rejects_non_utf8_post_body() {
    let filter = app(default_mount());
    let response = warp::test::request()
        .method("POST")
        .path("/mcp")
        .body(vec![0xff, 0xfe])
        .reply(&filter)
        .await;

    assert_eq!(response.status(), 400);
    assert_eq!(response.body(), "Request body must be valid UTF-8");
}

#[tokio::test]
async fn rejects_declared_oversized_body() {
    let mount = McpMountOptions {
        max_request_body_size: 32,
        ..default_mount()
    };
    let filter = app(mount);
    let response = warp::test::request()
        .method("POST")
        .path("/mcp")
        .header("content-length", "1000")
        .body("x".repeat(64))
        .reply(&filter)
        .await;

    assert_eq!(response.status(), 413);
}

#[tokio::test]
async fn rejects_actual_oversized_body_without_content_length() {
    let mount = McpMountOptions {
        max_request_body_size: 32,
        ..default_mount()
    };
    let filter = app(mount);
    let response = warp::test::request()
        .method("POST")
        .path("/mcp")
        .body("x".repeat(64))
        .reply(&filter)
        .await;

    assert_eq!(response.status(), 413);
}

#[tokio::test]
async fn unmatched_path_rejects_before_reading_body() {
    let mcp = app(default_mount());
    let other = warp::post()
        .and(warp::path("echo"))
        .and(warp::body::bytes())
        .map(|body: bytes::Bytes| String::from_utf8(body.to_vec()).unwrap().into_response());
    let routes = mcp.or(other).unify();

    let response = warp::test::request()
        .method("POST")
        .path("/echo")
        .body("host-body")
        .reply(&routes)
        .await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.body(), "host-body");
}

#[tokio::test]
async fn missing_health_endpoint_is_not_mounted() {
    let mount = McpMountOptions {
        health_endpoint: None,
        ..Default::default()
    };
    let filter = app(mount);
    let response = warp::test::request()
        .method("GET")
        .path("/health")
        .reply(&filter)
        .await;
    assert_eq!(response.status(), 404);
}

#[tokio::test]
async fn default_body_limit_is_used() {
    let mount = McpMountOptions::default();
    assert_eq!(mount.max_request_body_size, DEFAULT_MAX_REQUEST_BODY_SIZE);
}

#[cfg(feature = "sse")]
#[tokio::test]
async fn sse_message_route_is_mounted_when_enabled() {
    let filter = app(default_mount());
    let response = warp::test::request()
        .method("POST")
        .path("/messages")
        .body("{}")
        .reply(&filter)
        .await;
    assert_ne!(response.status(), 404);
}

#[cfg(feature = "auth")]
#[tokio::test]
async fn auth_endpoint_is_mounted_for_auth_provider() {
    use async_trait::async_trait;
    use rust_mcp_sdk::auth::{AuthInfo, AuthProvider, AuthenticationError, OauthEndpoint};
    use rust_mcp_sdk::mcp_http::{GenericBody, GenericBodyExt, McpHttpError};
    use std::collections::HashMap;

    struct MockAuthProvider {
        endpoints: HashMap<String, OauthEndpoint>,
    }

    #[async_trait]
    impl AuthProvider for MockAuthProvider {
        async fn verify_token(&self, _token: String) -> Result<AuthInfo, AuthenticationError> {
            Err(AuthenticationError::InactiveToken)
        }

        fn auth_endpoints(&self) -> Option<&HashMap<String, OauthEndpoint>> {
            Some(&self.endpoints)
        }

        async fn handle_request(
            &self,
            _request: http::Request<&str>,
            _state: Arc<McpAppState>,
        ) -> Result<http::Response<GenericBody>, McpHttpError> {
            Ok(http::Response::builder()
                .status(200)
                .body(GenericBody::from_string("auth-ok".into()))
                .unwrap())
        }

        fn protected_resource_metadata_url(&self) -> Option<&str> {
            Some("http://127.0.0.1/.well-known/oauth-protected-resource")
        }
    }

    let provider = Arc::new(MockAuthProvider {
        endpoints: HashMap::from([(
            "/.well-known/oauth-authorization-server".into(),
            OauthEndpoint::AuthorizationServerMetadata,
        )]),
    });
    let state = Arc::new(McpAppState::new(
        server_details(),
        TestHandler.to_mcp_server_handler(),
    ));
    let handler = Arc::new(McpHttpHandler::new(Some(provider), vec![], None));
    let filter = rust_mcp_warp::mcp_filter(state, handler, &default_mount());
    let response = warp::test::request()
        .method("GET")
        .path("/.well-known/oauth-authorization-server")
        .reply(&filter)
        .await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.body(), "auth-ok");
}
