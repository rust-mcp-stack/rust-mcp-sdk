import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { beforeEach, describe, expect, it } from 'vitest';
import { parse as parseToml } from 'smol-toml';
import semver from 'semver';
import { resetAnalyticsForTests } from '../../analytics';
import { scaffoldProject } from '../../webmcp/tools/scaffoldProject';
import type { ToolContext } from '../../webmcp/types';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DOCS_SITE = path.resolve(__dirname, '../../..');
const REPO_ROOT = path.resolve(DOCS_SITE, '..');
const RECIPES_DIR = path.join(DOCS_SITE, 'recipes');
const GENERATED_DIR = path.join(DOCS_SITE, 'static', 'generated');

interface RecipeManifestEntry {
  id: string;
  title: string;
  summary: string;
  sdk_version: string;
  transport: string;
  auth: string;
  tags: string[];
  use_case: string;
  architecture: string;
  commands: string[];
  verify: string[];
  next_steps: string[];
  docs_links: string[];
}

interface RecipeManifest {
  recipes: RecipeManifestEntry[];
}

interface CargoManifest {
  package?: { name?: string; version?: string; edition?: string; description?: string };
  dependencies?: Record<string, unknown>;
}

interface GeneratedRecipe {
  id: string;
  summary: string;
  files: Array<{ path: string; content: string; language: string }>;
}

const manifest: RecipeManifest = JSON.parse(fs.readFileSync(path.join(RECIPES_DIR, 'manifest.json'), 'utf8'));
const versions: string[] = JSON.parse(fs.readFileSync(path.join(DOCS_SITE, 'versions.json'), 'utf8'));

const REQUIRED_FILES: Record<string, string[]> = {
  rust: ['Cargo.toml', 'src/main.rs'],
  cloudflare: ['Cargo.toml', 'src/lib.rs', 'src/worker.js', 'cloudflare.config.ts', 'vite.config.ts', 'package.json'],
  webmcp: ['web/index.html', 'web/webmcp.js'],
};

const RUST_SDK_CRATES = [
  'rust-mcp-sdk',
  'rust-mcp-axum',
  'rust-mcp-actix',
  'rust-mcp-warp',
  'rust-mcp-rocket',
  'rust-mcp-poem',
  'rust-mcp-cloudflare',
] as const;

function listFiles(dir: string, base = dir): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith('.') && entry.name !== '.gitignore') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listFiles(full, base));
    else if (entry.isFile()) out.push(path.relative(base, full).split(path.sep).join('/'));
  }
  return out.sort();
}

function rustRecipes(): RecipeManifestEntry[] {
  return manifest.recipes.filter((recipe) => fs.existsSync(path.join(RECIPES_DIR, recipe.id, 'Cargo.toml')));
}

function readCargoToml(recipeId: string): CargoManifest {
  return parseToml(fs.readFileSync(path.join(RECIPES_DIR, recipeId, 'Cargo.toml'), 'utf8')) as CargoManifest;
}

function crateVersion(crate: string): string {
  const toml = parseToml(
    fs.readFileSync(path.join(REPO_ROOT, 'crates', crate, 'Cargo.toml'), 'utf8'),
  ) as CargoManifest;
  const version = toml.package?.version;
  if (!version) throw new Error(`missing package.version for crate ${crate}`);
  return version;
}

// Cargo treats a bare version as a caret requirement; npm semver does not.
function cargoRequirementToRange(requirement: string): string {
  return /^\d/.test(requirement) ? `^${requirement}` : requirement.replace(/,/g, ' ');
}

function substitute(template: string, vars: Record<string, string>): string {
  let out = template;
  for (const [key, value] of Object.entries(vars)) {
    out = out.replaceAll(`{{${key}}}`, value);
  }
  return out;
}

