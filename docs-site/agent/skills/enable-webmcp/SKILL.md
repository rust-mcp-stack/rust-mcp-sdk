---
name: enable-webmcp
description: Use when enabling or consuming WebMCP browser tools on the rust-mcp-sdk docs site or deciding whether a site/browser agent environment supports WebMCP. Explains feature detection, compatibility fallbacks, and how the docs site exposes tools.
---

# Enable WebMCP

WebMCP lets a web page register tools with the browser so an AI agent can call them while visiting the page.

## How this docs site does it (plain browser JS, no server)

1. On page load, `src/clientModules/webmcp.ts` feature-detects the WebMCP API.
2. Tools from `src/webmcp/tool-metadata.json` are registered with `document.modelContext.registerTool(tool)`.
3. Each tool's `execute(args)` runs in the page and fetches the static assets under `/rust-mcp-sdk/` (recipes, Markdown mirrors, search index, skills).
4. Tools are permissive: every tool can be called with no arguments, and `"any"`, `"*"`, or `""` are treated as wildcard/default values for optional filters and selectors.

### Feature detection order

```js
if (document.modelContext?.registerTool) {
  for (const tool of tools) document.modelContext.registerTool(tool);
} else if (navigator.modelContext?.registerTool) {
  for (const tool of tools) navigator.modelContext.registerTool(tool);
} else if (navigator.modelContext?.provideContext) {
  navigator.modelContext.provideContext({ tools });
}
// Otherwise: no-op. Static Tier 0 assets remain available.
```

## Compatibility tiers

| Tier | Mechanism | When it works |
| --- | --- | --- |
| 0 | Static HTTP assets (`llms.txt`, `SKILL.md`, `recipes/*.json`, `md/...`) | Any HTTP client, non-JS or non-WebMCP agents |
| 1 | WebMCP tools in page JS | Agent browser executes JS and exposes `modelContext` |
| 2 | Same-origin HTTP bridge / direct MCP endpoint | For user-built MCP servers behind a browser page |

Do not require WASM or `window.confirm` for core flows. Return structured text/JSON results.

## Enabling WebMCP for your own site

- Register tools on initial page load so scanners observe them.
- Keep tool names/descriptions/schemas static and deterministic.
- Use `readOnlyHint` annotations for read-only tools.
- Provide static fallback assets so non-WebMCP agents are not blocked.
- Never embed OAuth tokens/secrets in generated browser scripts.
- See `skills/webmcp-bridge/SKILL.md` for wiring a page to an MCP server over `fetch`.

## Verify

- In Chrome with WebMCP flag/origin trial, check DevTools/agent tool list shows the docs tools.
- With no WebMCP API, confirm no console errors and static assets still load.
