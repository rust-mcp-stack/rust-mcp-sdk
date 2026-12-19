---
name: build-mcp-server
description: Use when building a minimal rust-mcp-sdk 2.x MCP server from scratch. Covers project setup, defining a tool with mcp_tool, implementing ServerHandler, running over stdio, and testing.
---

# Build an MCP server (rust-mcp-sdk 2.x)

## 1. Create project

```bash
cargo new hello-mcp && cd hello-mcp
```

`Cargo.toml`:

```toml
[package]
name = "hello-mcp"
version = "0.1.0"
edition = "2021"

[dependencies]
rust-mcp-sdk = "2.0.0"
async-trait = "0.1"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

## 2. Define a tool and handler

Use `#[macros::mcp_tool]` with a struct deriving `Deserialize`, `Serialize`, and `macros::JsonSchema`. Implement `ServerHandler::handle_list_tools_request` to advertise `SayHelloTool::tool()`, and `handle_call_tool_request` to return `ServerResult::from(CallToolResult::text_content(...))` or `CallToolError::unknown_tool(name)`.

Key v2 differences:
- Use `ServerDetails` (no protocol version field; no initialize handshake).
- Handlers receive `context: &RequestContext`.
- `ListToolsResult` includes cache fields (`cache_scope`, `result_type`, `ttl_ms`).

## 3. Run over stdio

```rust
let transport = StdioTransport::new(TransportOptions::default())?;
let server = server_runtime::create_server(McpServerOptions {
    server_details,
    transport,
    handler: HelloHandler {}.to_mcp_server_handler(),
    message_observer: None,
});
server.start().await
```

## 4. Verify

```bash
cargo build
npx -y @modelcontextprotocol/inspector@latest ./target/release/hello-mcp
```

For a complete runnable project, use `scaffold_project({ recipe_id: "stdio-server", name: "hello-mcp" })`.
