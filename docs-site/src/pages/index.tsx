import React from 'react';
import { useHistory } from '@docusaurus/router';
import Layout from '@theme/Layout';
import Link from '@docusaurus/Link';
import CodeBlock from '@theme/CodeBlock';
import AdapterGrid from '@site/src/components/AdapterGrid';
import styles from './index.module.css';

type CSSPropertiesWithVars = React.CSSProperties & {
  '--feature-accent'?: string;
};

const features = [
  {
    title: '100% Conformance',
    emoji: '🎯',
    tag: 'Tier 1',
    accent: '#10b981',
    description: 'Passes the official server and client MCP conformance tests for protocol 2026-07-28.',
  },
  {
    title: 'All Transports',
    emoji: '🔌',
    tag: 'Stdio · HTTP · SSE',
    accent: '#0072e5',
    description: 'Stdio, stateless Streamable HTTP, and legacy SSE compatibility. One handler works across all transports.',
  },
  {
    title: 'Framework Agnostic',
    emoji: '🧩',
    tag: 'Multi-backend',
    accent: '#6f42c1',
    description: 'Native Axum, Actix, Warp, Rocket, Poem, and Cloudflare Workers integrations, plus BYO-server mode.',
  },
  {
    title: 'Production Ready',
    emoji: '🏭',
    tag: 'Secure by default',
    accent: '#ef4444',
    description: 'DNS rebinding protection, health checks, OAuth 2.1, TLS, and SEP-2549 response caching.',
  },
  {
    title: 'Powerful Macros',
    emoji: '✨',
    tag: 'Type-safe',
    accent: '#f59e0b',
    description: 'mcp_tool, tool_box!, mcp_elicit - generate MCP schemas directly from your Rust structs.',
  },
  {
    title: 'Open & Free',
    emoji: '🦀',
    tag: 'MIT licensed',
    accent: '#f38020',
    description: 'MIT licensed. Part of the rust-mcp-stack ecosystem with rust-mcp-filesystem and mcp-discovery.',
  },
];

function Feature({ emoji, title, tag, accent, description }: { emoji: string; title: string; tag: string; accent: string; description: string }) {
  return (
    <Link
      className={styles.featureCard}
      to="/docs/getting-started/welcome"
      style={{ '--feature-accent': accent } as CSSPropertiesWithVars}
    >
      <div className={styles.featureTop}>
        <span className={styles.featureBadge} aria-hidden="true">{emoji}</span>
        <span className={styles.featureTag}>{tag}</span>
      </div>
      <h3 className={styles.featureTitle}>{title}</h3>
      <p className={styles.featureDescription}>{description}</p>
    </Link>
  );
}

