use axum::body::Body;
use axum::http::{Method, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use rust_mcp_axum::{mcp_routes, AxumServerOptions, McpMountOptions};
use rust_mcp_sdk::id_generator::{FastIdGenerator, UuidGenerator};
use rust_mcp_sdk::mcp_http::McpAppState;
use rust_mcp_sdk::mcp_http::McpHttpHandler;
use rust_mcp_sdk::mcp_server::ServerHandler;
use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
use rust_mcp_sdk::{ServerDetails, ToMcpServerHandler};
use std::sync::Arc;
use tower::ServiceExt;

fn test_server_details() -> ServerDetails {
    ServerDetails {
        server_info: Implementation {
            name: "test-server".into(),
            version: "0.1.0".into(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities::default(),
        meta: None,
        instructions: None,
    }
}

#[derive(Default)]
struct DummyHandler;
impl ServerHandler for DummyHandler {}

fn make_app(http_handler: McpHttpHandler, mount: &McpMountOptions) -> Router {
    let state = Arc::new(McpAppState {
        id_generator: Arc::new(UuidGenerator {}),
        stream_id_gen: Arc::new(FastIdGenerator::new(Some("s_"))),
        server_details: Arc::new(test_server_details()),
        handler: DummyHandler.to_mcp_server_handler(),
        ping_interval: std::time::Duration::from_secs(12),
        transport_options: Default::default(),
        enable_json_response: false,
        message_observer: None,
        extensions: Arc::new(tokio::sync::RwLock::new(None)),
        active_listen_streams: Arc::new(tokio::sync::Mutex::new(Vec::new())),
        max_listen_streams: rust_mcp_sdk::mcp_http::DEFAULT_MAX_LISTEN_STREAMS,
        listen_hub: Default::default(),
    });
    mcp_routes(state, mount, http_handler)
}

fn default_mount() -> McpMountOptions {
    McpMountOptions {
        streamable_http_endpoint: "/mcp".into(),
        sse_endpoint: "/sse".into(),
        sse_messages_endpoint: "/messages".into(),
        health_endpoint: Some("/health".into()),
        ..Default::default()
    }
}

// =====================================================================
// McpMountOptions tests
// =====================================================================

#[test]
fn test_axum_mount_options_default() {
    let mount = McpMountOptions::default();
    assert_eq!(mount.streamable_http_endpoint, "/mcp");
    assert_eq!(mount.sse_endpoint, "/sse");
    assert_eq!(mount.sse_messages_endpoint, "/messages");
    assert!(mount.health_endpoint.is_none());
    assert_eq!(mount.max_request_body_size, 4 * 1024 * 1024);
}

#[test]
fn test_axum_mount_options_custom() {
    let mount = McpMountOptions {
        streamable_http_endpoint: "/api/mcp".into(),
        sse_endpoint: "/api/sse".into(),
        sse_messages_endpoint: "/api/messages".into(),
        health_endpoint: Some("/api/health".into()),
        ..Default::default()
    };
    assert_eq!(mount.streamable_http_endpoint, "/api/mcp");
    assert_eq!(mount.sse_endpoint, "/api/sse");
    assert_eq!(mount.sse_messages_endpoint, "/api/messages");
    assert_eq!(mount.health_endpoint, Some("/api/health".into()));
}

// =====================================================================
// AxumServerOptions -> McpMountOptions bridge
// =====================================================================

#[test]
fn test_resolve_mount_options_default() {
    let options = AxumServerOptions::default();
    let mount = options.resolve_mount_options();
    assert_eq!(mount.streamable_http_endpoint, "/mcp");
    assert_eq!(mount.sse_endpoint, "/sse");
    assert_eq!(mount.sse_messages_endpoint, "/messages");
    assert!(mount.health_endpoint.is_none());
    assert_eq!(mount.max_request_body_size, 4 * 1024 * 1024);
}

#[test]
fn test_resolve_mount_options_custom() {
    let options = AxumServerOptions {
        custom_streamable_http_endpoint: Some("/custom/mcp".into()),
        custom_sse_endpoint: Some("/custom/sse".into()),
        custom_messages_endpoint: Some("/custom/msg".into()),
        health_endpoint: Some("/custom/health".into()),
        max_request_body_size: Some(1024),
        ..AxumServerOptions::default()
    };
    let mount = options.resolve_mount_options();
    assert_eq!(mount.streamable_http_endpoint, "/custom/mcp");
    assert_eq!(mount.sse_endpoint, "/custom/sse");
    assert_eq!(mount.sse_messages_endpoint, "/custom/msg");
    assert_eq!(mount.health_endpoint, Some("/custom/health".into()));
    assert_eq!(mount.max_request_body_size, 1024);
}

// =====================================================================
// Health check route tests
// =====================================================================

#[tokio::test]
async fn test_health_endpoint_returns_200() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();
    let app = make_app(handler, &mount);

    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::GET)
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "ok");
    assert!(json["server"].is_string());
    assert!(json["version"].is_string());
}

