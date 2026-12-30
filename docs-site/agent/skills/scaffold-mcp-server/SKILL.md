---
name: scaffold-mcp-server
description: Use when creating a new Rust MCP server or client project and you want the best-practice architecture for rust-mcp-sdk. Guides recipe selection, scaffolding with structured files, and verification.
---

# Scaffold an MCP server

Use the recipe registry so generated projects stay tested and version-aware.

## 1. Choose an architecture

| Requirement | Recommended recipe |
| --- | --- |
| Local CLI / filesystem / agent-host integration | `stdio-server` |
| Remote HTTP server (new project) | `http-axum`, `http-actix`, `http-warp`, `http-rocket`, or `http-poem` |
| Cloudflare Workers / edge serverless (wasm) | `cloudflare-worker` (`rust-mcp-cloudflare`, `cf` + Vite) |
| Add MCP to an existing Axum/Actix app | `byo-axum` / `byo-actix` |
| Existing Warp, Rocket, or Poem app | use `rust-mcp-warp` (`mcp_filter_with_sse(..., false)`), `rust-mcp-rocket` (`mcp_routes_with_sse(..., false)`), or `rust-mcp-poem` (`mcp_route_with_sse(..., false)`) and keep the host 404 handler |
| OAuth-protected remote server | start from `http-axum`, add auth per docs `auth/` |
| Browser/WebMCP tools on a web page | `webmcp-bridge` |
| MCP client (stdio) | `client-stdio` |

## 2. Scaffold

Call `scaffold_project({ recipe_id, name, description?, tools? })` (or fetch `/rust-mcp-sdk/recipes/<id>.json`). It returns:

```json
{
  "project_name": "my-mcp",
  "recipe_id": "http-axum",
  "sdk_version": "2.x",
  "files": [{ "path": "Cargo.toml", "content": "...", "language": "toml" }],
  "commands": ["cargo new ...", "..."],
  "next_steps": ["..."],
  "verify": ["..."],
  "download_url": "/rust-mcp-sdk/downloads/recipes/http-axum.tar.gz"
}
```

Write each `files[].path` relative to the new project directory, then run `commands[]`.

## 3. Golden-path defaults (SDK 2.x)

- Stateless protocol `2026-07-28`; prefer stateless Streamable HTTP for remote servers.
- Tools use `#[macros::mcp_tool]` + `JsonSchema`; register with `tool_box!`.
- Set accurate annotations (`read_only_hint`, `idempotent_hint`, `destructive_hint`, `open_world_hint`).
- Return `CallToolError::unknown_tool(...)` for unknown tools.
- Include health endpoint (`/health`) for HTTP servers and tracing.
- Generated projects include an `AGENTS.md` so downstream coding agents keep the architecture.

## 4. Verify

- `cargo build` (and `cargo check`) succeeds.
- stdio: run the binary via MCP Inspector or plan to query with a client.
- http: `curl http://localhost:8080/health`, then point an MCP client at `http://localhost:8080/mcp`.
- Use `get_client_config` to generate client config for `claude-code`, `claude-desktop`, `cursor`, `vscode`, or `codex`.
