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

## Next steps

- Add tools in `src/lib.rs` with `#[mcp_tool]` and dispatch them in `HelloHandler`.
- Update `ALLOWED_HOSTS` and `ALLOWED_ORIGINS` in `cloudflare.config.ts` for your production host and browser origin.
- This starter has no authentication and is configured for local origins only. Before exposing it publicly, add an auth hook and review the [Cloudflare Workers guide](https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/http-backends/cloudflare-workers) production security checklist.
- Worker memory is isolate-local. Use KV, D1, R2, Durable Objects, or an external service for durable state.
