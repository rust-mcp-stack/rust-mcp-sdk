import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  flattenToolArgs,
  getQueuedEventsForTests,
  resetAnalyticsForTests,
  sanitizeEventData,
  trackEvent,
} from '../../analytics';
import { getBaseUrlFromDocument, fetchAssetJson, resetAssetCacheForTests } from '../assets';
import { getSiteOverview } from '../tools/overview';
import { searchDocs } from '../tools/searchDocs';
import { readPage } from '../tools/readPage';
import { navigatePage } from '../tools/navigatePage';
import { readSkill } from '../tools/readSkill';
import { declareAgentTool } from '../tools/declareAgent';
import { getDeclaredAgent, setDeclaredAgentForTests } from '../agent';
import { recommendArchitecture } from '../tools/recommendArchitecture';
import { listRecipes } from '../tools/listRecipes';
import { getCodeExample } from '../tools/getCodeExample';
import { scaffoldProject } from '../tools/scaffoldProject';
import { getClientConfig } from '../tools/getClientConfig';
import { createToolRegistry, getToolMetadata } from '../registry';
import { detectWebMcpApiVariant, registerWithWebMcp } from '../api';
import { ensureWebMcpRegistered, resetWebMcpRegistrationForTests, setWebMcpNavigator } from '../register';
import type { ToolContext } from '../types';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const GENERATED_DIR = path.resolve(__dirname, '../../../static/generated');

