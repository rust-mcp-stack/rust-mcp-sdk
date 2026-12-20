# Actix Web BYO-Server MCP Task Board

Reference example showing how an **existing Actix Web application** adds MCP (`rust-mcp-sdk` **2.x**, stateless **MCP 2026-07-28**) while keeping ownership of its server, routes, middleware, shared state, and 404 handler.

## What is existing app vs MCP layer

- **Existing application:** `src/store.rs` (`Arc<TaskStore>`), `src/web.rs` (`GET /api/tasks`, `GET /api/tasks/{id}`, custom 404 handler), and `HttpServer` lifecycle in `src/main.rs`.
- **MCP layer:** `src/mcp.rs` (`TaskBoardHandler`) and `McpLayer` in `src/lib.rs`, mounted with `rust_mcp_actix::mcp_configure(...)`.

Using `mcp_configure` instead of `mcp_scope` avoids wrapping routes in `web::scope("")` or installing a catch-all `default_service`, so MCP routes can be registered in any order without overriding the host app's 404 handler or upload limits.

## Run

```bash
HOST=127.0.0.1 PORT=8080 cargo run -p rust-mcp-actix --example mcp-task-server-byo
```

Endpoints:
- `GET http://127.0.0.1:8080/api/tasks` — ordinary HTTP API
- `GET http://127.0.0.1:8080/api/tasks/{id}` — single task JSON
- `POST http://127.0.0.1:8080/mcp` — stateless Streamable HTTP (`GET` and `DELETE` return `405 Method Not Allowed`)
- `GET http://127.0.0.1:8080/health` — JSON health check

## MCP 2026-07-28 Quick Verification (`curl`)

MCP `2026-07-28` is stateless (no `initialize` handshake and no session ID header):

```bash
curl -s http://127.0.0.1:8080/mcp \
  -H 'Accept: application/json, text/event-stream' \
  -H 'Content-Type: application/json' \
  -H 'Mcp-Method: server/discover' \
  -d '{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}'
```

For `tools/call`, `resources/read`, and `prompts/get`, also pass `Mcp-Name: <name or uri>`.

> **Inspector note:** Use an MCP Inspector release that supports stateless MCP `2026-07-28` (without `initialize`). Otherwise verify with the `curl` snippet above or `tests/smoke.rs`.

## Test

```bash
cargo test -p rust-mcp-actix --example mcp-task-server-byo
```

## Security note (DNS rebinding)

Unlike `create_actix_server`, raw `McpHttpHandler::without_auth(...)` / `McpHttpHandler::new(...)` does **not** install `DnsRebindProtector` automatically. `McpLayer::new` explicitly wires `resolve_dns_middleware(...)` into `McpHttpHandler`. If you bind to `0.0.0.0` or `::`, configure explicit `DnsRebindingOptions::allowed_hosts`.
