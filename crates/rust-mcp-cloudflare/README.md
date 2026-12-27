# rust-mcp-cloudflare

Cloudflare Workers adapter for runtime-free stateless MCP `2026-07-28` servers built with `rust-mcp-sdk`.

It runs on `wasm32-unknown-unknown` without a Tokio runtime, native HTTP/TLS, or a long-lived server process. Use `McpWorker::handle_streaming` for live SSE progress and isolate-local `subscriptions/listen` streams, or `McpWorker::handle` for buffered responses with borrowed handlers.

## Quickstart

Use the `cloudflare-worker` starter from the [Cloudflare Workers guide](https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/http-backends/cloudflare-workers), or copy `examples/conformance` and replace the conformance handler with your own.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked

cd my-mcp-worker
npm install
npm run dev       # builds wasm, then runs `cf dev`
npm run deploy    # builds wasm, then runs `cf deploy`
```

The starter uses `cloudflare.config.ts`, `vite.config.ts`, and the Cloudflare Vite plugin. Vite imports the wasm-bindgen module as `WebAssembly.Module`; no Wrangler config or `CompiledWasm` rule is needed.

See the [Cloudflare Workers guide](https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/http-backends/cloudflare-workers) for configuration and limitations.

## Supported surface

- `POST /mcp` over MCP `2026-07-28`: `server/discover`, tools, resources, prompts, MRTR, header validation, progress/log SSE, and `subscriptions/listen`.
- Optional CORS/`OPTIONS`, `/health`, DNS rebinding allowlists, and auth hooks.
- `GET`/`DELETE` return `405`; there are no sessions or legacy SSE endpoints.
- Subscriptions are isolate-local; use Durable Objects or an external broker for cross-isolate delivery.
- Durable state must live in KV, D1, R2, Durable Objects, or an external service.
- Optional `tasks-*` (SEP-2663) extension methods are not implemented.