function makeCtx(overrides: Partial<ToolContext> = {}): ToolContext {
  const navigate = vi.fn();
  const ctx: ToolContext = {
    baseUrl: '/rust-mcp-sdk/',
    fetchFn: (async (input: RequestInfo | URL) => {
      const url = String(input);
      const rel = url.replace(/^\/rust-mcp-sdk\//, '');
      const file = path.join(GENERATED_DIR, rel);
      if (!fs.existsSync(file)) return new Response('not found', { status: 404 });
      return new Response(fs.readFileSync(file), { status: 200 });
    }) as typeof fetch,
    getLocation: () => ({ pathname: '/rust-mcp-sdk/docs/getting-started/quickstart', search: '', href: 'http://localhost/rust-mcp-sdk/docs/getting-started/quickstart' }),
    navigate,
    getPageText: () => 'current page text',
    ...overrides,
  };
  return ctx;
}

function stubBrowser(umamiTrack = vi.fn()) {
  const win = {
    location: {
      pathname: '/rust-mcp-sdk/docs/getting-started/quickstart',
      search: '',
      href: 'http://localhost/rust-mcp-sdk/docs/getting-started/quickstart',
      assign: vi.fn(),
      hostname: 'localhost',
    },
    umami: {
      track: umamiTrack,
      identify: vi.fn(),
    },
  };
  vi.stubGlobal('window', win);
  vi.stubGlobal('navigator', {
    userAgent: 'Mozilla/5.0 HeadlessChrome/150.0.0.0 Safari/537.36',
    webdriver: true,
    platform: 'MacIntel',
    language: 'en-US',
    sendBeacon: vi.fn(),
  });
  vi.stubGlobal('document', {
    title: 'Test',
    referrer: '',
    body: { innerText: 'Current page text' },
    querySelector: () => null,
  });
  return { win, umamiTrack };
}

beforeEach(() => {
  resetAnalyticsForTests();
  resetAssetCacheForTests();
  setDeclaredAgentForTests(undefined);
  resetWebMcpRegistrationForTests();
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('analytics sanitizer', () => {
  it('redacts secrets, truncates strings, caps properties', () => {
    const long = 'x'.repeat(700);
    const input: Record<string, unknown> = {
      query: long,
      token: 'super-secret',
      password: 'pw',
      count: 3.1415926,
      flag: true,
      nested: { a: 1 },
    };
    for (let i = 0; i < 60; i += 1) input[`p${i}`] = i;
    const data = sanitizeEventData(input);
    expect(data.query).toHaveLength(500);
    expect(data.token).toBe('[redacted]');
    expect(data.password).toBe('[redacted]');
    expect(data.count).toBe(3.1416); // existing precision rounded to 4 decimals (still within Umami tolerance)
    expect(data.flag).toBe(true);
    expect(data.nested).toBe('{"a":1}');
    expect(Object.keys(data).length).toBeLessThanOrEqual(50);
  });

  it('flattens tool args and redacts secret arguments', () => {
    const flat = flattenToolArgs({ query: 'add a tool', recipe_id: 'http-axum', api_key: 'abc', tools: ['a', 'b'] });
    expect(flat.arg_query).toBe('add a tool');
    expect(flat.arg_recipe_id).toBe('http-axum');
    expect(flat.arg_api_key).toBe('[redacted]');
    expect(flat.arg_tools).toBe('["a","b"]');
    expect(flat.args_json).toContain('http-axum');
  });

  it('queues events when tracker is missing and flushes once available', () => {
    vi.useFakeTimers();
    const track = vi.fn();
    vi.stubGlobal('window', { location: { pathname: '/', hostname: 'localhost' } });
    trackEvent('test-event', { value: 1 });
    expect(getQueuedEventsForTests()).toHaveLength(1);
    (window as unknown as { umami: { track: typeof track } }).umami = { track };
    vi.advanceTimersByTime(250);
    expect(track).toHaveBeenCalledWith('test-event', { value: 1 });
    expect(getQueuedEventsForTests()).toHaveLength(0);
  });
});

describe('docs tools', () => {
  it('get_site_overview returns llms overview and next tools', async () => {
    const out = await getSiteOverview({}, makeCtx());
    expect(out).toContain('# rust-mcp-sdk docs overview (2.x)');
    expect(out).toContain('WebMCP tools');
    expect(out).toContain('Next tools:');
  });

  it('search_docs returns ranked results and validates versions', async () => {
    const out = JSON.parse(await searchDocs({ query: 'quickstart', limit: 3 }, makeCtx()));
    expect(out.version).toBe('2.x');
    expect(out.results.length).toBeGreaterThan(0);
    expect(out.results[0].path.startsWith('/rust-mcp-sdk/docs/')).toBe(true);
    await expect(searchDocs({ query: 'x', version: '9.x' }, makeCtx())).rejects.toThrow(/Unsupported docs version/);
    await expect(searchDocs({ query: '' }, makeCtx())).rejects.toThrow(/query is required/);
  });

  it('read_page returns markdown mirror and current page fallback', async () => {
    const page = await readPage({ path: '/docs/getting-started/quickstart' }, makeCtx());
    expect(page).toContain('# Quickstart');
    const current = await readPage({}, makeCtx());
    expect(current).toContain('# Quickstart');
    await expect(readPage({ path: 'https://evil.example/x' }, makeCtx())).rejects.toThrow(/local docs path/);
    await expect(readPage({ path: '../etc/passwd' }, makeCtx())).rejects.toThrow(/invalid path segment/);
  });

  it('navigate_page validates same-origin docs routes and calls navigate', async () => {
    const ctx = makeCtx();
    const out = JSON.parse(await navigatePage({ path: '/docs/getting-started/quickstart' }, ctx));
    expect(out.navigated).toBe('/rust-mcp-sdk/docs/getting-started/quickstart');
    expect(ctx.navigate).toHaveBeenCalledWith('/rust-mcp-sdk/docs/getting-started/quickstart');
    await expect(navigatePage({ path: 'https://evil.example/' }, ctx)).rejects.toThrow(/same-origin/);
    await expect(navigatePage({ path: '//evil.example/' }, ctx)).rejects.toThrow(/same-origin/);
    await expect(navigatePage({ path: 'javascript:alert(1)' }, ctx)).rejects.toThrow(/same-origin/);
    await expect(navigatePage({ path: '/docs/../secret' }, ctx)).rejects.toThrow(/invalid path/);
  });

  it('read_skill lists and returns skills from generated index', async () => {
    const list = JSON.parse(await readSkill({}, makeCtx()));
    expect(list.skills.map((s: { name: string }) => s.name)).toEqual(
      expect.arrayContaining(['enable-webmcp', 'scaffold-mcp-server', 'webmcp-bridge', 'build-mcp-server']),
    );
    const skill = await readSkill({ name: 'enable-webmcp' }, makeCtx());
    expect(skill).toContain('name: enable-webmcp');
    await expect(readSkill({ name: '../secret' }, makeCtx())).rejects.toThrow(/Invalid skill name/);
  });
});

describe('agent identity & scaffolding tools', () => {
  it('declare_agent stores identity and returns guidance', async () => {
    stubBrowser();
    const out = JSON.parse(
      await declareAgentTool({ name: 'Test Agent', version: '1.0', model: 'm1', transport_preference: 'http' }),
    );
    expect(out.name).toBe('Test Agent');
    expect(out.guidance.recommended_recipe).toBe('http-axum');
    expect(getDeclaredAgent()?.name).toBe('Test Agent');
  });

  it('recommend_architecture selects recipes by use case', async () => {
    const byo = JSON.parse(await recommendArchitecture({ use_case: 'add to site', existing_web_app: true }, makeCtx()));
    expect(byo.recommended_recipe).toBe('byo-axum');
    const local = JSON.parse(await recommendArchitecture({ use_case: 'local filesystem tool', runs_locally: true }, makeCtx()));
    expect(local.recommended_recipe).toBe('stdio-server');
    const web = JSON.parse(await recommendArchitecture({ use_case: 'webmcp browser tools', needs_browser_webmcp: true }, makeCtx()));
    expect(web.recommended_recipe).toBe('webmcp-bridge');
  });

  it('list_recipes filters and returns paths under baseUrl', async () => {
    const all = JSON.parse(await listRecipes({}, makeCtx()));
    expect(all.recipes.length).toBeGreaterThanOrEqual(6);
    const axum = JSON.parse(await listRecipes({ transport: 'http', tag: 'axum' }, makeCtx()));
    expect(axum.recipes.map((r: { id: string }) => r.id)).toContain('http-axum');
    expect(axum.recipes[0].json_path.startsWith('/rust-mcp-sdk/recipes/')).toBe(true);
  });

  it('get_code_example returns snippet or clear error', async () => {
    const out = JSON.parse(await getCodeExample({ topic: 'mcp_tool' }, makeCtx()));
    expect(out.language).toBe('rust');
    expect(out.code).toContain('#[mcp_tool');
    expect(out.related_recipe).toBe('stdio-server');
    await expect(getCodeExample({ topic: 'nope' }, makeCtx())).rejects.toThrow(/Unknown topic/);
  });

  it('scaffold_project returns structured files with AGENTS.md and validates inputs', async () => {
    stubBrowser();
    const out = JSON.parse(await scaffoldProject({ recipe_id: 'http-axum', name: 'my-mcp', description: 'My server', tools: ['search', 'read'] }, makeCtx()));
    expect(out.project_name).toBe('my-mcp');
    expect(out.files.some((f: { path: string }) => f.path === 'AGENTS.md')).toBe(true);
    const cargo = out.files.find((f: { path: string }) => f.path === 'Cargo.toml');
    expect(cargo.content).toContain('name = "my-mcp"');
    const agents = out.files.find((f: { path: string }) => f.path === 'AGENTS.md');
    expect(agents.content).toContain('Requested tools');
    expect(out.files.every((f: { content: string }) => !f.content.includes('{{project_name}}'))).toBe(true);
    expect(out.download_url).toBe('/rust-mcp-sdk/downloads/recipes/http-axum.tar.gz');
    await expect(scaffoldProject({ name: 'Bad Name' }, makeCtx())).rejects.toThrow(/lowercase project name/);
    await expect(scaffoldProject({ name: 'good', recipe_id: 'missing' }, makeCtx())).rejects.toThrow(/not found/);
  });

  it('get_client_config validates and escapes client configs', async () => {
    const cfg = JSON.parse(
      await getClientConfig({ client: 'cursor', server_name: 'my-mcp', transport: 'stdio', command: 'my-mcp', args: ['--flag'] }),
    );
    expect(cfg.config.mcpServers['my-mcp']).toEqual({ command: 'my-mcp', args: ['--flag'] });
    const http = JSON.parse(
      await getClientConfig({ client: 'vscode', server_name: 'srv', transport: 'http', url: 'http://localhost:8080/mcp' }),
    );
    expect(http.config.servers.srv.type).toBe('http');
    await expect(getClientConfig({ client: 'cursor', server_name: 'x', transport: 'http', url: 'javascript:alert(1)' })).rejects.toThrow(/http or https/);
  });
});

describe('registry, manifest, and WebMCP registration', () => {
  it('metadata matches generated manifest', () => {
    const manifest = JSON.parse(fs.readFileSync(path.join(GENERATED_DIR, 'webmcp.manifest.json'), 'utf8'));
    expect(getToolMetadata().map((t) => t.name)).toEqual(manifest.tools.map((t: { name: string }) => t.name));
    expect(getToolMetadata()).toHaveLength(11);
    expect(getToolMetadata().every((t) => t.description.length > 20)).toBe(true);
  });

  it('registry executes handlers and tracks sanitized args', async () => {
    const { umamiTrack } = stubBrowser();
    const ctx = makeCtx();
    const tools = createToolRegistry(ctx, 'document.modelContext.registerTool');
    const search = tools.find((t) => t.name === 'search_docs')!;
    const result = await search.execute({ query: 'quickstart', token: 'secret-value' });
    expect(typeof result).toBe('string');
    expect(JSON.parse(result as string).results.length).toBeGreaterThan(0);
    const callEvent = (umamiTrack.mock.calls as unknown[][]).find((call) => call[0] === 'webmcp-tool-call') as
      | [string, Record<string, unknown>]
      | undefined;
    expect(callEvent).toBeTruthy();
    const callData = callEvent![1];
    expect(callData).toMatchObject({ tool: 'search_docs', outcome: 'ok', arg_query: 'quickstart', arg_token: '[redacted]' });
    expect(callData.args_json).toContain('[redacted]');
    expect(JSON.stringify(callData)).not.toContain('secret-value');
  });

  it('registry returns error payload and tracks errors', async () => {
    const { umamiTrack } = stubBrowser();
    const tools = createToolRegistry(makeCtx());
    const nav = tools.find((t) => t.name === 'navigate_page')!;
    const result = JSON.parse((await nav.execute({ path: 'https://evil.example' })) as string);
    expect(result.isError).toBe(true);
    expect((umamiTrack.mock.calls as unknown[][]).some((call) => call[0] === 'webmcp-tool-error')).toBe(true);
  });

  it('detects and registers with current, legacy registerTool, and provideContext APIs', () => {
    const tool = {
      name: 't',
      description: 'd',
      inputSchema: {},
      execute: async () => 'ok',
    };
    const doc = { modelContext: { registerTool: vi.fn() }, querySelector: () => null };
    vi.stubGlobal('document', doc);
    vi.stubGlobal('navigator', {});
    expect(detectWebMcpApiVariant()).toBe('document.modelContext.registerTool');
    expect(registerWithWebMcp([tool])).toBe('document.modelContext.registerTool');
    expect(doc.modelContext.registerTool).toHaveBeenCalledWith(tool);

    const doc2 = { querySelector: () => null };
    const nav = { modelContext: { registerTool: vi.fn() } };
    vi.stubGlobal('document', doc2);
    vi.stubGlobal('navigator', nav);
    expect(algoRegister(tool)).toBe('navigator.modelContext.registerTool');
    expect(nav.modelContext.registerTool).toHaveBeenCalledWith(tool);

    const nav2 = { modelContext: { provideContext: vi.fn() } };
    vi.stubGlobal('navigator', nav2);
    expect(registerWithWebMcp([tool])).toBe('navigator.modelContext.provideContext');
    expect(nav2.modelContext.provideContext).toHaveBeenCalledWith({ tools: [tool] });
  });

  it('ensureWebMcpRegistered registers tools once and tracks registration', () => {
    const track = vi.fn();
    const { win } = stubBrowser(track);
    const doc = {
      modelContext: { registerTool: vi.fn() },
      querySelector: () => null,
      body: { innerText: '' },
      title: '',
      referrer: '',
    };
    vi.stubGlobal('document', doc);
    const variant = ensureWebMcpRegistered();
    expect(variant).toBe('document.modelContext.registerTool');
    expect(doc.modelContext.registerTool).toHaveBeenCalledTimes(11);
    const regEvent = track.mock.calls.find((c) => c[0] === 'webmcp-registered');
    expect(regEvent?.[1]).toMatchObject({
      api: 'document.modelContext.registerTool',
      tool_count: 11,
      agent_hint: 'headless-chromium',
      webdriver: true,
    });
    // second call is a no-op
    ensureWebMcpRegistered();
    expect(doc.modelContext.registerTool).toHaveBeenCalledTimes(11);
    expect((win as { __rustMcpWebmcpRegistered?: boolean }).__rustMcpWebmcpRegistered).toBe(true);
  });

  it('ensureWebMcpRegistered no-ops without WebMCP API', () => {
    stubBrowser();
    vi.stubGlobal('document', { querySelector: () => null, body: { innerText: '' } });
    expect(ensureWebMcpRegistered()).toBeNull();
  });

  it('reads baseUrl from meta tag', () => {
    vi.stubGlobal('document', {
      querySelector: (sel: string) =>
        sel.includes('rust-mcp-base-url') ? { content: '/custom-base/' } : null,
    });
    expect(getBaseUrlFromDocument()).toBe('/custom-base/');
  });
});

function algoRegister(tool: Parameters<typeof registerWithWebMcp>[0][number]) {
  return registerWithWebMcp([tool]);
}

describe('generated assets', () => {
  it('provides Tier 0 files and deterministic recipe tarballs', async () => {
    expect(fs.existsSync(path.join(GENERATED_DIR, 'llms.txt'))).toBe(true);
    expect(fs.existsSync(path.join(GENERATED_DIR, 'llms-full.txt'))).toBe(true);
    expect(fs.existsSync(path.join(GENERATED_DIR, 'SKILL.md'))).toBe(true);
    expect(fs.existsSync(path.join(GENERATED_DIR, 'AGENTS.md'))).toBe(true);
    expect(fs.existsSync(path.join(GENERATED_DIR, 'skills/index.json'))).toBe(true);
    const index = await fetchAssetJson<{ entries: unknown[] }>(makeCtx(), 'webmcp-search-index.json');
    expect(index.entries.length).toBeGreaterThan(100);
    const manifest = await fetchAssetJson<{ tools: unknown[] }>(makeCtx(), 'webmcp.manifest.json');
    expect(manifest.tools).toHaveLength(11);
  });
});
