#![cfg(feature = "ssl")]

use poem::http::StatusCode;
use rust_mcp_poem::{create_poem_server, McpMountOptions, PoemServerOptions};
use rust_mcp_sdk::mcp_server::ServerHandler;
use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
use rust_mcp_sdk::{ServerDetails, ToMcpServerHandler};
use std::process::Command;
use std::time::Duration;

struct TestHandler;
impl ServerHandler for TestHandler {}

fn server_details() -> ServerDetails {
    ServerDetails {
        server_info: Implementation {
            name: "poem-tls-test".into(),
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

#[tokio::test]
async fn tls_server_accepts_https_health_request() {
    let dir = std::env::temp_dir().join(format!(
        "rust-mcp-poem-tls-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let cert = dir.join("cert.pem");
    let key = dir.join("key.pem");
    let status = Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-keyout",
            key.to_str().unwrap(),
            "-out",
            cert.to_str().unwrap(),
            "-days",
            "1",
            "-nodes",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
        ])
        .status()
        .expect("openssl must be installed");
    assert!(status.success(), "openssl cert generation failed");

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let server = create_poem_server(
        server_details(),
        TestHandler.to_mcp_server_handler(),
        PoemServerOptions {
            host: "127.0.0.1".into(),
            port,
            mount_options: McpMountOptions {
                health_endpoint: Some("/health".into()),
                ..Default::default()
            },
            sse_support: false,
            enable_ssl: true,
            ssl_cert_path: Some(cert.to_string_lossy().into_owned()),
            ssl_key_path: Some(key.to_string_lossy().into_owned()),
            ..Default::default()
        },
    );
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        server
            .run_with_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .unwrap();
    let url = format!("https://127.0.0.1:{port}/health");
    let mut last_error = None;
    let mut ready = false;
    for _ in 0..100 {
        match client.get(&url).send().await {
            Ok(response) if response.status() == StatusCode::OK => {
                ready = true;
                break;
            }
            Ok(response) => last_error = Some(format!("status {}", response.status())),
            Err(error) => last_error = Some(error.to_string()),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = shutdown_tx.send(());
    let result = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("shutdown timeout")
        .expect("server task");
    let _ = std::fs::remove_dir_all(&dir);
    result.expect("TLS server run failed");
    assert!(
        ready,
        "TLS server never served health endpoint: {last_error:?}"
    );
}
