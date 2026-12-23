# rust-mcp-rocket

Rocket integration for `rust-mcp-sdk`. Mount a stateless Model Context Protocol (MCP) `2026-07-28` endpoint into an existing Rocket application, or run a standalone Rocket MCP server over Streamable HTTP.

## Features

- `mcp_routes(...)` for BYO integration alongside existing Rocket routes
- `create_rocket_server(...)` for standalone Rocket servers
- Stateless MCP `2026-07-28` over Streamable HTTP
- JSON and `text/event-stream` responses
- Health endpoint support
- OAuth authentication support (`auth`)
- Legacy SSE routes (`sse`)
- TLS support through Rocket (`ssl`)
- Streaming request body limits and UTF-8 validation
- DNS-rebinding protection for the standalone server

Requires `rocket 0.5.x`, `http 1.x`, Tokio, and `rust-mcp-sdk 2.x`.

## Install

```toml
[dependencies]
rust-mcp-rocket = "0.1"
rust-mcp-sdk = { version = "2", features = ["server-http"] }
rocket = "0.5"
```

Default features are `sse` and `auth`. `sse` and `auth` are compatibility umbrellas that preserve the full SDK transport/auth behavior; `server-sse`, `server-auth`, and `server-auth-remote` are lean opt-in features for `reqwest`-free server builds. Enable `ssl` for Rocket TLS support. Disable defaults when you only need the minimal route builder:

```toml
rust-mcp-rocket = { version = "0.1", default-features = false }
```

For a server with legacy SSE and local JWT verification without `reqwest`:

```toml
rust-mcp-rocket = { version = "0.1", default-features = false, features = ["server-sse", "server-auth"] }
```

## Standalone Rocket MCP server

```rust
use rust_mcp_sdk::mcp_server::ServerHandler;
use rust_mcp_sdk::schema::{Implementation, ServerCapabilities};
use rust_mcp_sdk::{ServerDetails, ToMcpServerHandler};
use rust_mcp_rocket::{create_rocket_server, RocketServerOptions};

struct Handler;

#[async_trait::async_trait]
impl ServerHandler for Handler {}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let details = ServerDetails {
        server_info: Implementation {
            name: "rocket-mcp-server".into(),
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

    let server = create_rocket_server(
        details,
        Handler.to_mcp_server_handler(),
        RocketServerOptions::default(),
    );

    server
        .run_with_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
```

## Add MCP to an existing Rocket app (BYO)

```rust
use rust_mcp_rocket::{mcp_routes, McpMountOptions};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler};
use std::sync::Arc;

let state = Arc::new(McpAppState::new(details, handler));
let http_handler = Arc::new(McpHttpHandler::without_auth(vec![], None));
let mount = McpMountOptions {
    streamable_http_endpoint: "/mcp".into(),
    health_endpoint: Some("/health".into()),
    ..Default::default()
};

let mut routes = mcp_routes(state, http_handler, &mount);
routes.extend(rocket::routes![/* your routes */]);

let app = rocket::build().mount("/", routes);
```

Use `mcp_routes_with_sse(..., false)` to disable legacy SSE routes when the `sse` feature is compiled in. The route builder does not install a Rocket catcher, so your application keeps its own 404 handling.

## Authentication

With the `auth` feature enabled, pass an `AuthProvider` through `McpHttpHandler` or `RocketServerOptions.auth`. The routes mount the provider's auth endpoints and the server wrapper installs `AuthMiddleware`.

## TLS

Enable the `ssl` feature and configure certificate paths:

```toml
rust-mcp-rocket = { version = "0.1", features = ["ssl"] }
```

```rust
let server = create_rocket_server(
    details,
    handler,
    RocketServerOptions {
        enable_ssl: true,
        ssl_cert_path: Some("cert.pem".into()),
        ssl_key_path: Some("key.pem".into()),
        ..Default::default()
    },
);
```

## Calling the MCP endpoint

MCP `2026-07-28` is stateless. Send `POST /mcp` with the required headers and `_meta`:

```bash
curl -s http://127.0.0.1:8080/mcp \
  -H 'Accept: application/json, text/event-stream' \
  -H 'Content-Type: application/json' \
  -H 'Mcp-Method: server/discover' \
  -d '{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}'
```

For targeted calls such as `tools/call`, `resources/read`, and `prompts/get`, also send `Mcp-Name` with the tool name, prompt name, or resource URI.

## Behavior and limits

- Stateless Streamable HTTP is always mounted. Legacy SSE routes are available through the `sse` feature and can be disabled with `mcp_routes_with_sse(..., false)`.
- `mcp_routes` handles `/mcp`, the optional `/health` endpoint, configured auth endpoints, and optional SSE routes.
- `McpMountOptions::max_request_body_size` is rejected before reading when `Content-Length` exceeds the limit, and enforced incrementally while reading the body otherwise.
- Built-in OAuth endpoints and TLS are available through the `auth` and `ssl` features.
- Rocket `0.5.x` is required; a future Rocket major version needs a matching adapter release.

## Examples

```sh
cargo run -p rust-mcp-rocket --example rocket-mcp-hello-world
cargo run -p rust-mcp-rocket --example rocket-mcp-standalone
cargo run -p rust-mcp-rocket --example rocket-mcp-byo
```

- [`examples/rocket-mcp-standalone`](./examples/rocket-mcp-standalone/README.md)
- [`examples/rocket-mcp-byo`](./examples/rocket-mcp-byo/README.md)
