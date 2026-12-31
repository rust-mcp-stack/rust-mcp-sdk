# rust-mcp-cloudflare

Cloudflare Workers adapter for runtime-free stateless MCP `2026-07-28` servers built with `rust-mcp-sdk`.

It runs on `wasm32-unknown-unknown` without a Tokio runtime, native HTTP/TLS, or a long-lived server process. Use `McpWorker::handle_streaming` for live SSE progress and isolate-local `subscriptions/listen` streams, or `McpWorker::handle` for buffered responses with borrowed handlers.

## Quickstart

Try the live demo at [cloudflare.rustmcpstack.workers.dev](https://cloudflare.rustmcpstack.workers.dev/health) (MCP endpoint: `https://cloudflare.rustmcpstack.workers.dev/mcp`).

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

See the [Cloudflare Workers guide](https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/http-backends/cloudflare-workers) for production security, CORS/DNS configuration, JWT/JWKS wiring, and limitations.

## Production security

The starter binds only to local hosts and origins and has no authentication. Before exposing a Worker publicly, configure explicit `CorsConfig` origins and `DnsRebindingConfig` allowlists, and wire `handle_with_auth` or `handle_streaming_with_auth_hook`.

For bearer JWTs, enable the optional `jwt` feature. It verifies asymmetric signatures with Web Crypto and fetches/caches JWKS with `worker::Fetch` without adding native crypto or HTTP crates to the wasm graph:

```toml
rust-mcp-cloudflare = { version = "0.2.0", features = ["jwt"] }
```

```rust,ignore
use rust_mcp_cloudflare::jwt::{JwtVerifier, JwtVerifierConfig};

let verifier = JwtVerifier::new(JwtVerifierConfig::new(
    "https://auth.example.com/.well-known/jwks.json",
    "https://auth.example.com",
    ["https://mcp.example.com/mcp"],
))?;
```

`CorsConfig::default()` fails closed with an empty `CorsOrigins::List`; use `CorsOrigins::list([...])` for explicit origins. See the guide for the full Worker example.

## Supported surface

- `POST /mcp` over MCP `2026-07-28`: `server/discover`, tools, resources, prompts, MRTR, header validation, progress/log SSE, and `subscriptions/listen`.
- Optional CORS/`OPTIONS`, `/health`, DNS rebinding allowlists, auth hooks, and the `jwt` feature.
- `GET`/`DELETE` return `405`; there are no sessions or legacy SSE endpoints.
- Subscriptions and the JWKS cache are isolate-local; use Durable Objects or an external broker for cross-isolate delivery.
- Durable state must live in KV, D1, R2, Durable Objects, or an external service.
- Optional `tasks-*` (SEP-2663) extension methods are not implemented.
