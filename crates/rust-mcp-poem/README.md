# rust-mcp-poem

Poem integration for `rust-mcp-sdk`. Mount a stateless Model Context Protocol (MCP) `2026-07-28` endpoint into an existing Poem application, or run a standalone Poem server.

Poem also provides the native `poem-mcpserver` crate. `rust-mcp-poem` is an alternative for applications using `rust-mcp-sdk` and its shared adapter, authentication, health-check, and operational features.

## Features

- `mcp_route(...)` / `mcp_route_with_sse(...)` for BYO integration
- `create_poem_server(...)` for standalone Poem servers
- Auth (`auth`), legacy SSE (`sse`), and TLS (`ssl`) features
- JSON and `text/event-stream` responses
- Health endpoint, DNS-rebinding protection, streaming body limits, UTF-8 validation
- Graceful shutdown closing active MCP listen streams

Requires `poem 3.x`, `http 1.x`, Tokio, and `rust-mcp-sdk 2.x`. Default features are `sse` and `auth` (compatibility umbrellas); `server-sse`, `server-auth`, and `server-auth-remote` are lean opt-in features for `reqwest`-free server builds. Enable `ssl` for TLS.

## Install

```toml
[dependencies]
rust-mcp-poem = "0.1"
rust-mcp-sdk = { version = "2", features = ["server-http"] }
poem = "3"
```

## BYO server

```rust
use rust_mcp_poem::{mcp_route, McpMountOptions};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler};
use std::sync::Arc;

let state = Arc::new(McpAppState::new(details, handler));
let http_handler = Arc::new(McpHttpHandler::without_auth(vec![], None));
let mount = McpMountOptions {
    health_endpoint: Some("/health".into()),
    ..Default::default()
};

let app = poem::Route::new()
    .nest("/", mcp_route(state, http_handler, &mount));
```

The route builder adds only MCP routes; your Poem routes, middleware, and 404 handling remain under your control.

## Standalone server

```rust
use rust_mcp_poem::{create_poem_server, PoemServerOptions};

let server = create_poem_server(details, handler, PoemServerOptions::default());
server.run().await?;
```

Use `run_with_shutdown` for graceful shutdown. Configure `auth` with `PoemServerOptions.auth`, legacy SSE with `sse_support`, and TLS with `enable_ssl`, `ssl_cert_path`, and `ssl_key_path`.

## Examples

```sh
cargo run -p rust-mcp-poem --example poem-mcp-hello-world
cargo run -p rust-mcp-poem --example poem-mcp-standalone
cargo run -p rust-mcp-poem --example poem-mcp-byo
```

- [`examples/poem-mcp-standalone`](./examples/poem-mcp-standalone/README.md)
- [`examples/poem-mcp-byo`](./examples/poem-mcp-byo/README.md)

## Calling the endpoint

MCP `2026-07-28` is stateless. Send `POST /mcp` with `Accept: application/json, text/event-stream`, `Content-Type: application/json`, `Mcp-Method`, and the required `params._meta`. Add `Mcp-Name` for targeted tool, resource, or prompt calls.

## Compatibility

Targets `poem 3.x` and `http 1.x`. A future Poem major requires a matching adapter release.
