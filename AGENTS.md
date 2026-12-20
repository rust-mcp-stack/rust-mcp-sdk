# AGENTS.md

Contributor guide for AI coding agents working in `rust-mcp-sdk` (2.x).
Keep changes minimal, idiomatic, and verified with the commands below.

> **Target line:** `main` is **rust-mcp-sdk 2.x** implementing the stateless **MCP `2026-07-28`** spec.
> There is no `initialize` handshake and no session ID header; `/mcp` is `POST`-only (`GET`/`DELETE` return `405`).
> Discovery uses `server/discover`. Do not introduce `2025-11-25` stateful patterns unless explicitly asked.

## Repository Map

- `crates/rust-mcp-sdk/` — core server/client runtime, traits, auth, `mcp_http` (shared HTTP core)
- `crates/rust-mcp-transport/` — stdio, Streamable HTTP, and SSE transports
- `crates/rust-mcp-macros/` — proc macros (`mcp_tool`, `mcp_resource`, `mcp_resource_template`, `mcp_prompt`, `mcp_elicit`, `JsonSchema`)
- `crates/rust-mcp-extra/` — optional auth providers (Keycloak, WorkOS, Scalekit) and ID generators
- `crates/rust-mcp-axum/`, `crates/rust-mcp-actix/`, `crates/rust-mcp-warp/` — HTTP framework adapters
- `crates/conformance-server/`, `crates/conformance-client/` — official MCP conformance harness (port `3101`; see [crates/conformance-server/AGENTS.md](crates/conformance-server/AGENTS.md))
- `docs-site/` — Docusaurus docs + consumer-facing WebMCP/agent assets (see [docs-site/AGENTS.md](docs-site/AGENTS.md))
- `.agents/skills/` — tool-agnostic workflows (`pr-check`, `verify-conformance`)
- Examples live under `crates/*/examples/` (not a root `/examples` directory)

## Commands

Toolchain: MSRV **`1.89.0`** (`Cargo.toml`), CI pins **`1.100.1`**.

```sh
cargo make fmt                  # rustfmt --all -- --check
cargo make clippy               # workspace clippy (--lib --bins --examples) with -D warnings
cargo make test                 # cargo nextest run --no-tests=pass
cargo make doc-test             # doctests for sdk, transport, macros
cargo make doc-strict           # cargo doc --no-deps with RUSTDOCFLAGS=-Dwarnings
cargo make build-all-features   # verifies minimal feature combinations of rust-mcp-sdk
cargo make doc-hidden-check     # fails on #[doc(hidden)] on pub items in crates/*/src/
cargo make check                # runs all of the above (full local CI)
```

For targeted runs while iterating:

```sh
cargo test -p <crate> <filter>
cargo check --locked -p rust-mcp-sdk --all-features
```

## Rules

### Code & API quality
- Never leave `dbg!()` or `todo!()` (denied by `[workspace.lints.clippy]`).
- Never add `#[doc(hidden)]` to `pub` items in `crates/*/src/` (fails CI `doc-hidden-check`).
- Avoid `unwrap()` / `expect()` in non-test library code; return typed errors.
- Use `tracing` for diagnostics in libraries, not `println!` / `eprintln!`.
- Keep public API docs warning-free (`RUSTDOCFLAGS="-Dwarnings"`).
- Keep comments short, human, and useful (explain *why*, not *what*). Skip self-explanatory comments, verbose AI-style prose, and session/task-specific notes (e.g. "added for this PR", "as requested", "Step 1") — only write comments meant for long-term users and contributors.
- Do not change `rust-mcp-sdk`'s unconditional `http` dependency without checking SEP-2243 (`tool_param_headers`), which compiles under every feature combination.
- Run `cargo make build-all-features` when touching feature flags or conditional imports (`#[cfg(feature = "...")]`).
- `rust-mcp-schema` lives in a separate repository; do not attempt to edit or vendor it here.

### HTTP adapters (`axum`, `actix`, `warp`)
- Reuse `McpAppState`, `McpHttpHandler`, and `McpMountOptions` from `rust-mcp-sdk::mcp_http`; do not duplicate protocol logic in adapters.
- Pre-read and validate POST bodies as UTF-8 (`400 Bad Request` on invalid UTF-8) and enforce `max_request_body_size` via the framework's native limit (`413 Payload Too Large`).
- Forward `text/event-stream` response bodies frame-by-frame (do not buffer SSE streams).
- Call `state.shutdown_all_listen_streams().await` during graceful shutdown so long-lived `subscriptions/listen` streams cannot hang exit.
- Keep BYO mount helpers composable: do not force a global 404/fallback handler onto host routers.
- Keep adapter changes consistent across `axum`, `actix`, and `warp` where applicable.

### Conformance & tests
- For protocol or transport behavior changes, add tests; conformance runs automatically in CI (`.github/workflows/conformance.yml`), and can optionally be run locally with `verify-conformance` when debugging (`crates/conformance-server`, `crates/conformance-client`, port `3101`).
- Keep `CONFORMANCE_VERSION` aligned between `.github/workflows/conformance.yml` and `.github/workflows/tier-check.yml`.
- Never weaken or skip conformance scenarios to make a change pass.
- Note: full `cargo make test` in CI installs `@modelcontextprotocol/server-everything` and `uvx`; some tests may need Node/Python tools locally.

### Generated, release, and CI-owned files
- Do not manually edit `docs-site/static/generated/` (run `pnpm assets` in `docs-site/`), frozen `docs-site/versioned_docs/` snapshots, `CHANGELOG.md`, or `.release-manifest.json` unless explicitly asked.
- When adding a new workspace crate, update `Cargo.toml`, `.release-config.json`, `.release-manifest.json`, and `docs/dependency-policy.md`.
- PR titles must follow lowercase Conventional Commits (e.g., `feat(warp): add graceful shutdown hook`), enforced by `.github/workflows/lint-pr.yml`. Allowed types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`, `deps`.
- Keep diffs focused on the task; do not commit, tag, publish, or force-push unless explicitly asked.
- Run `typos` mentally (or locally if installed); `_typos.toml` holds allowed exceptions.

## Verification Before Finishing

1. Run the smallest relevant test/check command while editing.
2. Before handing back a Rust code change, ensure formatting, clippy, and relevant tests pass (and `build-all-features` / `doc-strict` when touching features or public API).
3. For `docs-site/` changes, follow [docs-site/AGENTS.md](docs-site/AGENTS.md).

<!--
Future optional additions (not needed yet):
- Additional workflows/skills under .agents/skills/ for:
  - release-prep
  - bump-schema
  - add-http-adapter
-->
