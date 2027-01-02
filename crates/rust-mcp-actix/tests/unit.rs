use rust_mcp_sdk::mcp_http::McpMountOptions;

#[test]
fn test_mount_options_default() {
    let mount = McpMountOptions::default();
    assert_eq!(mount.streamable_http_endpoint, "/mcp");
    assert_eq!(mount.sse_endpoint, "/sse");
    assert_eq!(mount.sse_messages_endpoint, "/messages");
    assert!(mount.health_endpoint.is_none());
    assert_eq!(mount.max_request_body_size, 4 * 1024 * 1024);
}

#[test]
fn test_mount_options_custom() {
    let mount = McpMountOptions {
        streamable_http_endpoint: "/api/mcp".into(),
        sse_endpoint: "/api/sse".into(),
        sse_messages_endpoint: "/api/messages".into(),
        health_endpoint: Some("/api/health".into()),
        max_request_body_size: 2048,
    };
    assert_eq!(mount.streamable_http_endpoint, "/api/mcp");
    assert_eq!(mount.sse_endpoint, "/api/sse");
    assert_eq!(mount.sse_messages_endpoint, "/api/messages");
    assert_eq!(mount.health_endpoint, Some("/api/health".into()));
    assert_eq!(mount.max_request_body_size, 2048);
}

#[test]
fn test_create_actix_server_returns_server() {
    use rust_mcp_sdk::mcp_server::ServerHandler;
    use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
    use rust_mcp_sdk::{ServerDetails, ToMcpServerHandler};

    #[derive(Default)]
    struct DummyHandler;
    impl ServerHandler for DummyHandler {}

    let details = ServerDetails {
        server_info: Implementation {
            name: "test".into(),
            version: "0.1.0".into(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities::default(),
        meta: None,
        instructions: None,
    };

    let handler = DummyHandler.to_mcp_server_handler();
    let options = rust_mcp_actix::ActixServerOptions::default();

    let server = rust_mcp_actix::create_actix_server(details, handler, options);
    assert!(server.server_info(None).is_ok());
}

#[test]
fn test_actix_server_options_default_valid() {
    let options = rust_mcp_actix::ActixServerOptions::default();
    assert!(options.validate().is_ok());
}

#[cfg(not(feature = "ssl"))]
#[test]
fn test_actix_server_options_ssl_without_feature_fails() {
    let options = rust_mcp_actix::ActixServerOptions {
        enable_ssl: true,
        ssl_cert_path: Some("/tmp/cert.pem".into()),
        ssl_key_path: Some("/tmp/key.pem".into()),
        ..Default::default()
    };
    let err = options.validate().unwrap_err();
    assert!(err.contains("'ssl' feature"));
    assert!(options.resolve_server_address().is_err());
}

#[cfg(not(feature = "ssl"))]
#[tokio::test]
async fn test_actix_start_runtime_rejects_ssl_without_feature() {
    use rust_mcp_sdk::mcp_server::ServerHandler;
    use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
    use rust_mcp_sdk::{ServerDetails, ToMcpServerHandler};

    #[derive(Default)]
    struct DummyHandler;
    impl ServerHandler for DummyHandler {}

    let details = ServerDetails {
        server_info: Implementation {
            name: "test".into(),
            version: "0.1.0".into(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities::default(),
        meta: None,
        instructions: None,
    };
    let options = rust_mcp_actix::ActixServerOptions {
        port: 0,
        enable_ssl: true,
        ssl_cert_path: Some("/tmp/cert.pem".into()),
        ssl_key_path: Some("/tmp/key.pem".into()),
        ..Default::default()
    };
    let server =
        rust_mcp_actix::create_actix_server(details, DummyHandler.to_mcp_server_handler(), options);
    let err = match server.start_runtime().await {
        Ok(_) => panic!("ssl without the ssl feature must not start"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("'ssl' feature"));
}

#[test]
fn test_actix_server_options_resolve_address() {
    let options = rust_mcp_actix::ActixServerOptions::default();
    let addr = options.resolve_server_address();
    assert!(addr.is_ok());
}

#[test]
fn test_actix_server_options_base_url_strips_scheme_prefix() {
    let options = rust_mcp_actix::ActixServerOptions {
        host: "http://127.0.0.1".into(),
        port: 8081,
        ..Default::default()
    };
    assert_eq!(options.base_url(), "http://127.0.0.1:8081");
    assert!(options.resolve_server_address().is_ok());

    let options = rust_mcp_actix::ActixServerOptions {
        host: "HTTPS://api.example.com".into(),
        port: 443,
        enable_ssl: true,
        ..Default::default()
    };
    assert_eq!(options.base_url(), "https://api.example.com:443");
}

#[test]
fn test_actix_server_options_custom_endpoints() {
    let options = rust_mcp_actix::ActixServerOptions {
        custom_streamable_http_endpoint: Some("/v2/mcp".into()),
        custom_sse_endpoint: Some("/v2/sse".into()),
        custom_messages_endpoint: Some("/v2/msg".into()),
        ..Default::default()
    };
    assert_eq!(options.streamable_http_endpoint(), "/v2/mcp");
    assert_eq!(options.sse_endpoint(), "/v2/sse");
    assert_eq!(options.sse_messages_endpoint(), "/v2/msg");
}

#[test]
fn test_resolve_mount_options_default() {
    let options = rust_mcp_actix::ActixServerOptions::default();
    let mount = options.resolve_mount_options();
    assert_eq!(mount.streamable_http_endpoint, "/mcp");
    assert_eq!(mount.sse_endpoint, "/sse");
    assert_eq!(mount.sse_messages_endpoint, "/messages");
    assert!(mount.health_endpoint.is_none());
    assert_eq!(mount.max_request_body_size, 4 * 1024 * 1024);
}

#[test]
fn test_resolve_mount_options_custom_body_limit() {
    let options = rust_mcp_actix::ActixServerOptions {
        custom_streamable_http_endpoint: Some("/v2/mcp".into()),
        max_request_body_size: Some(4096),
        ..Default::default()
    };
    let mount = options.resolve_mount_options();
    assert_eq!(mount.max_request_body_size, 4096);
}
