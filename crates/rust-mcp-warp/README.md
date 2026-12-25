# rust-mcp-warp

Rust MCP server integration for the Warp web framework, built on `rust-mcp-sdk`. Mount a stateless Model Context Protocol (MCP) `2026-07-28` endpoint into an existing Warp application, or run a standalone Warp MCP server over Streamable HTTP.

## Features

- `mcp_filter(...)` for BYO-server integration with existing Warp routes and middleware
- `create_warp_server(...)` for standalone Warp servers
- Stateless MCP `2026-07-28` over Streamable HTTP
- JSON and `text/event-stream` responses
- Health endpoint support
- OAuth authentication support (`auth`)
- Legacy SSE routes (`sse`)
- TLS support (`ssl`)
- Streaming request body limits and UTF-8 validation
- DNS-rebinding protection for the standalone server

Requires `warp 0.4.x`, `http 1.x`, Tokio, and `rust-mcp-sdk 2.x`.

## Install

```toml
[dependencies]
rust-mcp-warp = "0.1"
rust-mcp-sdk = { version = "2", features = ["server-http"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread", "signal"] }
async-trait = "0.1"
```

Default features are `server`, `sse`, and `auth`. `sse` and `auth` are compatibility umbrellas that preserve the full SDK transport/auth behavior; `server-sse`, `server-auth`, and `server-auth-remote` are lean opt-in features for `reqwest`-free server builds. Enable `ssl` for TLS termination in the standalone server. Disable default features when you only need the minimal filter:

```toml
rust-mcp-warp = { version = "0.1", default-features = false }
```

For a standalone server with legacy SSE and local JWT verification without `reqwest`:

```toml
rust-mcp-warp = { version = "0.1", default-features = false, features = ["server", "server-sse", "server-auth"] }
```

## Standalone Warp MCP server

```rust
use rust_mcp_sdk::mcp_server::ServerHandler;
use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
use rust_mcp_sdk::{ServerDetails, ToMcpServerHandler};
use rust_mcp_warp::{create_warp_server, WarpServerOptions};

struct Handler;

#[async_trait::async_trait]
impl ServerHandler for Handler {}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let details = ServerDetails {
        server_info: Implementation {
            name: "warp-mcp-server".into(),
            version: "0.1.0".into(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities::default(),
        instructions: None,
        meta: None,
    };

    let server = create_warp_server(
        details,
        Handler.to_mcp_server_handler(),
        WarpServerOptions::default(),
    );

    server
        .run_with_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}
```

Add tools, resources, and prompts by implementing the relevant `ServerHandler` methods with `rust-mcp-sdk` macros. See the notes server examples below for a complete implementation.

## Add MCP to an existing Warp app (BYO)

Mount `mcp_filter` alongside your existing filters. The filter rejects non-MCP paths before reading the request body, so it can be composed before host routes.

```rust
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler};
use rust_mcp_warp::{mcp_filter, McpMountOptions};
use std::sync::Arc;
use warp::Filter;

let state = Arc::new(McpAppState::new(details, handler));
let http_handler = Arc::new(McpHttpHandler::without_auth(vec![], None));
let mount = McpMountOptions {
    streamable_http_endpoint: "/mcp".into(),
    health_endpoint: Some("/health".into()),
    ..Default::default()
};

let app = existing_routes.or(mcp_filter(state, http_handler, &mount)).unify();
```

Use `warp::Filter::recover` to keep your application's custom 404 response. For non-loopback deployments, add DNS-rebinding protection to `McpHttpHandler` instead of using `without_auth` with no middlewares; see the BYO example.

Use `mcp_filter_with_sse(..., false)` to disable legacy SSE routes when the `sse` feature is compiled in.

### Custom paths and limits

```rust
let mount = McpMountOptions {
    streamable_http_endpoint: "/api/mcp".into(),
    health_endpoint: Some("/health".into()),
    max_request_body_size: 1024 * 1024,
    ..Default::default()
};
```

Change the server address with `WarpServerOptions { host, port, ..Default::default() }`. The standalone helper reads no environment variables by itself.

## Authentication

With the `auth` feature enabled, pass an `AuthProvider` through `McpHttpHandler` or `WarpServerOptions.auth`. The filter mounts the provider's auth endpoints and the server wrapper installs `AuthMiddleware`.

```rust
let handler = McpHttpHandler::new(
    Some(auth_provider.clone()),
    vec![Arc::new(AuthMiddleware::new(auth_provider))],
    None,
);
let mcp = mcp_filter(state, Arc::new(handler), &McpMountOptions::default());
```

## TLS

Enable the `ssl` feature for HTTPS in the standalone server:

```toml
rust-mcp-warp = { version = "0.1", features = ["ssl"] }
```

```rust
let server = create_warp_server(
    details,
    handler,
    WarpServerOptions {
        enable_ssl: true,
        ssl_cert_path: Some("cert.pem".into()),
        ssl_key_path: Some("key.pem".into()),
        ..Default::default()
    },
);
```

For BYO applications, terminate TLS at your existing server or reverse proxy.

## Legacy SSE

The `sse` feature mounts `GET /sse` and `POST /messages` alongside stateless Streamable HTTP. Disable it with `default-features = false` or by calling `mcp_filter_with_sse(..., false)`.

## Calling the MCP endpoint

MCP `2026-07-28` is stateless: there is no `initialize` handshake or session ID. Send `POST /mcp` with the required headers and `_meta`:

```bash
curl -s http://127.0.0.1:8080/mcp \
  -H 'Accept: application/json, text/event-stream' \
  -H 'Content-Type: application/json' \
  -H 'Mcp-Method: server/discover' \
  -d '{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}'
```

For targeted calls such as `tools/call`, `resources/read`, and `prompts/get`, also send `Mcp-Name` with the tool name, prompt name, or resource URI.

Connect an MCP client that supports stateless MCP `2026-07-28` to `http://127.0.0.1:8080/mcp` using Streamable HTTP. `GET`, `DELETE`, and other methods on `/mcp` return the SDK's method-not-allowed response.

## Behavior and limits

- Stateless Streamable HTTP is always mounted. Legacy SSE routes are available through the `sse` feature and can be disabled with `mcp_filter_with_sse(..., false)`.
- `mcp_filter` handles `/mcp`, the optional `/health` endpoint, configured auth endpoints, and optional SSE routes.
- `McpMountOptions::max_request_body_size` is rejected before reading when `Content-Length` exceeds the limit, and enforced incrementally while streaming the body otherwise.
- Built-in OAuth endpoints and TLS are available through the `auth` and `ssl` features.
- Warp `0.4.x` is required; a future Warp major version needs a matching adapter release.

## Examples

Full notes server examples with tools, resources, subscriptions, prompts, shared state, and smoke tests:

```sh
cargo run -p rust-mcp-warp --example warp-mcp-hello-world
cargo run -p rust-mcp-warp --example warp-mcp-standalone
cargo run -p rust-mcp-warp --example warp-mcp-byo
```

- [`examples/warp-mcp-standalone`](./examples/warp-mcp-standalone/README.md)
- [`examples/warp-mcp-byo`](./examples/warp-mcp-byo/README.md)
