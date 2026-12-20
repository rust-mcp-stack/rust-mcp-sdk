# Rocket MCP Task Server Example — Standalone

Standalone Rocket server using `rust-mcp-rocket` and `rust-mcp-sdk` 2.x (stateless MCP `2026-07-28`).

## Run

```sh
HOST=127.0.0.1 PORT=8080 cargo run -p rust-mcp-rocket --example mcp-task-server-standalone
```

Endpoints:

- `POST http://127.0.0.1:8080/mcp`
- `GET http://127.0.0.1:8080/health`

## Test

```sh
cargo test -p rust-mcp-rocket --example mcp-task-server-standalone
```