#[tokio::test]
async fn test_health_endpoint_disabled_when_none() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = McpMountOptions {
        health_endpoint: None,
        ..default_mount()
    };
    let app = make_app(handler, &mount);

    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::GET)
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Fallback should handle it (404)
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

// =====================================================================
// Streamable HTTP route tests
// =====================================================================

#[tokio::test]
async fn test_streamable_http_get_without_session_id() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();
    let app = make_app(handler, &mount);

    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::GET)
                .uri("/mcp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Without sessionId query param, should get an error
    assert!(!response.status().is_success());
}

#[tokio::test]
async fn test_streamable_http_post_invalid_body() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();
    let app = make_app(handler, &mount);

    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header("Content-Type", "application/json")
                .body(Body::from("not-valid-json"))
                .unwrap(),
        )
        .await
        .unwrap();

    // Should get an error response
    assert!(!response.status().is_success());
}

#[tokio::test]
async fn test_streamable_http_post_non_utf8_body_rejected() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();
    let app = make_app(handler, &mount);

    // Raw bytes with an invalid UTF-8 sequence (0xFF 0xFE 0xFD)
    let non_utf8 = vec![0xFF, 0xFE, 0xFD];
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header("Content-Type", "application/json")
                .body(Body::from(non_utf8))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_streamable_http_delete_without_session_id() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();
    let app = make_app(handler, &mount);

    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::DELETE)
                .uri("/mcp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Without sessionId query param, should get an error
    assert!(!response.status().is_success());
}

#[tokio::test]
async fn test_reject_oversized_request_body_byo() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = McpMountOptions {
        max_request_body_size: 1024,
        ..default_mount()
    };
    let app = make_app(handler, &mount);

    let oversized_body = "x".repeat(4096);
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header("Content-Type", "application/json")
                .body(Body::from(oversized_body))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

// =====================================================================
// Fallback route tests
// =====================================================================

#[tokio::test]
async fn test_fallback_unknown_path_returns_404() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();
    let app = make_app(handler, &mount);

    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::GET)
                .uri("/non-existent-path")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = response.collect().await.unwrap().to_bytes();
    let body_str = String::from_utf8_lossy(&body);
    assert!(body_str.contains("does not exist"));
}

// =====================================================================
// SSE endpoint presence test
// =====================================================================

#[tokio::test]
async fn test_sse_endpoint_accepts_connection() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();
    let app = make_app(handler, &mount);

    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::GET)
                .uri("/sse")
                .header("Accept", "text/event-stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // SSE endpoint should accept the connection
    assert!(response.status().is_success());
}

// =====================================================================
// Messages endpoint test
// =====================================================================

#[tokio::test]
async fn test_messages_endpoint_rejects_invalid_session() {
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();
    let app = make_app(handler, &mount);

    let response = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::POST)
                .uri("/messages")
                .header("Content-Type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();

    // Without valid sessionId, should return an error
    assert!(!response.status().is_success());
}

// =====================================================================
// create_axum_server factory
// =====================================================================

#[tokio::test]
async fn test_create_axum_server_factory() {
    let server_details = test_server_details();
    let handler = DummyHandler.to_mcp_server_handler();
    let options = AxumServerOptions::default();

    let server = rust_mcp_axum::create_axum_server(server_details, handler, options);

    let info = server.server_info(None).await.unwrap();
    assert!(info.contains("Streamable HTTP"));
}

