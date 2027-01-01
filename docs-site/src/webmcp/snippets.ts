export interface SnippetEntry {
  title: string;
  language: string;
  code: string;
  notes: string[];
  recipe?: string;
}

const snippets: Record<string, SnippetEntry> = {
  mcp_tool: {
    title: 'Define a typed MCP tool with #[mcp_tool]',
    language: 'rust',
    code: `use rust_mcp_sdk::{
    macros::{mcp_tool, JsonSchema},
    schema::{schema_utils::CallToolError, CallToolResult, TextContent},
};

#[mcp_tool(
    name = "sum",
    title = "Sum of Two Integers",
    description = "Adds two integers and returns the result",
    read_only_hint = true,
    idempotent_hint = true,
    open_world_hint = false,
    destructive_hint = false
)]
#[derive(Debug, ::serde::Deserialize, ::serde::Serialize, JsonSchema)]
pub struct SumTool {
    /// The first addend.
    pub a: i32,
    /// The second addend.
    pub b: i32,
}

impl SumTool {
    pub fn call_tool(&self) -> Result<CallToolResult, CallToolError> {
        Ok(CallToolResult::text_content(vec![TextContent::from(
            (self.a + self.b).to_string(),
        )]))
    }
}`,
    notes: [
      'Struct fields become the input schema; doc comments become parameter descriptions.',
      'Use read_only_hint/destructive_hint/idempotent_hint/open_world_hint to describe behavior.',
    ],
    recipe: 'stdio-server',
  },
  tool_box: {
    title: 'Register and dispatch tools with tool_box!',
    language: 'rust',
    code: `use rust_mcp_sdk::tool_box;
use crate::tools::{SayHelloTool, SumTool};

tool_box!(AppTools, [SayHelloTool, SumTool]);

// In ServerHandler::handle_list_tools_request:
//   Ok(ListToolsResult { tools: AppTools::tools(), cache_scope: ListToolsResultCacheScope::Private, result_type: ResultType::COMPLETE.to_string(), ttl_ms: 0, meta: None, next_cursor: None })

// In ServerHandler::handle_call_tool_request:
let tool = AppTools::try_from(params).map_err(CallToolError::new)?;
match tool {
    AppTools::SayHelloTool(t) => t.call_tool().map(|r| r.into()),
    AppTools::SumTool(t) => t.call_tool().map(|r| r.into()),
}`,
    notes: ['tool_box! generates listing, deserialization, and name-based dispatch.'],
    recipe: 'stdio-server',
  },
  stdio_server: {
    title: 'Run a server over stdio',
    language: 'rust',
    code: `use rust_mcp_sdk::{
    error::SdkResult,
    mcp_server::{server_runtime, McpServerOptions, ToMcpServerHandler},
    StdioTransport, TransportOptions,
};

#[tokio::main]
async fn main() -> SdkResult<()> {
    let transport = StdioTransport::new(TransportOptions::default())?;
    let server = server_runtime::create_server(McpServerOptions {
        server_details,
        transport,
        handler: AppHandler {}.to_mcp_server_handler(),
        message_observer: None,
    });
    server.start().await
}`,
    notes: ['Use stdio for local desktop/agent-host servers.', 'Protocol version is declared per request in v2; there is no initialize handshake.'],
    recipe: 'stdio-server',
  },
  streamable_http: {
    title: 'Stateless Streamable HTTP server with Axum',
    language: 'rust',
    code: `use rust_mcp_axum::{create_axum_server, AxumServerOptions};

let server = create_axum_server(
    server_details,
    AppHandler.to_mcp_server_handler(),
    AxumServerOptions {
        host: "127.0.0.1".into(),
        health_endpoint: Some("/health".into()),
        ..Default::default()
    },
);
server.start().await?;`,
    notes: ['Exposes POST /mcp for protocol 2026-07-28.', 'For Actix, Warp, Rocket, or Poem use their rust-mcp-* adapter and create_*_server factory.'],
    recipe: 'http-axum',
  },
  axum_embed: {
    title: 'Mount MCP in an existing Axum app',
    language: 'rust',
    code: `use rust_mcp_axum::{McpMountOptions, mcp_routes_without_fallback};
use axum::{routing::get, Router};

let http_handler = McpHttpHandler::new(None, vec![], None);
let mount_opts = McpMountOptions {
    streamable_http_endpoint: "/mcp".into(),
    sse_endpoint: "/sse".into(),
    sse_messages_endpoint: "/messages".into(),
    health_endpoint: Some("/health".into()),
    ..Default::default()
};

let app = Router::new()
    .route("/api/hello", get(|| async { "Hello!" }))
    .fallback(|| async { (axum::http::StatusCode::NOT_FOUND, "not found") })
    .merge(mcp_routes_without_fallback(state, &mount_opts, http_handler));`,
    notes: [
      'Build McpAppState::new(server_details, handler) or include active_listen_streams, listen_hub, and max_listen_streams when using a struct literal.',
      'Use mcp_routes_without_fallback to keep the host fallback; mcp_routes installs its own 404 fallback.',
    ],
    recipe: 'byo-axum',
  },
  actix_embed: {
    title: 'Mount MCP in an existing Actix app',
    language: 'rust',
    code: `use rust_mcp_actix::{mcp_scope, McpMountOptions};
use actix_web::{web, App, HttpServer};

let mount_opts = McpMountOptions {
    streamable_http_endpoint: "/mcp".into(),
    health_endpoint: Some("/health".into()),
    ..Default::default()
};

HttpServer::new(move || {
    App::new()
        .service(web::scope("/api").route("", web::get().to(|| async { "custom-api" })))
        .service(mcp_scope(state.clone(), http_handler.clone(), &mount_opts))
})
.bind("127.0.0.1:8080")?
.run()
.await`,
    notes: ['McpHttpHandler must be shared via Arc in Actix.', 'Use mcp_configure instead of mcp_scope to keep the host 404 handler in control.'],
  },
  client_stdio: {
    title: 'Minimal stdio MCP client',
    language: 'rust',
    code: `use rust_mcp_sdk::{
    mcp_client::{client_runtime, ClientHandler, McpClientOptions, ToMcpClientHandler},
    *,
};

struct MyClientHandler;
#[async_trait::async_trait]
impl ClientHandler for MyClientHandler {}

let transport = StdioTransport::create_with_server_launch(
    "npx",
    vec!["-y".into(), "@modelcontextprotocol/server-everything@latest".into()],
    None,
    TransportOptions::default(),
)?;

let client = client_runtime::create_client(McpClientOptions::new(
    client_details,
    transport,
    MyClientHandler {}.to_mcp_client_handler(),
));
client.clone().start().await?;
client.request_discover(Default::default()).await?;
let tools = client.request_tool_list(None).await?.tools;`,
    notes: ['Use request_tool_call(CallToolRequestParams { name, arguments, .. }) to invoke tools.'],
    recipe: 'client-stdio',
  },
  oauth: {
    title: 'OAuth-protected server notes',
    language: 'rust',
    code: `// rust-mcp-sdk 2.x supports OAuth for servers via rust-mcp-extra and the
// auth feature. Keep token verification in the Rust server; never embed
// secrets in browser/WebMCP scripts.
//
// See docs:
//   https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/auth/overview
//   https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/auth/server-auth/token-verification`,
    notes: ['Start from http-axum and add token verification / auth provider config.', 'Use same-origin cookies or BFF for browser-facing endpoints.'],
    recipe: 'http-axum',
  },
  tasks: {
    title: 'Tasks and long-running operations',
    language: 'rust',
    code: `// See the SDK docs for tasks and MCP 2026-07-28 request lifecycle:
//   https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/tutorials/mrtr-input-required
//   https://rust-mcp-stack.github.io/rust-mcp-sdk/docs/servers/tools`,
    notes: ['Tasks are documented in the versioned docs; fetch the pages for full examples.'],
  },
  webmcp_bridge: {
    title: 'Register tools with WebMCP and forward to /mcp',
    language: 'javascript',
    code: `async function callTool(endpoint, name, args) {
  const res = await fetch(endpoint, {
    method: "POST",
    headers: { "content-type": "application/json", accept: "application/json, text/event-stream" },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: crypto.randomUUID(),
      method: "tools/call",
      params: { name, arguments: args ?? {} },
    }),
  });
  if (!res.ok) throw new Error("MCP HTTP " + res.status);
  const text = await res.text();
  const type = res.headers.get("content-type") || "";
  const payload = type.includes("text/event-stream")
    ? JSON.parse(text.split(/\\r?\\n/).filter((l) => l.startsWith("data:")).map((l) => l.slice(5).trim()).join(""))
    : JSON.parse(text);
  if (payload.error) throw new Error(payload.error.message);
  return payload.result;
}

const tool = {
  name: "say_hello",
  description: "Say hello from the MCP server",
  inputSchema: { type: "object", properties: { name: { type: "string" } } },
  annotations: { readOnlyHint: true },
  execute: (args) => callTool("/mcp", "say_hello", args),
};

if (document.modelContext?.registerTool) document.modelContext.registerTool(tool);
else if (navigator.modelContext?.registerTool) navigator.modelContext.registerTool(tool);
else if (navigator.modelContext?.provideContext) navigator.modelContext.provideContext({ tools: [tool] });`,
    notes: ['Serve the page from the same origin as the MCP endpoint to avoid CORS.', 'Never embed auth tokens in browser JS.'],
    recipe: 'webmcp-bridge',
  },
};

export function getSnippet(topic: string): SnippetEntry | undefined {
  const key = topic.trim().toLowerCase().replace(/[-\s]+/g, '_');
  return snippets[key];
}

export function listSnippetTopics(): string[] {
  return Object.keys(snippets);
}
