import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DOCS_SITE = path.resolve(__dirname, '../../..');
const CURRENT_DOC = path.join(DOCS_SITE, 'docs', 'http-backends', 'cloudflare-workers.mdx');
const VERSIONED_DOC = path.join(
  DOCS_SITE,
  'versioned_docs',
  'version-2.x',
  'http-backends',
  'cloudflare-workers.mdx',
);

describe('Cloudflare Workers production security docs', () => {
  it('keeps the served 2.x versioned copy in sync with docs/', () => {
    expect(fs.readFileSync(VERSIONED_DOC, 'utf8')).toBe(fs.readFileSync(CURRENT_DOC, 'utf8'));
  });

  it('documents explicit CORS/DNS defaults, bindings, and JWT auth hook wiring', () => {
    const doc = fs.readFileSync(CURRENT_DOC, 'utf8');
    for (const expected of [
      '## Production security',
      'CorsConfig::default()` fails closed',
      'CorsOrigins::List',
      'DnsRebindingConfig',
      'bindings.secret()',
      'handle_streaming_with_auth_hook',
      'JwtVerifierConfig::new',
      'features = ["jwt"]',
      'Vary: Origin',
      'tasks-*',
    ]) {
      expect(doc, `missing docs content: ${expected}`).toContain(expected);
    }
  });
});
