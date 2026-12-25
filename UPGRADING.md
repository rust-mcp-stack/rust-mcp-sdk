# Upgrading rust-mcp-sdk

This document provides migration guides for breaking versions of `rust-mcp-sdk` and notes for notable behavior changes.

We strive to keep the SDK backward-compatible where possible, but given the rapid evolution of the Model Context Protocol (MCP), breaking changes are occasionally necessary to support new architectures and features.

If you are upgrading between major/breaking versions or need to review a notable behavior change, consult the guides below:

## Migration Guides

- **[v1.x to v2.0.0](doc/migration/v1.x-to-v2.0.0.md)** (Migration to MCP 2026-07-28 stateless protocol — initialize handshake, task system, and sessions removed)
- **[v0.10.x to v1.0.0](doc/migration/v0.10.x-to-v1.0.0.md)** (First stable release — typo fixes, dead code removal, handler traits stabilized)
- **[v0.9.x to v0.10.x](doc/migration/v0.9.x-to-v0.10.x.md)** (Extraction of Axum/Actix HTTP frameworks into standalone crates)

## Notable behavior changes

- **Cargo feature roles (2.x, backward compatible)**: new granular features (`server-http`, `server-sse`, `server-auth`, `server-auth-remote`, `auth-client`, `transport-streamable-http-client`, `transport-sse-client`) let server builds avoid `reqwest` and client OAuth dependencies. Existing `streamable-http`, `sse`, and `auth` remain compatibility umbrellas. Adapter `sse`/`auth` features remain backward-compatible umbrellas; opt into the new lean `server-sse`, `server-auth`, and `server-auth-remote` adapter features with `default-features = false` for `reqwest`-free server builds. Client transports and OAuth accept a custom `HttpClient` via `StreamableHttpClientBuilder::with_http_client` / `McpAuthConfigBuilder::http_client`; reqwest-backed features default to rustls with `-native-tls` / `-tls-no-provider` variants. See [Cargo Features](README.md#cargo-features).
- **[v2.0.x to v2.1.0](doc/migration/v2.0.x-to-v2.1.0.md)** (Required scopes fail closed; Entra ID `scp` migration)

---

*Note: Most minor version bumps require no migration steps. Notable behavior changes are listed above; otherwise consult the GitHub Release Notes for feature and bug-fix details.*
