# {{project_name}}

Minimal MCP `2026-07-28` server for Cloudflare Workers built with `rust-mcp-sdk` and `rust-mcp-cloudflare`.

## Prerequisites

- Node.js LTS or current
- Rust with the `wasm32-unknown-unknown` target:
  ```sh
  rustup target add wasm32-unknown-unknown
  ```
- wasm-bindgen CLI matching the crate pin:
  ```sh
  cargo install wasm-bindgen-cli --version 0.2.131 --locked
  ```

## Run locally

```sh
npm install
npm run dev
```

`cf dev` prints the local URL. Check `GET /health`, then point an MCP client at `POST /mcp`.

## Deploy

```sh
npx cf auth login
npm run deploy
```

`npm run deploy` rebuilds the wasm module and runs `cf deploy`.

`cloudflare.config.ts` uses localhost host/origin bindings in local dev and empty allowlists in production so the first deploy works. Before exposing real traffic, set exact production `ALLOWED_HOSTS` and `ALLOWED_ORIGINS` values.

All requests except `/health` (including `/mcp`) are rate-limited per client IP by the `MCP_RATE_LIMITER` binding (120 requests per 60 seconds, counted per Cloudflare location). Requests over the limit receive `429 Too Many Requests` with `Retry-After: 60` and a JSON-RPC `-32603` error body. Tune `limit` and `period` in `cloudflare.config.ts` for your traffic. The namespace ID (`1001`) must be unique per Cloudflare account; omit `scope: "global"` unless your account supports it (otherwise deploys fail with API error `10023`).

## Project layout

- `src/lib.rs` - Worker entrypoint, bindings, and CORS/DNS configuration
- `src/handler.rs` - capabilities and MCP handler dispatch
- `src/tools.rs` - `say_hello` tool
- `src/resources.rs` - `hello://greeting` static resource and `hello://greeting/{language}` template with language completions
- `src/prompts.rs` - `friendly-greeting` prompt

## Next steps

- Add tools in `src/tools.rs`, resources in `src/resources.rs`, and prompts in `src/prompts.rs`; wire them in `src/handler.rs`.
- Extend `handle_complete_request` in `src/handler.rs` when adding prompt or resource-template argument completions.
- When you add multiple tools, use `tool_box!` in `src/handler.rs` to generate dispatch instead of extending the manual match. See the [ToolBox guide](https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/macros/tool-box).
- Set explicit production `ALLOWED_HOSTS` and `ALLOWED_ORIGINS` in `cloudflare.config.ts` before exposing real traffic.
- This starter has no authentication; production defaults to empty allowlists so it works after deploy. Add an auth hook and review the [Cloudflare Workers guide](https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/http-backends/cloudflare-workers) production security checklist before exposure.
- Worker memory is isolate-local. Use KV, D1, R2, Durable Objects, or an external service for durable state.