export default function Home() {
  return (
    <Layout title="Rust MCP SDK" description="A high-performance, asynchronous Rust toolkit for building MCP servers and clients.">
      {/* Hero */}
      <header className="hero" style={{ }}>
        <div className="container">
          <img src="img/rust-mcp-sdk.png" width={148} className="hero__logo" alt="Rust MCP SDK" />
          <h1 className="hero__title" style={{ fontSize: 'clamp(2rem, 5vw, 3.5rem)' }}>
            Rust MCP SDK
          </h1>
          <p className="hero__subtitle" style={{ fontSize: '1.125rem', maxWidth: '640px' }}>
            A high-performance, asynchronous Rust toolkit for building MCP servers and clients.
            Focus on your application logic - we handle the protocol, transports, and the rest.
          </p>
          <div className="hero__buttons">
            <Link className="button button--primary" to="/docs/getting-started/quickstart">
              Get Started →
            </Link>
            <Link className="button button--secondary" to="/docs/getting-started/welcome">
              Learn More
            </Link>
          </div>
          <div style={{ marginTop: '2rem', display: 'flex', gap: '8px', justifyContent: 'center', flexWrap: 'wrap' }}>
            <img alt="crates.io" src="https://img.shields.io/crates/v/rust-mcp-sdk?style=flat-square&logo=rust&color=FE965D" height="20" />
            <img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-rust_mcp_SDK-0ECDAB?style=flat-square&logo=docs.rs" height="20" />
            <img alt="CI" src="https://img.shields.io/github/actions/workflow/status/rust-mcp-stack/rust-mcp-sdk/ci.yml?style=flat-square" height="20" />
          </div>
        </div>
      </header>

      {/* Features */}
      <main style={{ padding: '64px 0' }}>
        <div className="container">
          <h2 style={{ textAlign: 'center', fontSize: '1.5rem', fontWeight: 700, marginBottom: '3rem' }}>
            Everything you need for MCP in Rust
          </h2>
          <div className={styles.featureGrid}>
            {features.map((props, idx) => (
              <Feature key={idx} {...props} />
            ))}
          </div>
        </div>
      </main>

      <AdapterGrid />

      {/* Quickstart snippet */}
      <div style={{ background: 'var(--ifm-background-surface-color)', padding: '64px 0' }}>
        <div className="container" style={{ maxWidth: '720px' }}>
          <h2 style={{ textAlign: 'center', fontSize: '1.5rem', fontWeight: 700, marginBottom: '1.5rem' }}>
            Build an MCP server in 3 steps
          </h2>
          <CodeBlock language="rust">
{`use async_trait::async_trait;
use rust_mcp_sdk::{
    error::SdkResult,
    macros,
    mcp_server::{server_runtime, McpServerOptions, ServerHandler},
    schema::{
        schema_utils::CallToolError, CallToolRequestParams, CallToolResult, Implementation,
        ListToolsResult, ListToolsResultCacheScope, PaginatedRequestParams, ResultType, RpcError,
        ServerCapabilities, ServerCapabilitiesTools, ServerResult,
    },
    McpServer, RequestContext, ServerDetails, StdioTransport, ToMcpServerHandler, TransportOptions,
};

// Step 1 - Define a tool
#[macros::mcp_tool(name = "say_hello", description = "Returns a friendly greeting")]
#[derive(Debug, ::serde::Deserialize, ::serde::Serialize, macros::JsonSchema)]
pub struct SayHelloTool {}

#[derive(Default)]
struct HelloHandler {}

// Step 2 - Implement the handler
#[async_trait]
impl ServerHandler for HelloHandler {
    async fn handle_list_tools_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: std::sync::Arc<dyn McpServer>,
    ) -> std::result::Result<ListToolsResult, RpcError> {
        Ok(ListToolsResult {
            tools: vec![SayHelloTool::tool()],
            cache_scope: ListToolsResultCacheScope::Private,
            result_type: ResultType::COMPLETE.to_string(),
            ttl_ms: 0,
            meta: None,
            next_cursor: None,
        })
    }

    async fn handle_call_tool_request(
        &self,
        params: CallToolRequestParams,
        _context: &RequestContext,
        _runtime: std::sync::Arc<dyn McpServer>,
    ) -> std::result::Result<ServerResult, CallToolError> {
        if params.name == "say_hello" {
            Ok(ServerResult::from(CallToolResult::text_content(vec![
                "Hello from Rust MCP SDK!".into(),
            ])))
        } else {
            Err(CallToolError::unknown_tool(params.name))
        }
    }
}

// Step 3 - Start the server
#[tokio::main]
async fn main() -> SdkResult<()> {
    let server_details = ServerDetails {
        server_info: Implementation {
            name: "hello-rust-mcp".into(),
            version: "0.1.0".into(),
            title: None,
            description: None,
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities {
            tools: Some(ServerCapabilitiesTools { list_changed: None }),
            ..Default::default()
        },
        meta: None,
        instructions: None,
    };

    let server = server_runtime::create_server(McpServerOptions {
        server_details,
        transport: StdioTransport::new(TransportOptions::default())?,
        handler: HelloHandler {}.to_mcp_server_handler(),
        message_observer: None,
    });
    server.start().await
}`}
          </CodeBlock>
          <div style={{ textAlign: 'center', marginTop: '2rem' }}>
            <Link className="button button--primary" to="/docs/getting-started/quickstart">
              Try the Quickstart →
            </Link>
          </div>
        </div>
      </div>

    </Layout>
  );
}
