# MCP Notes Server (Standalone) — Rocket

Standalone ("from scratch") [Model Context Protocol](https://modelcontextprotocol.io/) server built with Rocket and [`rust-mcp-rocket`](https://github.com/rust-mcp-stack/rust-mcp-sdk)'s turnkey `create_rocket_server` API. It exposes an in-memory notes collection over MCP **`2026-07-28`**.

To mount the same MCP surface inside an existing Rocket app instead, see the [BYO example](../rocket-mcp-byo/README.md).

## Prerequisites

- Rust 1.89 or newer ([`rust-mcp-sdk`](https://github.com/rust-mcp-stack/rust-mcp-sdk) 2.x)
- No external services, database, or credentials are required
- Optional: Node.js 22+ to run MCP Inspector

## Usage

```sh
cargo run -p rust-mcp-rocket --example rocket-mcp-standalone
```

`HOST` (default `127.0.0.1`) and `PORT` (default `8080`) configure the listener. `RUST_LOG` controls log filtering (default `info`).

| Endpoint | Description |
| --- | --- |
| `POST /mcp` | Stateless Streamable HTTP MCP endpoint (`GET` and `DELETE` return `405 Method Not Allowed`) |
| `GET /health` | JSON health check |

The store is in-memory and resets on restart. It starts with three seeded notes:

| Note | Title | Tag | Pinned |
| --- | --- | --- | --- |
| `note-1` | MCP 2026-07-28 release notes | `mcp` | yes |
| `note-2` | DNS rebinding test plan | `rocket` | no |
| `note-3` | Publish rust-mcp-rocket 0.1.0 | `release` | no |

New notes are numbered from `note-4`.

## Try it out with MCP Inspector

The quickest way to try the server is [MCP Inspector](https://github.com/modelcontextprotocol/inspector) 2.20.0 or newer. Run the example in one terminal and launch the Inspector in another.

### Web UI

```sh
npx -y @modelcontextprotocol/inspector@2.20.0 --web \
  --protocol-era modern \
  --transport http \
  --server-url http://127.0.0.1:8080/mcp
```

Open the URL printed in the terminal (it includes an API token), select `127.0.0.1:8080` in the Servers list, and enable **Connect**. Once connected, the Inspector shows the protocol as `MCP 2026-07-28` and populates the Tools, Prompts, and Resources tabs: try calling `create_note` in Tools, reading `notes://guide` in Resources, or getting `summarize_notes` in Prompts.

### CLI

```sh
# List tools
npx -y @modelcontextprotocol/inspector@2.20.0 --cli \
  --protocol-era modern \
  --server-url http://127.0.0.1:8080/mcp \
  --method tools/list

# Call a tool
npx -y @modelcontextprotocol/inspector@2.20.0 --cli \
  --protocol-era modern \
  --server-url http://127.0.0.1:8080/mcp \
  --method tools/call \
  --tool-name create_note \
  --tool-arg title=Inspector \
  --tool-arg tag=mcp

# Read a resource
npx -y @modelcontextprotocol/inspector@2.20.0 --cli \
  --protocol-era modern \
  --server-url http://127.0.0.1:8080/mcp \
  --method resources/read \
  --uri notes://guide

# Get the prompt
npx -y @modelcontextprotocol/inspector@2.20.0 --cli \
  --protocol-era modern \
  --server-url http://127.0.0.1:8080/mcp \
  --method prompts/get \
  --prompt-name summarize_notes \
  --prompt-args tag=mcp
```

Without `--protocol-era modern`, the Inspector defaults to the legacy `initialize` handshake and the server rejects the request with HTTP `400` because stateless MCP `2026-07-28` requires per-request `_meta` (`io.modelcontextprotocol/protocolVersion` and `io.modelcontextprotocol/clientCapabilities`).

## Capabilities

The sample is a small showcase of the [`rust-mcp-sdk`](https://github.com/rust-mcp-stack/rust-mcp-sdk) 2.x server surface in a notes domain.

| Capability | What the sample shows |
| --- | --- |
| Discovery and server metadata | `server/discover` with title, description, website URL, instructions, capabilities, and server icons |
| Tools | `create_note`, `update_note`, `delete_note`, `search_notes` with typed schemas, field descriptions, titles, icons, annotations, `_meta`, structured content plus text, and domain errors |
| Resources | Markdown guide, JSON snapshot, binary `image/png` blob, and the `notes://notes/{id}` template, with titles, descriptions, icons, annotations, `_meta`, and MIME types |
| Resource subscriptions | `resources.subscribe: true`; `subscriptions/listen` streams receive `notifications/resources/updated` when a note is created, updated, or deleted |
| Prompts | `summarize_notes` with an optional `tag` argument and a `ResourceLink` message |
| Completions | `completion/complete` for the prompt's `tag` argument and the resource template's `id` |
| Caching | Public `cache_scope` with non-zero `ttl_ms` on lists/guide/badge; private caching on note data |
| Icons and metadata | Icons built with `mcp_icon!` from a bundled PNG, attached to server info, tools, resources, the template, the prompt, and `create_note`'s `ResourceLink` |

### Tools

| Tool | Arguments | Hints |
| --- | --- | --- |
| `create_note` | `title` (required), `content?`, `tag?` | not read-only, not idempotent |
| `update_note` | `id`, `pinned` (boolean) | idempotent |
| `delete_note` | `id` | destructive |
| `search_notes` | `query?`, `tag?` | read-only, idempotent |

`create_note` trims titles, rejects blank ones with a tool error (`isError: true`), returns structured JSON plus pretty text, and appends a `ResourceLink` to `notes://notes/{id}`. `update_note` pins or unpins a note and returns a clear tool error for unknown IDs. `delete_note` removes a note and returns a tool error if the ID is unknown. `search_notes` matches the query case-insensitively against titles and content, and filters by tag case-insensitively.

### Resources

| URI | Type | Cache |
| --- | --- | --- |
| `notes://guide` | `text/markdown` usage guide | public, 300000 ms |
| `notes://notes` | `application/json` notes snapshot | private, 5000 ms |
| `notes://assets/notes-badge.png` | `image/png` blob (base64) | public, 86400000 ms |
| `notes://notes/{id}` | `application/json` single note | private, 5000 ms |

The badge resource serves the same 241-byte PNG embedded under `assets/notes-badge.png`; an unknown note ID returns a `-32602` error.

Create, update, or delete a note and the server emits `notifications/resources/updated` for `notes://notes` and the affected `notes://notes/{id}`. Clients opt in through `subscriptions/listen` with `resourceSubscriptions` (prefix matching, so `notes://notes` covers every note).

### Prompt and completions

`summarize_notes` accepts an optional `tag` (for example `mcp`), lists matching notes from the current store, and includes a `ResourceLink` to `notes://notes`. `completion/complete` suggests tags for the prompt argument and note IDs for the `{id}` template variable, returning `values`, `total`, and `hasMore`.

## Icons, metadata, and caching

- `assets/notes-badge.png` is a 64x64 PNG (241 bytes) embedded with `include_bytes!`. `mcp_icon!` wraps the same bytes as a `data:image/png;base64,...` icon, so no external URLs are needed at runtime.
- Tools, resources, the resource template, and the prompt carry icons, titles, descriptions, annotations (`audience`, `priority`, tool hint flags), and `_meta` tags; all of it is asserted in `smoke.rs`, including serialized wire JSON.
- Lists (`tools/list`, `resources/list`, `resources/templates/list`, `prompts/list`) are marked public with a 60-second TTL. The guide and badge are public; the notes snapshot and single-note reads are private with a 5-second TTL.

## Test

From the repository root:

```sh
cargo test -p rust-mcp-rocket --example rocket-mcp-standalone
```

The tests bind an ephemeral port, drive the server with [`rust-mcp-sdk`](https://github.com/rust-mcp-stack/rust-mcp-sdk)'s client runtime, and also check the raw HTTP wire contract (required headers, `GET`/`DELETE /mcp` → `405`, SSE framing). The tests live in `smoke.rs` (`#[cfg(test)] mod smoke;` in `main.rs`). No external services or network access are needed.

## DNS rebinding, auth, and TLS

- `create_rocket_server` enables DNS-rebinding protection by default; loopback and domain hosts derive `allowed_hosts = ["<host>:<port>"]`.
- Binding to a wildcard address such as `0.0.0.0` requires setting `DnsRebindingOptions::allowed_hosts` explicitly (or disabling protection for a local-only demo).
- Authentication providers, OAuth, and TLS are deliberately out of scope. The example sets `sse_support: false`, so the legacy `/sse` and `/messages` routes are not mounted. See the [`rust-mcp-sdk` documentation](https://rust-mcp-stack.github.io/rust-mcp-sdk/) for those features.
