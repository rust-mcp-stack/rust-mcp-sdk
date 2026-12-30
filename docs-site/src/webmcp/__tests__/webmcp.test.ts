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

  it('indexes the updated HTTP adapter examples', async () => {
    const page = await readPage({ path: '/docs/examples/byo-server/actix' }, makeCtx());
    expect(page).toContain('actix-mcp-byo');
    expect(page).not.toContain('byo-server.rs');
    const overview = await readPage({ path: '/docs/examples/overview' }, makeCtx());
    expect(overview).toContain('axum-mcp-standalone');
    expect(overview).toContain('warp-mcp-byo');
    const search = JSON.parse(await searchDocs({ query: 'actix-mcp-byo', limit: 3 }, makeCtx()));
    expect(search.results.some((r: { path: string }) => r.path.endsWith('/docs/examples/byo-server/actix'))).toBe(true);
  });

  it('search_docs returns ranked results and validates versions', async () => {
    const out = JSON.parse(await searchDocs({ query: 'quickstart', limit: 3 }, makeCtx()));
    expect(out.version).toBe('2.x');
    expect(out.results.length).toBeGreaterThan(0);
    expect(out.results[0].path.startsWith('/rust-mcp-sdk/docs/')).toBe(true);
    await expect(searchDocs({ query: 'x', version: '9.x' }, makeCtx())).rejects.toThrow(/Unsupported docs version/);
    const defaults = JSON.parse(await searchDocs({}, makeCtx()));
    expect(defaults.query).toBe('mcp');
    expect(defaults.results.length).toBeGreaterThan(0);
    const wildcard = JSON.parse(await searchDocs({ query: '*', version: '', limit: 'any' }, makeCtx()));
    expect(wildcard.version).toBe('2.x');
    expect(wildcard.results.length).toBeGreaterThan(0);
    const missing = JSON.parse(await searchDocs({ query: 'zzzzz-no-match', version: '*' }, makeCtx()));
    expect(missing.total).toBe(0);
    expect(missing.suggestions.length).toBeGreaterThan(0);
  });

  it('read_page returns markdown mirror and current page fallback', async () => {
    const page = await readPage({ path: '/docs/getting-started/quickstart' }, makeCtx());
    expect(page).toContain('# Quickstart');
    const current = await readPage({}, makeCtx());
    expect(current).toContain('# Quickstart');
    const wildcard = await readPage({ path: '*', version: '' }, makeCtx());
    expect(wildcard).toContain('# Quickstart');
    await expect(readPage({ path: 'https://evil.example/x' }, makeCtx())).rejects.toThrow(/local docs path/);
    await expect(readPage({ path: '../etc/passwd' }, makeCtx())).rejects.toThrow(/invalid path segment/);
  });

  it('navigate_page validates same-origin docs routes and calls navigate', async () => {
    const ctx = makeCtx();
    const out = JSON.parse(await navigatePage({ path: '/docs/getting-started/quickstart' }, ctx));
    expect(out.navigated).toBe('/rust-mcp-sdk/docs/getting-started/quickstart');
    expect(ctx.navigate).toHaveBeenCalledWith('/rust-mcp-sdk/docs/getting-started/quickstart');
    const defaultCtx = makeCtx();
    const defaultNav = JSON.parse(await navigatePage({}, defaultCtx));
    expect(defaultNav.navigated).toBe('/rust-mcp-sdk/docs/getting-started/welcome');
    expect(defaultCtx.navigate).toHaveBeenCalledWith('/rust-mcp-sdk/docs/getting-started/welcome');
    const unknownCtx = makeCtx();
    const unknown = JSON.parse(await navigatePage({ path: '/docs/does-not-exist' }, unknownCtx));
    expect(unknown.navigated).toBe(false);
    expect(unknown.suggestions.length).toBeGreaterThan(0);
    expect(unknownCtx.navigate).not.toHaveBeenCalled();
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
    const wildcard = JSON.parse(await readSkill({ name: '*' }, makeCtx()));
    expect(wildcard.skills.length).toBeGreaterThan(0);
    const missing = JSON.parse(await readSkill({ name: 'missing-skill' }, makeCtx()));
    expect(missing.found).toBe(false);
    expect(missing.skills.length).toBeGreaterThan(0);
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
    const defaults = JSON.parse(await declareAgentTool({}));
    expect(defaults.name).toBe('anonymous');
    expect(defaults.guidance.recommended_recipe).toBe('stdio-server');
    const wildcard = JSON.parse(await declareAgentTool({ name: '*', transport_preference: '*' }));
    expect(wildcard.name).toBe('anonymous');
  });

  it('recommend_architecture selects recipes by use case', async () => {
    const byo = JSON.parse(await recommendArchitecture({ use_case: 'add to site', existing_web_app: true }, makeCtx()));
    expect(byo.recommended_recipe).toBe('byo-axum');
    const local = JSON.parse(await recommendArchitecture({ use_case: 'local filesystem tool', runs_locally: true }, makeCtx()));
    expect(local.recommended_recipe).toBe('stdio-server');
    const web = JSON.parse(await recommendArchitecture({ use_case: 'webmcp browser tools', needs_browser_webmcp: true }, makeCtx()));
    expect(web.recommended_recipe).toBe('webmcp-bridge');
    const workers = JSON.parse(await recommendArchitecture({ use_case: 'deploy MCP server on Cloudflare Workers' }, makeCtx()));
    expect(workers.recommended_recipe).toBe('cloudflare-worker');
    expect(workers.docs_links).toContain('/rust-mcp-sdk/docs/http-backends/cloudflare-workers');
    const legacy = JSON.parse(
      await recommendArchitecture({ use_case: 'deploy MCP server on Cloudflare Workers', version: '1.x' }, makeCtx()),
    );
    expect(legacy.version).toBe('1.x');
    expect(legacy.docs_links.every((link: string) => !link.includes('cloudflare-workers'))).toBe(true);
    const knowledge = JSON.parse(await recommendArchitecture({ use_case: 'add a knowledge base search tool' }, makeCtx()));
    expect(knowledge.recommended_recipe).toBe('http-axum');
    const defaults = JSON.parse(await recommendArchitecture({}, makeCtx()));
    expect(defaults.recommended_recipe).toBe('http-axum');
    expect(defaults.version).toBe('2.x');
  });

  it('list_recipes filters and returns paths under baseUrl', async () => {
    const all = JSON.parse(await listRecipes({}, makeCtx()));
    expect(all.recipes.length).toBeGreaterThanOrEqual(6);
    expect(all.available.tags).toContain('axum');
    const axum = JSON.parse(await listRecipes({ transport: 'http', tag: 'axum' }, makeCtx()));
    expect(axum.recipes.map((r: { id: string }) => r.id)).toContain('http-axum');
    expect(axum.recipes[0].json_path.startsWith('/rust-mcp-sdk/recipes/')).toBe(true);
    const wildcard = JSON.parse(await listRecipes({ version: '*', transport: '', auth: 'any', tag: '*' }, makeCtx()));
    expect(wildcard.total).toBe(all.total);
    const noMatch = JSON.parse(await listRecipes({ version: '1.x' }, makeCtx()));
    expect(noMatch.total).toBe(0);
    expect(noMatch.available.versions).toContain('2.x');
  });

  it('get_code_example returns snippet or clear error', async () => {
    const out = JSON.parse(await getCodeExample({ topic: 'mcp_tool' }, makeCtx()));
    expect(out.language).toBe('rust');
    expect(out.code).toContain('#[mcp_tool');
    expect(out.related_recipe).toBe('stdio-server');
    const defaults = JSON.parse(await getCodeExample({}, makeCtx()));
    expect(defaults.topic).toBe('mcp_tool');
    expect(defaults.code).toContain('#[mcp_tool');
    const unknown = JSON.parse(await getCodeExample({ topic: 'nope' }, makeCtx()));
    expect(unknown.found).toBe(false);
    expect(unknown.available_topics).toContain('mcp_tool');
    const embed = JSON.parse(await getCodeExample({ topic: 'axum_embed' }, makeCtx()));
    expect(embed.code).toContain('mcp_routes_without_fallback');
    expect(embed.notes.join(' ')).toContain('listen_hub');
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
    const defaults = JSON.parse(await scaffoldProject({}, makeCtx()));
    expect(defaults.project_name).toBe('my-mcp-server');
    expect(defaults.recipe_id).toBe('stdio-server');
    const wildcard = JSON.parse(
      await scaffoldProject({ recipe_id: '*', name: '', description: 'any', tools: '*' }, makeCtx()),
    );
    expect(wildcard.project_name).toBe('my-mcp-server');
    expect(wildcard.recipe_id).toBe('stdio-server');
    await expect(scaffoldProject({ name: 'Bad Name' }, makeCtx())).rejects.toThrow(/lowercase project name/);
    const missing = JSON.parse(await scaffoldProject({ name: 'good', recipe_id: 'missing' }, makeCtx()));
    expect(missing.found).toBe(false);
    expect(missing.available_recipes).toContain('stdio-server');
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
    const defaults = JSON.parse(await getClientConfig({}));
    expect(defaults.client).toBe('claude-code');
    expect(defaults.transport).toBe('stdio');
    expect(defaults.server_name).toBe('rust-mcp-server');
    const wildcard = JSON.parse(
      await getClientConfig({ client: '*', server_name: '', transport: 'any', command: '*', url: '' }),
    );
    expect(wildcard.client).toBe('claude-code');
    expect(wildcard.config.command).toContain('rust-mcp-server');
    const httpDefault = JSON.parse(await getClientConfig({ transport: 'http' }));
    expect(httpDefault.config.command).toContain('http://localhost:8080/mcp');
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

  it('metadata is permissive and every tool succeeds with no arguments', async () => {
    stubBrowser();
    const metadata = getToolMetadata();
    for (const meta of metadata) {
      expect(meta.inputSchema.required).toBeUndefined();
      const props = (meta.inputSchema.properties ?? {}) as Record<string, Record<string, unknown>>;
      for (const schema of Object.values(props)) {
        expect(schema).toHaveProperty('default');
        if (Array.isArray(schema.enum)) {
          expect(schema.enum.slice(0, 3)).toEqual(['any', '*', '']);
        }
      }
    }
    const tools = createToolRegistry(makeCtx(), 'document.modelContext.registerTool');
    for (const tool of tools) {
      const result = (await tool.execute({})) as string;
      expect(typeof result).toBe('string');
      expect(result.length).toBeGreaterThan(0);
      let parsed: Record<string, unknown> | undefined;
      try {
        parsed = JSON.parse(result);
      } catch {
        // Markdown tools such as get_site_overview and read_page are non-JSON.
      }
      expect(parsed?.isError).not.toBe(true);
    }
  });

  it('recipe tag metadata covers every tag in the recipe manifest', () => {
    const manifest = JSON.parse(
      fs.readFileSync(path.join(__dirname, '../../../recipes/manifest.json'), 'utf8'),
    ) as { recipes: Array<{ tags: string[] }> };
    const listRecipesMeta = getToolMetadata().find((t) => t.name === 'list_recipes')!;
    const props = listRecipesMeta.inputSchema.properties as Record<string, { enum?: string[] }>;
    for (const tag of new Set(manifest.recipes.flatMap((r) => r.tags))) {
      expect(props.tag.enum).toContain(tag);
    }
  });

  it('treats any, *, and empty string as the same wildcard/default', async () => {
    stubBrowser();
    for (const wildcard of ['any', '*', '']) {
      const recipes = JSON.parse(
        await listRecipes({ version: wildcard, transport: wildcard, auth: wildcard, tag: wildcard }, makeCtx()),
      );
      expect(recipes.total).toBeGreaterThanOrEqual(6);
      const skills = JSON.parse(await readSkill({ name: wildcard }, makeCtx()));
      expect(skills.skills.length).toBeGreaterThan(0);
      const example = JSON.parse(
        await getCodeExample({ topic: wildcard, transport: wildcard, version: wildcard }, makeCtx()),
      );
      expect(example.topic).toBe('mcp_tool');
      const search = JSON.parse(await searchDocs({ query: wildcard, version: wildcard }, makeCtx()));
      expect(search.results.length).toBeGreaterThan(0);
      const rec = JSON.parse(await recommendArchitecture({ use_case: wildcard, version: wildcard }, makeCtx()));
      expect(rec.recommended_recipe).toBe('http-axum');
      const scaffold = JSON.parse(
        await scaffoldProject({ recipe_id: wildcard, name: wildcard, description: wildcard, tools: wildcard }, makeCtx()),
      );
      expect(scaffold.project_name).toBe('my-mcp-server');
      expect(scaffold.recipe_id).toBe('stdio-server');
      const cfg = JSON.parse(
        await getClientConfig({ client: wildcard, server_name: wildcard, transport: wildcard, command: wildcard, url: wildcard }),
      );
      expect(cfg.client).toBe('claude-code');
      expect(cfg.transport).toBe('stdio');
      const navCtx = makeCtx();
      const nav = JSON.parse(await navigatePage({ path: wildcard, version: wildcard }, navCtx));
      expect(nav.navigated).toBe('/rust-mcp-sdk/docs/getting-started/welcome');
      const page = await readPage({ path: wildcard, version: wildcard }, makeCtx());
      expect(page).toContain('# Quickstart');
      const overview = await getSiteOverview({ version: wildcard }, makeCtx());
      expect(overview).toContain('(2.x)');
      const agent = JSON.parse(await declareAgentTool({ name: wildcard, transport_preference: wildcard }));
      expect(agent.name).toBe('anonymous');
    }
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
