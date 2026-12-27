import { assertValidVersion, fetchAssetJson, optionalString } from '../assets';
import type { ToolContext } from '../types';

interface DocsIndexShape {
  versions: string[];
  latest: string;
}

export async function recommendArchitecture(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const useCase = optionalString(args.use_case) ?? 'streamable http MCP server';
  const index = await fetchAssetJson<DocsIndexShape>(ctx, 'webmcp-search-index.json');
  const version = assertValidVersion(args.version, index.versions, index.latest);
  const needsAuth = args.needs_auth === true;
  const runsLocally = args.runs_locally === true;
  const existingWebApp = args.existing_web_app === true;
  const needsBrowserWebmcp = args.needs_browser_webmcp === true;
  const lower = useCase.toLowerCase();

  let recipe = 'http-axum';
  let architecture = 'Stateless Streamable HTTP MCP server on Axum (POST /mcp, protocol 2026-07-28).';
  const reasoning: string[] = [];

  if (/client|consume|connect to (an )?mcp server/.test(lower) && !/http server|web service/.test(lower)) {
    recipe = 'client-stdio';
    architecture = 'Rust MCP client using ClientHandler + StdioTransport (swap to Streamable HTTP for remote servers).';
    reasoning.push('The use case describes acting as an MCP client rather than exposing a server.');
  } else if (existingWebApp) {
    recipe = 'byo-axum';
    architecture = 'Mount MCP routes into the existing Axum app with mcp_routes_without_fallback() + McpMountOptions.';
    reasoning.push('Existing web app: mount MCP alongside existing routes instead of creating a second server.');
    reasoning.push('Use byo-actix if the existing app is Actix-web.');
  } else if (needsBrowserWebmcp) {
    recipe = 'webmcp-bridge';
    architecture = 'Register browser tools with WebMCP JS and call a same-origin Streamable HTTP /mcp endpoint via fetch.';
    reasoning.push('Browser/WebMCP tools should be plain browser JS with same-origin HTTP calls; no WASM required.');
    reasoning.push('Back the bridge with http-axum (or your existing MCP endpoint).');
  } else if (/cloudflare|\bworkers?\b|\bedge\b|serverless|\bwasm\b/.test(lower)) {
    recipe = 'cloudflare-worker';
    architecture = 'Runtime-free MCP server on Cloudflare Workers using rust-mcp-cloudflare, cf, and Vite.';
    reasoning.push('Cloudflare Workers run the stateless server as wasm without a Tokio runtime or a long-lived process.');
  } else if (runsLocally || /\bstdio\b|local|cli|desktop|file|filesystem/.test(lower)) {
    recipe = 'stdio-server';
    architecture = 'Stateless stdio MCP server with typed tools, tool_box! dispatch, and ServerHandler.';
    reasoning.push('Local/CLI/desktop integration is best served over stdio launched by the host.');
  } else {
    reasoning.push('Remote/web MCP servers should use stateless Streamable HTTP; Axum is the primary turnkey backend.');
    reasoning.push('Use http-actix if the project already uses Actix-web.');
  }
  if (needsAuth) {
    reasoning.push('Add OAuth/token verification in the Rust server (see docs/auth); never embed tokens in browser scripts.');
  }

  return JSON.stringify(
    {
      version,
      use_case: useCase,
      recommended_recipe: recipe,
      architecture,
      reasoning,
      recipe_ids: Array.from(new Set([recipe, ...(recipe === 'webmcp-bridge' ? ['http-axum'] : [])])),
      next_tools: ['list_recipes', 'scaffold_project', 'get_client_config'],
      next_steps: [
        `Call list_recipes with version="${version}" to inspect "${recipe}".`,
        `Call scaffold_project({ recipe_id: "${recipe}", name: "my-mcp" }).`,
        'Write the returned files[] to disk and run commands[].',
      ],
      docs_links: [
        `${ctx.baseUrl}docs/http-backends/axum`,
        `${ctx.baseUrl}docs/http-backends/actix`,
        ...(version === index.latest ? [`${ctx.baseUrl}docs/http-backends/cloudflare-workers`] : []),
        `${ctx.baseUrl}docs/auth/overview`,
      ],
    },
    null,
    2,
  );
}
