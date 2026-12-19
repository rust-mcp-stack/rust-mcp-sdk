---
name: rust-mcp-sdk
description: Entry skill for agents working with the Rust MCP SDK docs site. Start here to orient, then load a focused skill for WebMCP enablement, project scaffolding, or building an MCP server.
---

# rust-mcp-sdk agent entrypoint

Use the rust-mcp-sdk docs site to learn the SDK, scaffold a new project, and expose MCP tools to browser agents.

## Quick routing

- **Enable WebMCP / understand browser-agent support** → read `skills/enable-webmcp/SKILL.md`
- **Scaffold a new Rust MCP project** → read `skills/scaffold-mcp-server/SKILL.md`
- **Expose an existing MCP server to WebMCP** → read `skills/webmcp-bridge/SKILL.md`
- **Build a minimal MCP server from scratch** → read `skills/build-mcp-server/SKILL.md`

## WebMCP tools on this site

If your browser runtime supports WebMCP, these tools are registered on page load:

- `get_site_overview`, `search_docs`, `read_page`, `navigate_page`
- `declare_agent`, `read_skill`
- `recommend_architecture`, `list_recipes`, `get_code_example`, `scaffold_project`, `get_client_config`

Every tool is callable with no arguments and returns a useful default or broad result. For optional filters and selectors, `"any"`, `"*"`, and `""` are accepted as wildcards/defaults; for example, `list_recipes({})` returns all recipes, `search_docs({})` searches for `"mcp"`, `get_code_example({})` returns the `mcp_tool` snippet, and `scaffold_project({})` generates a `stdio-server` project named `my-mcp-server`.

Call `declare_agent` first to get tailored recommendations. If WebMCP is unavailable, fetch the static assets instead:

- `/rust-mcp-sdk/llms.txt` — concise index
- `/rust-mcp-sdk/llms-full.txt` — full docs text
- `/rust-mcp-sdk/skills/index.json` — skill list
- `/rust-mcp-sdk/recipes/index.json` — recipe registry
- `/rust-mcp-sdk/webmcp-search-index.json` — search index
- `/rust-mcp-sdk/md/2.x/<doc>.md` — Markdown mirrors (also `md/1.x/`)

## Golden path (SDK 2.x)

1. Choose architecture with `recommend_architecture` or the transport table in `skills/scaffold-mcp-server/SKILL.md`.
2. Scaffold with `scaffold_project` using a recipe ID from `list_recipes`.
3. Write the returned `files[]` to disk and run the `commands[]`.
4. Verify with the recipe's `verify` steps.
5. Configure the client with `get_client_config`.
