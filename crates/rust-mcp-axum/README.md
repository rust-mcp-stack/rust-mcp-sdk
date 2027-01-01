# rust-mcp-axum

[![crates.io](https://img.shields.io/crates/v/rust-mcp-axum?style=for-the-badge&logo=rust&color=FE965D)](https://crates.io/crates/rust-mcp-axum)
[![docs.rs](https://img.shields.io/badge/docs.rs-rust_mcp_axum-0ECDAB?style=for-the-badge&logo=docs.rs)](https://docs.rs/rust-mcp-axum)
[![guides](https://img.shields.io/badge/docs-guides_&_tutorials-0286BA?style=for-the-badge)](https://rust-mcp-stack.github.io/rust-mcp-sdk/)

Axum HTTP server integration for [rust-mcp-sdk](https://github.com/rust-mcp-stack/rust-mcp-sdk).

Provides a lightweight, production-ready Axum-based HTTP layer for MCP servers supporting **Streamable HTTP** and **SSE** transports. It is the recommended choice when you want to build a new Axum-only service or embed MCP into an existing Axum application.

> **Prefer Actix-web?** See [`rust-mcp-actix`](https://crates.io/crates/rust-mcp-actix) for an equivalent integration built on Actix-web. Both crates expose the same feature set and follow the same usage patterns.


---

## Features

- **Turnkey server** — `create_axum_server().start().await`
- **BYO-server** — `mcp_routes()` + `McpMountOptions` to mount MCP endpoints on any existing Axum router
- **Streamable HTTP** + **SSE** transports (SSE enabled by default for backward compatibility)
- **Stateless MCP 2026-07-28** — no `initialize` handshake and no session headers; the `/mcp` endpoint is POST-only (GET and DELETE return `405 Method Not Allowed`)
- **Multi-client concurrency**
- **OAuth authentication** via `AuthProvider`
- **DNS rebinding protection** (enabled by default)
- **HTTP health check** endpoint (optional)
- **TLS/SSL** support (via `ssl` cargo feature)
- **Custom session ID generators**
- **Message observer** hook for telemetry & monitoring

---

## Quick Start

Add to your `Cargo.toml`:

```toml
[dependencies]
rust-mcp-sdk = "2.0.0"
rust-mcp-axum = "2.0.0"
tokio = { version = "1", features = ["full"] }
async-trait = "0.1"
```

### Turnkey Server

```rust
use async_trait::async_trait;
use rust_mcp_axum::{create_axum_server, AxumServerOptions};
use rust_mcp_sdk::{
    error::SdkResult,
    mcp_server::{ServerHandler, ToMcpServerHandler},
    schema::*,
    McpServer, RequestContext, ServerDetails,
};

/// A minimal MCP handler
#[derive(Default)]
struct HelloHandler;

#[async_trait]
impl ServerHandler for HelloHandler {
    async fn handle_list_tools_request(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: std::sync::Arc<dyn McpServer>,
    ) -> std::result::Result<ListToolsResult, RpcError> {
        Ok(ListToolsResult {
            tools: vec![],
            meta: None,
            next_cursor: None,
            cache_scope: ListToolsResultCacheScope::Private,
            result_type: ResultType::COMPLETE.to_string(),
            ttl_ms: 0,
        })
    }
}

#[tokio::main]
async fn main() -> SdkResult<()> {
    // Server identity & capabilities — no initialize handshake in 2026-07-28
    let server_details = ServerDetails {
        server_info: Implementation {
            name: "Hello World MCP Server (Axum)".into(),
            version: "0.1.0".into(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities {
            tools: Some(ServerCapabilitiesTools { list_changed: None }),
            ..Default::default()
        },
        meta: None,
        instructions: None,
    };

    let server = create_axum_server(
        server_details,
        HelloHandler.to_mcp_server_handler(),
        AxumServerOptions {
            host: "127.0.0.1".into(),
            health_endpoint: Some("/health".into()), // optional health check
            ..Default::default()
        },
    );

    server.start().await?;
    Ok(())
}
```

Once running, the server exposes:
- **Streamable HTTP** at `http://127.0.0.1:8080/mcp` (POST only — the protocol is stateless)
- **SSE** at `http://127.0.0.1:8080/sse` (for backward-compatible clients)

Test with [MCP Inspector](https://github.com/modelcontextprotocol/inspector):
```bash
npx -y @modelcontextprotocol/inspector@latest
# Then open: http://localhost:6274/?transport=streamable-http&serverUrl=http://localhost:8080/mcp
```

---

## BYO-server (Mount on an Existing Axum Router)

Use `mcp_routes()` with `McpMountOptions` to add MCP endpoints to any existing Axum application without giving up control of the server lifecycle:

```rust
use axum::{routing::get, Router};
use rust_mcp_axum::{mcp_routes, McpMountOptions};
use rust_mcp_sdk::{
    id_generator::{FastIdGenerator, UuidGenerator},
    mcp_http::{McpAppState, McpHttpHandler, DEFAULT_MAX_LISTEN_STREAMS},
    mcp_server::ServerHandler,
    schema::{Implementation, ServerCapabilities, ServerCapabilitiesTools},
    ServerDetails, ToMcpServerHandler,
};
use std::sync::Arc;

// Implement your handler ...
struct HelloHandler;
#[async_trait::async_trait]
impl ServerHandler for HelloHandler {}

// Build the shared MCP application state
let state = Arc::new(McpAppState {
    id_generator: Arc::new(UuidGenerator {}),
    stream_id_gen: Arc::new(FastIdGenerator::new(Some("s_"))),
    server_details: Arc::new(ServerDetails { /* ... */ }),
    handler: HelloHandler.to_mcp_server_handler(),
    ping_interval: std::time::Duration::from_secs(12),
    transport_options: Default::default(),
    enable_json_response: false,
    message_observer: None,
    extensions: Arc::new(tokio::sync::RwLock::new(None)),
    active_listen_streams: Arc::new(tokio::sync::Mutex::new(Vec::new())),
    max_listen_streams: DEFAULT_MAX_LISTEN_STREAMS,
    listen_hub: Default::default(),
});

// Create the HTTP handler (auth, middlewares, health)
let http_handler = McpHttpHandler::new(None, vec![], None);

// Define MCP endpoint mount paths
let mount = McpMountOptions {
    streamable_http_endpoint: "/mcp".into(),
    sse_endpoint: "/sse".into(),
    sse_messages_endpoint: "/messages".into(),
    health_endpoint: Some("/health".into()),
    ..Default::default()
};

// Merge MCP routes into the existing Axum router
let app = Router::new()
    .route("/api/custom", get(my_custom_handler))
    .merge(mcp_routes(state, &mount, http_handler));

// Bind and serve as usual
axum_server::bind("127.0.0.1:8080".parse()?)
    .serve(app.into_make_service())
    .await?;
```

👉 See the full working example: [`examples/axum-mcp-byo/`](examples/axum-mcp-byo/README.md)

---

## `AxumServerOptions` Reference

All fields have sensible defaults. Use `..Default::default()` for any fields you don't need.

| Field | Type | Default | Description |
|---|---|---|---|
| `host` | `String` | `"127.0.0.1"` | Bind address |
| `port` | `u16` | `8080` | TCP port |
| `sse_support` | `bool` | `true` | Enable SSE transport for backward compat |
| `session_id_generator` | `Option<Arc<dyn IdGenerator<SessionId>>>` | `None` (UUID) | Custom ID generation strategy |
| `auth` | `Option<Arc<dyn AuthProvider>>` | `None` | OAuth authentication provider |
| `health_endpoint` | `Option<String>` | `None` (disabled) | Path for health check, e.g. `"/health"` |
| `health_handler` | `Option<Arc<dyn HealthHandler>>` | `None` (200 OK) | Custom health response handler |
| `message_observer` | `Option<Arc<dyn McpObserver<...>>>` | `None` | Telemetry / monitoring hook |
| `dns_rebinding` | `DnsRebindingOptions` | enabled | DNS rebinding protection config |
| `ping_interval` | `Duration` | 12 seconds | Interval between automatic client pings (disconnect detection) |
| `enable_json_response` | `Option<bool>` | `false` | Return JSON instead of SSE stream |
| `max_request_body_size` | `Option<usize>` | 4 MiB | Maximum request body size |
| `max_listen_streams` | `usize` | `1024` | Max concurrently-open `subscriptions/listen` streams |
| `enable_ssl` | `bool` | `false` | Enable TLS (requires `ssl` feature) |
| `ssl_cert_path` | `Option<String>` | `None` | Path to PEM certificate file |
| `ssl_key_path` | `Option<String>` | `None` | Path to PEM private key file |
| `custom_streamable_http_endpoint` | `Option<String>` | `None` (`/mcp`) | Override Streamable HTTP path |
| `custom_sse_endpoint` | `Option<String>` | `None` (`/sse`) | Override SSE path |
| `custom_messages_endpoint` | `Option<String>` | `None` (`/messages`) | Override SSE messages path |
| `transport_options` | `Arc<TransportOptions>` | default | Shared transport config |

### Full Example with Common Options

```rust
use rust_mcp_axum::{create_axum_server, AxumServerOptions};
use std::sync::Arc;

let server = create_axum_server(
    server_details,
    handler.to_mcp_server_handler(),
    AxumServerOptions {
        host: "127.0.0.1".to_string(),
        port: 8080,
        auth: Some(Arc::new(my_auth_provider)),                     // OAuth
        health_endpoint: Some("/health".into()),                    // health check
        sse_support: false,                                         // disable SSE if not needed
        enable_json_response: Some(true),                           // JSON responses instead of SSE streams
        max_request_body_size: Some(1024 * 1024),                   // 1 MiB request body limit
        custom_streamable_http_endpoint: Some("/api/mcp".into()),   // custom mount path
        ..Default::default()
    },
);
server.start().await?;
```

---

## Framework compatibility

`rust-mcp-axum` targets `axum 0.8.x` and `http 1.x`; Cargo unifies compatible 0.8 releases. An application on another axum minor line cannot merge this crate's `Router` directly. Use a release of this adapter built for that axum line, or call the framework-agnostic SDK HTTP handler through a small custom bridge.

## Cargo Features

| Feature | Description |
|---|---|
| `sse` *(default)* | Backward-compatible umbrella: mounts legacy SSE endpoints and enables SDK `sse` (includes client SSE/reqwest). |
| `auth` *(default)* | Backward-compatible umbrella: enables SDK `auth` (server + client OAuth, includes `reqwest`). |
| `server-sse` | Lean server-only SSE routes via SDK `server-sse` (no `reqwest`). |
| `server-auth` | Server-side OAuth/JWT support via SDK `server-auth` (no `reqwest`). |
| `server-auth-remote` | `server-auth` plus SDK remote metadata/JWKS fetch helpers (adds `reqwest`). |
| `ssl` | Enables TLS/SSL via `axum-server` + `rustls`. Requires `ssl_cert_path` and `ssl_key_path` in options. |
| `tls-no-provider` | TLS support without installing a crypto provider (use if you already have one). |

<!-- x-release-please-start-version -->
```toml
# With TLS/SSL
rust-mcp-axum = { version = "2.3.0", features = ["ssl"] }
```
<!-- x-release-please-end -->

For a lightweight stateless-only server without OAuth/SSE dependencies, disable defaults and build `McpHttpHandler` with `without_auth`:

```toml
rust-mcp-axum = { version = "2.1.0", default-features = false }
```

For an HTTP server with legacy SSE and local JWT verification but no `reqwest`:

```toml
rust-mcp-axum = { version = "2.1.0", default-features = false, features = ["server-sse", "server-auth"] }
```

---

## Security Considerations

When using Streamable HTTP transport, follow these best practices:

- **DNS rebinding protection** is enabled by default. If `allowed_hosts` is not set, it is auto-derived from `host:port`. For wildcard binds (`0.0.0.0`, `::`), explicitly configure `allowed_hosts` in `DnsRebindingOptions`.
- In local development, bind only to `127.0.0.1` rather than `0.0.0.0`.
- Use TLS/HTTPS for any production or internet-facing deployment (enable the `ssl` feature).

---

## Examples

| Example | Description |
|---|---|
| [`axum-mcp-hello-world.rs`](examples/axum-mcp-hello-world.rs) | Minimal turnkey Axum MCP server with a `say_hello` tool |
| [`axum-mcp-standalone/`](examples/axum-mcp-standalone/README.md) | Notes MCP server with tools, resources, subscriptions, prompts, and completions |
| [`axum-mcp-byo/`](examples/axum-mcp-byo/README.md) | Mount the notes MCP server on an existing Axum router via `mcp_routes_without_fallback()` |

Run them with:
```bash
cargo run -p rust-mcp-axum --example axum-mcp-hello-world
cargo run -p rust-mcp-axum --example axum-mcp-standalone
cargo run -p rust-mcp-axum --example axum-mcp-byo
```

Also see the SDK-level examples in [`crates/rust-mcp-sdk/examples/`](../rust-mcp-sdk/examples/).

---

<img align="top" src="assets/rust-mcp-stack-icon.png" width="24" style="border-radius:0.2rem;"> Part of the [rust-mcp-sdk](https://github.com/rust-mcp-stack/rust-mcp-sdk) ecosystem — a high-performance, asynchronous toolkit for building MCP servers and clients in Rust.
