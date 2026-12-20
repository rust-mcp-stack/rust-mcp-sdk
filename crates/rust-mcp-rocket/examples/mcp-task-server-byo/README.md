# Rocket MCP Task Server Example — BYO

Existing Rocket application exposing `/api/tasks` and mounting MCP with `rust-mcp-rocket`.

## Run

```sh
HOST=127.0.0.1 PORT=8080 cargo run -p rust-mcp-rocket --example mcp-task-server-byo
```

Endpoints:

- `GET /api/tasks`
- `GET /api/tasks/{id}`
- `POST /mcp`
- `GET /health`

The MCP routes and ordinary Rocket handlers share the same `Arc<TaskStore>`.

## Test

```sh
cargo test -p rust-mcp-rocket --example mcp-task-server-byo
```
