---
name: webmcp-bridge
description: Use when exposing an existing MCP server's tools to WebMCP-capable browser agents with plain JavaScript and HTTP fetch. Covers manifest/tool registration, JSON-RPC calls, JSON/SSE handling, confirmation, and non-WebMCP fallbacks.
---

# WebMCP bridge for an MCP server

You can expose tools from an HTTP MCP server to a web page with plain browser JavaScript — no WASM and no build step.

## Flow

1. Page loads `webmcp.js` (served from your site or generated/copied from your server's tool list).
2. Script registers each tool with `document.modelContext.registerTool(...)` (legacy fallbacks supported).
3. `execute(args)` sends a JSON-RPC 2.0 `tools/call` POST to the same-origin MCP endpoint (e.g. `/mcp`).
4. Handle both JSON and Streamable HTTP SSE responses; propagate `Mcp-Session-Id` if present.

Minimal call helper:

```js
async function callTool(endpoint, name, args) {
  const res = await fetch(endpoint, {
    method: "POST",
    headers: { "content-type": "application/json", accept: "application/json, text/event-stream" },
    body: JSON.stringify({ jsonrpc: "2.0", id: crypto.randomUUID(), method: "tools/call", params: { name, arguments: args ?? {} } }),
  });
  if (!res.ok) throw new Error(`MCP HTTP ${res.status}`);
  const type = res.headers.get("content-type") || "";
  const text = await res.text();
  let payload;
  if (type.includes("text/event-stream")) {
    const data = text.split("\n").filter((l) => l.startsWith("data:")).map((l) => l.slice(5).trim()).join("");
    payload = JSON.parse(data);
  } else {
    payload = JSON.parse(text);
  }
  if (payload.error) throw new Error(payload.error.message || "MCP error");
  return payload.result;
}
```

## Security & compatibility

- Same-origin endpoint by default; auth via same-origin cookies/BFF — never embed OAuth tokens or secrets in page JS.
- Expose only explicitly public/allowlisted tools; do not leak internal tool names.
- For destructive tools, return a structured `needs_confirmation` response instead of relying on `window.confirm` (headless agents may block dialogs).
- Add timeout/abort handling and clear errors for CORS/non-2xx failures.
- Non-WebMCP agents can still use the MCP endpoint directly or generated client configs — keep the endpoint documented.
- Include `webmcp-bridge` recipe with `scaffold_project` for a working static demo page.
