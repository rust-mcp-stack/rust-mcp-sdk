// Plain ES module WebMCP bridge. No build step, no dependencies.
// Point this at your same-origin MCP Streamable HTTP endpoint.
const WEBMCP_ENDPOINT = "/mcp";

const TOOLS = [
  {
    name: "say_hello",
    description: "Returns a friendly greeting from the MCP server.",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string", description: "Optional name to greet." },
      },
      additionalProperties: false,
    },
    annotations: {
      readOnlyHint: true,
      destructiveHint: false,
      idempotentHint: true,
      openWorldHint: false,
    },
  },
];

async function parseMcpResponse(res) {
  const type = res.headers.get("content-type") || "";
  const text = await res.text();
  if (type.includes("text/event-stream")) {
    const data = text
      .split(/\r?\n/)
      .filter((line) => line.startsWith("data:"))
      .map((line) => line.slice(5).trim())
      .join("");
    return JSON.parse(data);
  }
  return JSON.parse(text);
}

async function callTool(name, args) {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 30000);
  try {
    const response = await fetch(WEBMCP_ENDPOINT, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        accept: "application/json, text/event-stream",
      },
      body: JSON.stringify({
        jsonrpc: "2.0",
        id: crypto.randomUUID(),
        method: "tools/call",
        params: { name, arguments: args ?? {} },
      }),
      signal: controller.signal,
    });
    if (!response.ok) {
      throw new Error(`MCP HTTP ${response.status}`);
    }
    const payload = await parseMcpResponse(response);
    if (payload.error) {
      throw new Error(payload.error.message || "MCP error");
    }
    return payload.result;
  } finally {
    clearTimeout(timeout);
  }
}

function toolsForRegistration() {
  return TOOLS.map((tool) => ({
    ...tool,
    execute: (args) => callTool(tool.name, args),
  }));
}

function register() {
  const tools = toolsForRegistration();
  if (document.modelContext?.registerTool) {
    for (const tool of tools) document.modelContext.registerTool(tool);
    return "document.modelContext";
  }
  if (navigator.modelContext?.registerTool) {
    for (const tool of tools) navigator.modelContext.registerTool(tool);
    return "navigator.modelContext.registerTool";
  }
  if (navigator.modelContext?.provideContext) {
    navigator.modelContext.provideContext({ tools });
    return "navigator.modelContext.provideContext";
  }
  return null;
}

// Guard against double import (HMR or duplicate script tags).
const guardKey = "__webmcp_bridge_registered__";
if (!globalThis[guardKey]) {
  globalThis[guardKey] = register() || true;
}