// =====================================================================
// AxumServerOptions validation
// =====================================================================

#[test]
fn test_axum_server_options_default_valid() {
    let options = AxumServerOptions::default();
    assert!(options.validate().is_ok());
}

#[test]
fn test_axum_server_options_ssl_without_certs_fails() {
    let options = AxumServerOptions {
        enable_ssl: true,
        ..AxumServerOptions::default()
    };
    assert!(options.validate().is_err());
}

#[cfg(not(feature = "ssl"))]
#[tokio::test]
async fn test_axum_start_runtime_rejects_ssl_without_feature() {
    let options = AxumServerOptions {
        enable_ssl: true,
        ssl_cert_path: Some("/tmp/cert.pem".into()),
        ssl_key_path: Some("/tmp/key.pem".into()),
        ..AxumServerOptions::default()
    };
    let server = rust_mcp_axum::create_axum_server(
        test_server_details(),
        DummyHandler.to_mcp_server_handler(),
        options,
    );
    let err = match server.start_runtime().await {
        Ok(_) => panic!("ssl without the ssl feature must not start"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("'ssl' feature"));
}

#[test]
fn test_axum_server_options_custom_endpoints_resolve() {
    let options = AxumServerOptions {
        custom_streamable_http_endpoint: Some("/v2/mcp".into()),
        custom_sse_endpoint: Some("/v2/sse".into()),
        custom_messages_endpoint: Some("/v2/msg".into()),
        ..AxumServerOptions::default()
    };
    assert_eq!(options.streamable_http_endpoint(), "/v2/mcp");
    assert_eq!(options.sse_endpoint(), "/v2/sse");
    assert_eq!(options.sse_messages_endpoint(), "/v2/msg");
}

#[test]
fn test_axum_server_options_base_url() {
    let options = AxumServerOptions {
        host: "0.0.0.0".into(),
        port: 9090,
        ..AxumServerOptions::default()
    };
    assert_eq!(options.base_url(), "http://0.0.0.0:9090");
}

#[test]
fn test_axum_server_options_base_url_ssl() {
    let options = AxumServerOptions {
        host: "api.example.com".into(),
        port: 443,
        enable_ssl: true,
        ..AxumServerOptions::default()
    };
    assert_eq!(options.base_url(), "https://api.example.com:443");
}

#[test]
fn test_axum_server_options_sse_url_methods() {
    let options = AxumServerOptions {
        host: "127.0.0.1".into(),
        port: 8080,
        custom_sse_endpoint: Some("/my-sse".into()),
        custom_messages_endpoint: Some("/my-msgs".into()),
        ..AxumServerOptions::default()
    };
    assert_eq!(options.sse_url(), "http://127.0.0.1:8080/my-sse");
    assert_eq!(options.sse_message_url(), "http://127.0.0.1:8080/my-msgs");
}

#[tokio::test]
async fn test_mcp_routes_without_fallback_preserves_host_fallback() {
    let state = Arc::new(McpAppState::new(
        test_server_details(),
        DummyHandler.to_mcp_server_handler(),
    ));
    let handler = McpHttpHandler::new(None, vec![], None);
    let mount = default_mount();

    let app = Router::new()
        .route("/api/ping", axum::routing::get(|| async { "pong" }))
        .merge(rust_mcp_axum::mcp_routes_without_fallback(
            state, &mount, handler,
        ))
        .fallback(|| async { (StatusCode::NOT_FOUND, "host-404") });

    let ping = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method(Method::GET)
                .uri("/api/ping")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ping.status(), StatusCode::OK);
    let ping_body = ping.collect().await.unwrap().to_bytes();
    assert_eq!(&ping_body[..], b"pong");

    let health = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method(Method::GET)
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);

    let missing = app
        .oneshot(
            axum::http::Request::builder()
                .method(Method::GET)
                .uri("/does-not-exist")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let missing_body = missing.collect().await.unwrap().to_bytes();
    assert_eq!(&missing_body[..], b"host-404");
}