function parseTarGz(buffer: Buffer): Map<string, string> {
  const tar = zlib.gunzipSync(buffer);
  const files = new Map<string, string>();
  let offset = 0;
  while (offset + 512 <= tar.length) {
    const header = tar.subarray(offset, offset + 512);
    if (header.every((byte) => byte === 0)) break;
    const name = header.subarray(0, 100).toString('utf8').replace(/\0.*$/, '');
    const size = parseInt(header.subarray(124, 136).toString('utf8').replace(/\0.*$/, '').trim(), 8);
    const content = tar.subarray(offset + 512, offset + 512 + size).toString('utf8');
    files.set(name, content);
    offset += 512 + Math.ceil(size / 512) * 512;
  }
  return files;
}

function makeCtx(): ToolContext {
  return {
    baseUrl: '/rust-mcp-sdk/',
    fetchFn: (async (input: RequestInfo | URL) => {
      const rel = String(input).replace(/^\/rust-mcp-sdk\//, '');
      const file = path.join(GENERATED_DIR, rel);
      if (!fs.existsSync(file)) return new Response('not found', { status: 404 });
      return new Response(fs.readFileSync(file), { status: 200 });
    }) as typeof fetch,
    getLocation: () => ({
      pathname: '/rust-mcp-sdk/docs/getting-started/quickstart',
      search: '',
      href: 'http://localhost/rust-mcp-sdk/docs/getting-started/quickstart',
    }),
    navigate: () => undefined,
  };
}

beforeEach(() => {
  resetAnalyticsForTests();
});

describe('recipe manifest and sources', () => {
  it('manifest ids match recipe directories in both directions', () => {
    const dirs = fs
      .readdirSync(RECIPES_DIR, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map((entry) => entry.name)
      .sort();
    const ids = manifest.recipes.map((recipe) => recipe.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect([...ids].sort()).toEqual(dirs);
  });

  it('manifest entries are complete and use known enums', () => {
    for (const recipe of manifest.recipes) {
      expect(recipe.id).toMatch(/^[a-z][a-z0-9-]+$/);
      expect(['stdio', 'http', 'byo', 'webmcp']).toContain(recipe.transport);
      expect(['none', 'oauth']).toContain(recipe.auth);
      expect(versions).toContain(recipe.sdk_version);
      expect(recipe.title.trim()).not.toBe('');
      expect(recipe.summary.trim()).not.toBe('');
      expect(recipe.use_case.trim()).not.toBe('');
      expect(recipe.architecture.trim()).not.toBe('');
      expect(recipe.tags.length).toBeGreaterThan(0);
      expect(recipe.commands.length).toBeGreaterThan(0);
      expect(recipe.verify.length).toBeGreaterThan(0);
      expect(recipe.next_steps.length).toBeGreaterThan(0);
      expect(recipe.docs_links.length).toBeGreaterThan(0);
      for (const link of recipe.docs_links) {
        expect(link.startsWith('/docs/')).toBe(true);
      }
    }
  });

  it('each recipe has the required files for its kind', () => {
    for (const recipe of manifest.recipes) {
      const files = listFiles(path.join(RECIPES_DIR, recipe.id));
      const required =
        recipe.id === 'webmcp-bridge'
          ? REQUIRED_FILES.webmcp
          : recipe.id === 'cloudflare-worker'
            ? REQUIRED_FILES.cloudflare
            : REQUIRED_FILES.rust;
      for (const file of required) {
        expect(files, `${recipe.id} is missing ${file}`).toContain(file);
      }
    }
  });

  it('Cargo manifests are valid TOML with expected placeholders', () => {
    for (const recipe of rustRecipes()) {
      const toml = readCargoToml(recipe.id);
      expect(toml.package?.name).toBe('{{project_name}}');
      expect(toml.package?.description).toBe('{{description}}');
      expect(toml.package?.version).toBe('0.1.0');
      expect(toml.package?.edition).toBe('2021');
      expect(toml.dependencies?.['rust-mcp-sdk']).toBeDefined();
    }
    for (const recipe of manifest.recipes) {
      for (const file of listFiles(path.join(RECIPES_DIR, recipe.id))) {
        const content = fs.readFileSync(path.join(RECIPES_DIR, recipe.id, file), 'utf8');
        for (const match of content.matchAll(/\{\{([^}]+)\}\}/g)) {
          expect(
            ['project_name', 'crate_name', 'description'],
            `${recipe.id}/${file} has unknown placeholder {{${match[1]}}}`,
          ).toContain(match[1]);
        }
      }
    }
  });

  it('Rust dependencies accept the workspace crate versions', () => {
    const workspaceVersions: Record<string, string> = {
      'rust-mcp-sdk': crateVersion('rust-mcp-sdk'),
      'rust-mcp-axum': crateVersion('rust-mcp-axum'),
      'rust-mcp-actix': crateVersion('rust-mcp-actix'),
      'rust-mcp-warp': crateVersion('rust-mcp-warp'),
      'rust-mcp-rocket': crateVersion('rust-mcp-rocket'),
      'rust-mcp-poem': crateVersion('rust-mcp-poem'),
      'rust-mcp-cloudflare': crateVersion('rust-mcp-cloudflare'),
    };
    for (const recipe of rustRecipes()) {
      const toml = readCargoToml(recipe.id);
      expect(recipe.sdk_version).toBe(`${semver.major(workspaceVersions['rust-mcp-sdk'])}.x`);
      for (const crate of RUST_SDK_CRATES) {
        const dependency = toml.dependencies?.[crate];
        if (dependency === undefined) continue;
        const requirement =
          typeof dependency === 'string' ? dependency : (dependency as { version?: string }).version;
        expect(typeof requirement, `${recipe.id} ${crate} should declare a version`).toBe('string');
        expect(requirement, `${recipe.id} ${crate} must not use path/git deps`).not.toMatch(/path\s*=|git\s*=/);
        expect(
          semver.satisfies(workspaceVersions[crate], cargoRequirementToRange(requirement as string)),
          `${recipe.id}: ${crate} = "${requirement}" does not accept workspace version ${workspaceVersions[crate]}`,
        ).toBe(true);
      }
    }
  });

  it('recipe sources contain no hardcoded paths or secrets', () => {
    const patterns = [
      /\/Users\//,
      /[A-Za-z]:\\Users\\/,
      /AKIA[0-9A-Z]{16}/,
      /(api[_-]?key|password|secret|access[_-]?token)\s*[:=]\s*["'][A-Za-z0-9_-]{8,}["']/i,
    ];
    for (const recipe of manifest.recipes) {
      for (const file of listFiles(path.join(RECIPES_DIR, recipe.id))) {
        const content = fs.readFileSync(path.join(RECIPES_DIR, recipe.id, file), 'utf8');
        for (const pattern of patterns) {
          expect(pattern.test(content), `${recipe.id}/${file} matched ${pattern}`).toBe(false);
        }
      }
    }
  });

  it('docs_links resolve to pages in the generated search index', () => {
    const index = JSON.parse(fs.readFileSync(path.join(GENERATED_DIR, 'webmcp-search-index.json'), 'utf8')) as {
      entries: Array<{ routePath: string }>;
    };
    const routes = new Set(index.entries.map((entry) => entry.routePath));
    for (const recipe of manifest.recipes) {
      for (const link of recipe.docs_links) {
        expect(routes.has(link), `${recipe.id} docs_link "${link}" is not a docs route`).toBe(true);
      }
    }
  });

  it('cloudflare-worker starter wires explicit CORS and DNS allowlists from config bindings', () => {
    const dir = path.join(RECIPES_DIR, 'cloudflare-worker');
    const config = fs.readFileSync(path.join(dir, 'cloudflare.config.ts'), 'utf8');
    expect(config).toContain('bindings.text');
    expect(config).toContain('ALLOWED_HOSTS');
    expect(config).toContain('ALLOWED_ORIGINS');
    expect(config).toContain('ctx.mode === "production"');
    expect(config).toContain('MCP_RATE_LIMITER');
    expect(config).toContain('bindings.rateLimit');
    expect(config).not.toMatch(/^\s*scope:\s*"global"/m);

    const workerSource = fs.readFileSync(path.join(dir, 'src', 'worker.js'), 'utf8');
    expect(workerSource).toContain('url.pathname !== "/health"');
    expect(workerSource).toContain('CF-Connecting-IP');
    expect(workerSource).toContain('429');
    expect(workerSource).toContain('Retry-After');
    expect(workerSource).toContain('jsonrpc');
    expect(workerSource).toContain('-32603');

    const source = fs.readFileSync(path.join(dir, 'src/lib.rs'), 'utf8');
    expect(source).toContain('var_list(env, "ALLOWED_HOSTS")');
    expect(source).toContain('var_list(env, "ALLOWED_ORIGINS")');
    expect(source).toContain('CorsOrigins::List');
    expect(source).toContain('DnsRebindingConfig');
    expect(source).not.toContain('CorsOrigins::Any');
    expect(source).toContain('handle_streaming');
    expect(source).toContain('max_request_body_size: 32 * 1024');
    expect(source).toContain('enable_subscriptions: false');

    for (const file of ['handler.rs', 'tools.rs', 'resources.rs', 'prompts.rs']) {
      expect(fs.existsSync(path.join(dir, 'src', file)), `missing src/${file}`).toBe(true);
    }
    expect(fs.readFileSync(path.join(dir, 'src', 'tools.rs'), 'utf8')).toContain('mcp_tool');
    expect(fs.readFileSync(path.join(dir, 'src', 'resources.rs'), 'utf8')).toContain('mcp_resource');
    expect(fs.readFileSync(path.join(dir, 'src', 'resources.rs'), 'utf8')).toContain('mcp_resource_template');
    expect(fs.readFileSync(path.join(dir, 'src', 'prompts.rs'), 'utf8')).toContain('mcp_prompt');
    const handler = fs.readFileSync(path.join(dir, 'src', 'handler.rs'), 'utf8');
    expect(handler).toContain('handle_list_resource_templates_request');
    expect(handler).toContain('handle_complete_request');
  });

  it('webmcp-bridge script is valid JavaScript', () => {
    const result = spawnSync(process.execPath, ['--check', path.join(RECIPES_DIR, 'webmcp-bridge', 'web', 'webmcp.js')], {
      encoding: 'utf8',
    });
    expect(result.status, result.stderr).toBe(0);
  });
});

describe('generated recipe assets', () => {
  it('generated recipe JSON includes source files plus AGENTS.md and README.md', () => {
    const index = JSON.parse(fs.readFileSync(path.join(GENERATED_DIR, 'recipes', 'index.json'), 'utf8')) as {
      recipes: Array<{ id: string; json_path: string; md_path: string; download_url: string }>;
    };
    expect(index.recipes.map((entry) => entry.id).sort()).toEqual(
      manifest.recipes.map((recipe) => recipe.id).sort(),
    );
    for (const recipe of manifest.recipes) {
      const generated = JSON.parse(
        fs.readFileSync(path.join(GENERATED_DIR, 'recipes', `${recipe.id}.json`), 'utf8'),
      ) as GeneratedRecipe;
      const paths = generated.files.map((file) => file.path).sort();
      const sourcePaths = listFiles(path.join(RECIPES_DIR, recipe.id));
      const expectedPaths = [
        ...sourcePaths,
        ...(sourcePaths.includes('AGENTS.md') ? [] : ['AGENTS.md']),
        ...(sourcePaths.includes('README.md') ? [] : ['README.md']),
      ];
      expect(paths).toEqual(expectedPaths.sort());
      expect(paths).toContain('AGENTS.md');
      expect(paths).toContain('README.md');
      expect(fs.existsSync(path.join(GENERATED_DIR, 'recipes', `${recipe.id}.md`))).toBe(true);
      expect(fs.existsSync(path.join(GENERATED_DIR, 'downloads', 'recipes', `${recipe.id}.tar.gz`))).toBe(true);
      const entry = index.recipes.find((item) => item.id === recipe.id)!;
      expect(entry.json_path).toBe(`/recipes/${recipe.id}.json`);
      expect(entry.md_path).toBe(`/recipes/${recipe.id}.md`);
      expect(entry.download_url).toBe(`/downloads/recipes/${recipe.id}.tar.gz`);
    }
  });

  it('downloadable tarballs match generated recipe files with defaults filled in', () => {
    for (const recipe of manifest.recipes) {
      const generated = JSON.parse(
        fs.readFileSync(path.join(GENERATED_DIR, 'recipes', `${recipe.id}.json`), 'utf8'),
      ) as GeneratedRecipe;
      const tar = parseTarGz(
        fs.readFileSync(path.join(GENERATED_DIR, 'downloads', 'recipes', `${recipe.id}.tar.gz`)),
      );
      const expectedVars = {
        project_name: recipe.id,
        crate_name: recipe.id.replaceAll('-', '_'),
        description: recipe.summary,
      };
      expect([...tar.keys()].sort()).toEqual(generated.files.map((file) => `${recipe.id}/${file.path}`).sort());
      for (const file of generated.files) {
        const content = tar.get(`${recipe.id}/${file.path}`);
        expect(content, `${recipe.id}/${file.path} missing from tarball`).toBeDefined();
        expect(content).toBe(substitute(file.content, expectedVars));
        expect(content).not.toContain('{{');
      }
    }
  });
});

describe('scaffold_project with each recipe', () => {
  it('renders files from the recipe registry without leftover placeholders', async () => {
    for (const recipe of manifest.recipes) {
      const generated = JSON.parse(
        fs.readFileSync(path.join(GENERATED_DIR, 'recipes', `${recipe.id}.json`), 'utf8'),
      ) as GeneratedRecipe;
      const out = JSON.parse(
        await scaffoldProject({ recipe_id: recipe.id, name: 'test-app', description: 'Test app' }, makeCtx()),
      ) as {
        project_name: string;
        recipe_id: string;
        files: Array<{ path: string; content: string }>;
        commands: string[];
        verify: string[];
        next_steps: string[];
        download_url: string;
        docs_links: string[];
      };
      expect(out.project_name).toBe('test-app');
      expect(out.recipe_id).toBe(recipe.id);
      expect(out.files.map((file) => file.path).sort()).toEqual(generated.files.map((file) => file.path).sort());
      expect(out.download_url).toBe(`/rust-mcp-sdk/downloads/recipes/${recipe.id}.tar.gz`);
      expect(out.docs_links.every((link) => link.startsWith('/rust-mcp-sdk/docs/'))).toBe(true);
      const vars = { project_name: 'test-app', crate_name: 'test_app', description: 'Test app' };
      for (const file of generated.files) {
        const rendered = out.files.find((item) => item.path === file.path)!;
        expect(rendered.content).toBe(substitute(file.content, vars));
        expect(rendered.content).not.toContain('{{');
      }
      for (const list of [out.commands, out.verify, out.next_steps]) {
        for (const value of list) expect(value).not.toContain('{{');
      }
    }
  });

  it('appends requested tools to the generated AGENTS.md', async () => {
    const out = JSON.parse(
      await scaffoldProject(
        { recipe_id: 'stdio-server', name: 'tool-app', tools: ['lookup', 'summarize'] },
        makeCtx(),
      ),
    ) as { files: Array<{ path: string; content: string }> };
    const agents = out.files.find((file) => file.path === 'AGENTS.md')!;
    expect(agents.content).toContain('## Requested tools');
    expect(agents.content).toContain('`lookup`');
    expect(agents.content).toContain('`summarize`');
  });
});
