---
name: verify-conformance
description: Build and run the official MCP 2026-07-28 conformance suite against conformance-server and conformance-client.
---

# Verify MCP Conformance (`2026-07-28`)

Matches `.github/workflows/conformance.yml`. Check `CONFORMANCE_VERSION` in `.github/workflows/conformance.yml` and `.github/workflows/tier-check.yml` before running (currently `0.2.0-alpha.12`).

## 1. Server conformance (port `3101`)

```sh
cargo build -p conformance-server --release
./target/release/conformance-server &
SERVER_PID=$!

# Wait for readiness
until curl -sf http://127.0.0.1:3101/health; do sleep 0.5; done

npx @modelcontextprotocol/conformance@0.2.0-alpha.12 server \
  --url http://127.0.0.1:3101/mcp \
  --spec-version 2026-07-28 \
  --suite all

kill "$SERVER_PID" 2>/dev/null || true
```

## 2. Client conformance

```sh
cargo build -p conformance-client --release

npx @modelcontextprotocol/conformance@0.2.0-alpha.12 client \
  --command ./target/release/conformance-client \
  --spec-version 2026-07-28 \
  --suite all
```

## Rules

- Do not weaken or skip failing scenarios in `conformance-server` / `conformance-client` to make a run pass.
- If bumping `CONFORMANCE_VERSION`, update **both** `.github/workflows/conformance.yml` and `.github/workflows/tier-check.yml` together.
- Requires Node.js / `npx` locally (and port `3101` free, or override `MCP_CONFORMANCE_PORT`).
