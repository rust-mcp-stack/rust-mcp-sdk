import React from 'react';
import Link from '@docusaurus/Link';
import styles from './styles.module.css';

type Adapter = {
  name: string;
  crate: string;
  note: string;
  accent: string;
  to: string;
};

const adapters: Adapter[] = [
  { name: 'Axum', crate: 'rust-mcp-axum', note: 'Turnkey & BYO', accent: '#0072e5', to: '/docs/http-backends/axum' },
  { name: 'Actix Web', crate: 'rust-mcp-actix', note: 'Turnkey & BYO', accent: '#6f42c1', to: '/docs/http-backends/actix' },
  { name: 'Warp', crate: 'rust-mcp-warp', note: 'Turnkey & BYO', accent: '#0ea5e9', to: '/docs/http-backends/warp' },
  { name: 'Rocket', crate: 'rust-mcp-rocket', note: 'Turnkey & BYO', accent: '#ef4444', to: '/docs/http-backends/rocket' },
  { name: 'Poem', crate: 'rust-mcp-poem', note: 'Turnkey & BYO', accent: '#f59e0b', to: '/docs/http-backends/poem' },
  { name: 'Cloudflare Workers', crate: 'rust-mcp-cloudflare', note: 'Runtime-free wasm', accent: '#f38020', to: '/docs/http-backends/cloudflare-workers' },
  { name: 'BYO Server', crate: 'mcp_routes / mcp_scope', note: 'Mount in your app', accent: '#10b981', to: '/docs/http-backends/byo-server' },
  { name: 'Custom HTTP', crate: 'mcp_http core', note: 'Bring your own framework', accent: '#64748b', to: '/docs/http-backends/custom-framework-integration' },
];

type CSSPropertiesWithVars = React.CSSProperties & {
  '--adapter-accent'?: string;
};

export default function AdapterGrid() {
  return (
    <section className={styles.section} aria-labelledby="adapter-grid-title">
      <div className="container">
        <h2 id="adapter-grid-title" className={styles.title}>
          Works with your stack
        </h2>
        <p className={styles.subtitle}>
          Drop MCP into the HTTP stack you already run, or deploy runtime-free on Cloudflare Workers.
        </p>
        <div className={styles.grid}>
          {adapters.map((adapter) => (
            <Link
              key={adapter.name}
              className={styles.card}
              to={adapter.to}
              style={{ '--adapter-accent': adapter.accent } as CSSPropertiesWithVars}
            >
              <span className={styles.name}>{adapter.name}</span>
              <span className={styles.crate}>{adapter.crate}</span>
              <span className={styles.note}>{adapter.note}</span>
            </Link>
          ))}
        </div>
      </div>
    </section>
  );
}
