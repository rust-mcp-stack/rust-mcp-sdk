# Warp BYO-Server MCP Task Board

Existing Warp application exposing `/api/tasks` and mounting MCP with `rust-mcp-warp`.

## Run

```sh
HOST=127.0.0.1 PORT=8080 cargo run -p rust-mcp-warp --example mcp-task-server-byo
```

Endpoints:

- `GET /api/tasks`
- `GET /api/tasks/{id}`
- `POST /mcp`
- `GET /health`

The MCP filter and ordinary routes share the same `Arc<TaskStore>`.

## Test

```sh
cargo test -p rust-mcp-warp --example mcp-task-server-byo
```

The example adds DNS-rebinding protection the same way as the standalone wrapper. If binding to a wildcard address such as `0.0.0.0`, configure explicit allowed hosts/origins.
