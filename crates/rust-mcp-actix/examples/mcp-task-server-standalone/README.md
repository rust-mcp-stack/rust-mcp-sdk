# Actix Web Standalone MCP Task Board

Standalone ("from scratch") reference server using `rust-mcp-actix` (`create_actix_server`) and `rust-mcp-sdk` **2.x** (stateless **MCP 2026-07-28**).

## Run

```bash
HOST=127.0.0.1 PORT=8080 cargo run -p rust-mcp-actix --example mcp-task-server-standalone
```

Endpoints:
- `POST http://127.0.0.1:8080/mcp` — stateless Streamable HTTP (`GET` and `DELETE` return `405 Method Not Allowed`)
- `GET http://127.0.0.1:8080/health` — JSON health check

## MCP 2026-07-28 Quick Verification (`curl`)

MCP `2026-07-28` is stateless: there is **no `initialize` handshake** and no session ID header. Send `server/discover` and include `Accept`, `Content-Type`, `Mcp-Method`, and per-request `_meta`:

```bash
curl -s http://127.0.0.1:8080/mcp \
  -H 'Accept: application/json, text/event-stream' \
  -H 'Content-Type: application/json' \
  -H 'Mcp-Method: server/discover' \
  -d '{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}'
```

For targeted requests (`tools/call`, `resources/read`, `prompts/get`), also include `Mcp-Name: <tool/prompt name or resource uri>`.

> **Inspector note:** Use an MCP Inspector release that supports stateless MCP `2026-07-28` (without `initialize`). If your Inspector version only speaks `2025-11-25`, use the `curl` commands above or the included `tests/smoke.rs` client test.

## Test

```bash
cargo test -p rust-mcp-actix --example mcp-task-server-standalone
```

## Security note (DNS rebinding)

`create_actix_server` enables DNS rebinding protection by default. Loopback/domain hosts auto-derive `allowed_hosts = ["<host>:<port>"]`. If you set `HOST=0.0.0.0`, configure explicit `DnsRebindingOptions::allowed_hosts` before exposing the server beyond local development.
