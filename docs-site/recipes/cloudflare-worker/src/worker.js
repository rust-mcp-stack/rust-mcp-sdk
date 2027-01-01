import { fetch as wasmFetch, initSync } from "../pkg/{{crate_name}}.js";
import wasmModule from "../pkg/{{crate_name}}_bg.wasm";

let initialized = false;

function jsonRpcErrorResponse(status, message, extraHeaders = {}) {
  return new Response(
    JSON.stringify({
      jsonrpc: "2.0",
      id: null,
      error: {
        code: -32603,
        message,
      },
    }),
    {
      status,
      headers: {
        "Content-Type": "application/json",
        ...extraHeaders,
      },
    },
  );
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    // Limit every path except health probes so invalid paths cannot bypass the limiter.
    if (url.pathname !== "/health") {
      const limiter = env.MCP_RATE_LIMITER;
      // Fail closed if the rate limiter binding is missing.
      if (!limiter) {
        return jsonRpcErrorResponse(500, "Rate limiter binding is not configured.");
      }
      const clientKey = request.headers.get("CF-Connecting-IP") ?? "unknown";
      const { success } = await limiter.limit({ key: clientKey });
      if (!success) {
        return jsonRpcErrorResponse(429, "Rate limit exceeded. Try again later.", {
          // Keep in sync with MCP_RATE_LIMITER.simple.period in cloudflare.config.ts.
          "Retry-After": "60",
        });
      }
    }

    if (!initialized) {
      initSync({ module: wasmModule });
      initialized = true;
    }
    return wasmFetch(request, env, ctx);
  },
};
