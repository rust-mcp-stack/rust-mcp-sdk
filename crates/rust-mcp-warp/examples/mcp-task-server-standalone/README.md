# Warp Standalone MCP Task Board

Standalone Warp server using `rust-mcp-warp` and `rust-mcp-sdk` 2.x (stateless MCP `2026-07-28`).

## Run

```sh
HOST=127.0.0.1 PORT=8080 cargo run -p rust-mcp-warp --example mcp-task-server-standalone
```

Endpoints:

- `POST http://127.0.0.1:8080/mcp`
- `GET http://127.0.0.1:8080/health`

## Quick check

```sh
curl -s http://127.0.0.1:8080/mcp \
  -H 'Accept: application/json, text/event-stream' \
  -H 'Content-Type: application/json' \
  -H 'Mcp-Method: server/discover' \
  -d '{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}'
```

For targeted requests add `Mcp-Name: <tool name, prompt name, or resource URI>`.

## Test

```sh
cargo test -p rust-mcp-warp --example mcp-task-server-standalone
```
