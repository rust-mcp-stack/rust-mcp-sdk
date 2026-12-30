#!/usr/bin/env node
// Compiles each recipe after filling placeholders. Rust recipes point at the
// workspace crates by default; pass --registry to resolve published versions.
// With --runtime, builds the servers and runs a smoke test against each one.
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SITE_DIR = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(SITE_DIR, '..');
const RECIPES_DIR = path.join(SITE_DIR, 'recipes');
const WORK_DIR = path.join(SITE_DIR, '.recipe-check');
const TARGET_DIR = path.join(WORK_DIR, 'target');
const MANIFEST = JSON.parse(fs.readFileSync(path.join(RECIPES_DIR, 'manifest.json'), 'utf8'));

const argv = process.argv.slice(2);
const runtime = argv.includes('--runtime');
const registry = argv.includes('--registry');
const keep = argv.includes('--keep');
const recipeFlagIndex = argv.findIndex((arg) => arg === '--recipe' || arg.startsWith('--recipe='));
const recipeFilter =
  recipeFlagIndex >= 0
    ? (argv[recipeFlagIndex].includes('=') ? argv[recipeFlagIndex].split('=')[1] : argv[recipeFlagIndex + 1])
    : undefined;
if (recipeFlagIndex >= 0 && !recipeFilter) {
  console.error('usage: check-recipes.mjs [--runtime] [--registry] [--keep] [--recipe <id>]');
  process.exit(1);
}

const META = {
  'io.modelcontextprotocol/protocolVersion': '2026-07-28',
  'io.modelcontextprotocol/clientCapabilities': {},
};

function walk(dir) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith('.') && entry.name !== '.gitignore') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(full));
    else if (entry.isFile()) out.push(full);
  }
  return out;
}

function prepareRecipe(recipe) {
  const srcDir = path.join(RECIPES_DIR, recipe.id);
  const destDir = path.join(WORK_DIR, recipe.id);
  fs.rmSync(destDir, { recursive: true, force: true });
  fs.mkdirSync(destDir, { recursive: true });
  fs.cpSync(srcDir, destDir, { recursive: true });

  const projectName = `check-${recipe.id}`;
  const crateName = projectName.replaceAll('-', '_');
  const description = `Smoke-check project for the ${recipe.id} recipe`;
  for (const file of walk(destDir)) {
    let content = fs.readFileSync(file, 'utf8');
    content = content
      .replaceAll('{{project_name}}', projectName)
      .replaceAll('{{crate_name}}', crateName)
      .replaceAll('{{description}}', description);
    if (path.basename(file) === 'Cargo.toml') {
      if (!registry) {
        content = content.replace(/^(rust-mcp-(?:sdk|axum|actix|warp|rocket|poem|cloudflare))\s*=\s*"[^"]*"\s*$/gm, (_, crate) => {
          const cratePath = path.join(REPO_ROOT, 'crates', crate);
          return `${crate} = { path = ${JSON.stringify(cratePath)} }`;
        });
        content = content.replace(
          /^rust-mcp-sdk\s*=\s*\{\s*version\s*=\s*"[^"]*"\s*,\s*(.*)\}\s*$/gm,
          (_, rest) => `rust-mcp-sdk = { path = ${JSON.stringify(path.join(REPO_ROOT, 'crates', 'rust-mcp-sdk'))}, ${rest}}`,
        );
      }
      if (!/^\[workspace\]/m.test(content)) content = `${content.trimEnd()}\n\n[workspace]\n`;
    }
    fs.writeFileSync(file, content);
  }
  return { destDir, projectName };
}

function cargoBuild(cwd) {
  const result = spawnSync('cargo', [runtime ? 'build' : 'check', '--quiet'], {
    cwd,
    env: { ...process.env, CARGO_TARGET_DIR: TARGET_DIR },
    encoding: 'utf8',
  });
  if (result.error) {
    throw new Error(`failed to run cargo: ${result.error.message}`);
  }
  if (result.status !== 0) {
    const output = `${result.stdout || ''}${result.stderr || ''}`.trim();
    throw new Error(`cargo ${runtime ? 'build' : 'check'} failed\n${output}`);
  }
}

function binaryPath(projectName) {
  return path.join(TARGET_DIR, 'debug', `${projectName}${process.platform === 'win32' ? '.exe' : ''}`);
}

function check(condition, message) {
  if (!condition) throw new Error(message);
}

function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const address = server.address();
      server.close(() => resolve(address.port));
    });
  });
}

async function requestJson(port, urlPath, init) {
  const response = await fetch(`http://127.0.0.1:${port}${urlPath}`, init);
  const text = await response.text();
  check(response.ok, `${urlPath} returned HTTP ${response.status}: ${text}`);
  return text;
}

async function rpcRequest(port, method, params = {}, toolName) {
  const headers = {
    'content-type': 'application/json',
    accept: 'application/json, text/event-stream',
    'mcp-protocol-version': '2026-07-28',
    'mcp-method': method,
  };
  if (toolName) headers['mcp-name'] = toolName;
  const body = {
    jsonrpc: '2.0',
    id: 1,
    method,
    params: { ...params, _meta: META },
  };
  const text = await requestJson(port, '/mcp', {
    method: 'POST',
    headers,
    body: JSON.stringify(body),
  });
  const isSse = text.startsWith('event:') || text.startsWith('data:');
  const payload = isSse
    ? JSON.parse(
        text
          .split(/\r?\n/)
          .filter((line) => line.startsWith('data:'))
          .map((line) => line.slice(5).trim())
          .join(''),
      )
    : JSON.parse(text);
  check(!payload.error, `${method} failed: ${JSON.stringify(payload.error)}`);
  return payload.result;
}

async function waitForHealth(port, child, getStderr, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  let lastError = 'no response';
  while (Date.now() < deadline) {
    if (child.exitCode !== null) {
      throw new Error(`server exited with code ${child.exitCode}\n${getStderr()}`);
    }
    try {
      const response = await fetch(`http://127.0.0.1:${port}/health`);
      if (response.ok) return;
      lastError = `HTTP ${response.status}`;
    } catch (error) {
      lastError = error.message;
    }
    await new Promise((resolve) => setTimeout(resolve, 150));
  }
  throw new Error(`health check timed out (${lastError})\n${getStderr()}`);
}

function startServer(binPath, extraEnv) {
  const child = spawn(binPath, [], {
    env: { ...process.env, HOST: '127.0.0.1', ...extraEnv },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let stderr = '';
  child.stderr.on('data', (chunk) => {
    stderr += chunk.toString();
  });
  return { child, getStderr: () => stderr.trim() };
}

function killProcessGroup(child) {
  if (child.exitCode !== null) return;
  if (process.platform !== 'win32' && child.pid) {
    try {
      process.kill(-child.pid, 'SIGTERM');
      return;
    } catch {
      // Fall back to killing only the direct child.
    }
  }
  child.kill('SIGTERM');
}

function runCommand(command, args, cwd, env = {}) {
  const result = spawnSync(command, args, {
    cwd,
    env: { ...process.env, ...env },
    encoding: 'utf8',
  });
  if (result.error) {
    throw new Error(`failed to run ${command}: ${result.error.message}`);
  }
  if (result.status !== 0) {
    const output = `${result.stdout || ''}${result.stderr || ''}`.trim();
    throw new Error(`${command} ${args.join(' ')} failed\n${output}`);
  }
}

async function smokeCloudflare(recipeDir) {
  runCommand('npm', ['install', '--no-audit', '--no-fund'], recipeDir, { CI: '1' });
  runCommand('npm', ['run', 'build:wasm'], recipeDir, { CI: '1' });

  const port = await freePort();
  const cfBin = path.join(
    recipeDir,
    'node_modules',
    '.bin',
    process.platform === 'win32' ? 'cf.cmd' : 'cf',
  );
  const child = spawn(cfBin, ['dev', '--port', String(port), '--host', '127.0.0.1'], {
    cwd: recipeDir,
    env: { ...process.env, CI: '1', NO_COLOR: '1' },
    stdio: ['ignore', 'pipe', 'pipe'],
    detached: process.platform !== 'win32',
  });
  let logs = '';
  child.stdout.on('data', (chunk) => {
    logs += chunk.toString();
  });
  child.stderr.on('data', (chunk) => {
    logs += chunk.toString();
  });
  try {
    await waitForHealth(port, child, () => logs.trim(), 60000);
    const discover = await rpcRequest(port, 'server/discover');
    check(
      Array.isArray(discover?.supportedVersions) && discover.supportedVersions.includes('2026-07-28'),
      `server/discover did not advertise 2026-07-28: ${JSON.stringify(discover)}`,
    );
    const call = await rpcRequest(
      port,
      'tools/call',
      { name: 'say_hello', arguments: { name: 'smoke' } },
      'say_hello',
    );
    const text = (call?.content || []).map((item) => item.text || '').join('\n');
    check(text.includes('Hello, smoke!'), `unexpected say_hello result: ${JSON.stringify(call)}`);
  } finally {
    killProcessGroup(child);
  }
}

async function smokeHttp(binPath, recipeId) {
  const port = await freePort();
  const { child, getStderr } = startServer(binPath, { PORT: String(port) });
  try {
    await waitForHealth(port, child, getStderr);
    const discover = await rpcRequest(port, 'server/discover');
    check(
      Array.isArray(discover?.supportedVersions) && discover.supportedVersions.includes('2026-07-28'),
      `server/discover did not advertise 2026-07-28: ${JSON.stringify(discover)}`,
    );
    if (recipeId === 'byo-axum') {
      const hello = await requestJson(port, '/api/hello');
      check(hello.includes('Hello from my custom API'), `unexpected /api/hello response: ${hello}`);
    } else {
      const call = await rpcRequest(
        port,
        'tools/call',
        { name: 'say_hello', arguments: { name: 'smoke' } },
        'say_hello',
      );
      const text = (call?.content || []).map((item) => item.text || '').join('\n');
      check(text.includes('Hello from Rust MCP SDK'), `unexpected say_hello result: ${JSON.stringify(call)}`);
    }
  } finally {
    child.kill('SIGKILL');
  }
}

function smokeStdio(binPath) {
  return new Promise((resolve, reject) => {
    const child = spawn(binPath, [], { stdio: ['pipe', 'pipe', 'pipe'] });
    let buffer = '';
    let stderr = '';
    const pending = new Map();
    const timer = setTimeout(() => finish(new Error(`stdio smoke test timed out\n${stderr.trim()}`)), 15000);

    function finish(error) {
      clearTimeout(timer);
      child.kill('SIGKILL');
      if (error) reject(error);
      else resolve();
    }

    child.on('error', finish);
    child.stderr.on('data', (chunk) => {
      stderr += chunk.toString();
    });
    child.stdout.on('data', (chunk) => {
      buffer += chunk.toString();
      let newline;
      while ((newline = buffer.indexOf('\n')) >= 0) {
        const line = buffer.slice(0, newline).trim();
        buffer = buffer.slice(newline + 1);
        if (!line) continue;
        let message;
        try {
          message = JSON.parse(line);
        } catch {
          continue;
        }
        if (message.id !== undefined && pending.has(message.id)) {
          const { resolveMessage } = pending.get(message.id);
          pending.delete(message.id);
          resolveMessage(message);
        }
      }
    });

    function send(id, method, params) {
      return new Promise((resolveMessage, rejectMessage) => {
        pending.set(id, { resolveMessage, rejectMessage });
        child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`);
      });
    }

    (async () => {
      const discover = await send(1, 'server/discover', { _meta: META });
      check(!discover.error, `server/discover failed: ${JSON.stringify(discover.error)}`);
      check(
        Array.isArray(discover.result?.supportedVersions) &&
          discover.result.supportedVersions.includes('2026-07-28'),
        `server/discover did not advertise 2026-07-28: ${JSON.stringify(discover.result)}`,
      );
      const call = await send(2, 'tools/call', {
        name: 'say_hello',
        arguments: { name: 'smoke' },
        _meta: META,
      });
      check(!call.error, `tools/call failed: ${JSON.stringify(call.error)}`);
      const text = (call.result?.content || []).map((item) => item.text || '').join('\n');
      check(text.includes('Hello, smoke!'), `unexpected say_hello result: ${JSON.stringify(call.result)}`);
    })().then(
      () => finish(),
      (error) => finish(error),
    );
  });
}

async function smokeWebmcpBridge(recipeDir) {
  const code = fs.readFileSync(path.join(recipeDir, 'web', 'webmcp.js'), 'utf8');
  const registered = [];
  const calls = [];
  let sse = false;
  const context = {
    document: { modelContext: { registerTool: (tool) => registered.push(tool) } },
    navigator: {},
    crypto: { randomUUID: () => 'smoke-id' },
    AbortController,
    setTimeout,
    clearTimeout,
    fetch: async (url, init) => {
      calls.push({ url, init });
      const payload = JSON.parse(init.body);
      const result = { content: [{ type: 'text', text: 'Hello from MCP' }] };
      return {
        ok: true,
        status: 200,
        headers: { get: () => (sse ? 'text/event-stream' : 'application/json') },
        text: async () =>
          sse
            ? `event: message\ndata: ${JSON.stringify({ jsonrpc: '2.0', id: payload.id, result })}\n\n`
            : JSON.stringify({ jsonrpc: '2.0', id: payload.id, result }),
      };
    },
  };
  context.globalThis = context;
  vm.runInNewContext(code, context, { filename: 'webmcp.js' });

  check(registered.length === 1, `expected 1 registered tool, got ${registered.length}`);
  const [tool] = registered;
  check(tool.name === 'say_hello' && typeof tool.execute === 'function', 'unexpected registered tool');

  const jsonResult = await tool.execute({ name: 'smoke' });
  check(jsonResult.content[0].text === 'Hello from MCP', 'JSON response was not parsed');
  check(calls[0].url === '/mcp', `unexpected endpoint: ${calls[0].url}`);
  const body = JSON.parse(calls[0].init.body);
  check(
    body.method === 'tools/call' && body.params.name === 'say_hello' && body.params.arguments.name === 'smoke',
    `unexpected request body: ${calls[0].init.body}`,
  );

  sse = true;
  const sseResult = await tool.execute({ name: 'smoke' });
  check(sseResult.content[0].text === 'Hello from MCP', 'SSE response was not parsed');
}

async function checkRecipe(recipe) {
  const srcDir = path.join(RECIPES_DIR, recipe.id);
  const hasCargo = fs.existsSync(path.join(srcDir, 'Cargo.toml'));

  if (!hasCargo) {
    const jsFile = path.join(srcDir, 'web', 'webmcp.js');
    const syntax = spawnSync(process.execPath, ['--check', jsFile], { encoding: 'utf8' });
    if (syntax.status !== 0) {
      throw new Error(`node --check failed for ${path.relative(SITE_DIR, jsFile)}\n${syntax.stderr}`);
    }
    if (runtime) {
      const { destDir } = prepareRecipe(recipe);
      await smokeWebmcpBridge(destDir);
    }
    return runtime ? 'js + smoke' : 'js';
  }

  const { destDir, projectName } = prepareRecipe(recipe);
  if (recipe.id === 'cloudflare-worker') {
    if (!runtime) {
      runCommand(
        'cargo',
        ['check', '--target', 'wasm32-unknown-unknown', '--target-dir', 'target'],
        destDir,
      );
      return registry ? 'cargo check wasm (registry)' : 'cargo check wasm';
    }
    await smokeCloudflare(destDir);
    return 'npm build + cf dev smoke';
  }

  cargoBuild(destDir);
  if (!runtime) return registry ? 'cargo check (registry)' : 'cargo check';

  if (recipe.id === 'client-stdio') return 'cargo build (smoke skipped: launches external npx server)';

  const binPath = binaryPath(projectName);
  if (recipe.id === 'stdio-server') {
    await smokeStdio(binPath);
  } else {
    await smokeHttp(binPath, recipe.id);
  }
  return 'cargo build + smoke';
}

async function main() {
  fs.mkdirSync(WORK_DIR, { recursive: true });
  const recipes = recipeFilter
    ? MANIFEST.recipes.filter((recipe) => recipe.id === recipeFilter)
    : MANIFEST.recipes;
  if (!recipes.length) {
    console.error(`[recipes] no recipe matches "${recipeFilter}"`);
    process.exit(1);
  }

  console.log(`[recipes] mode=${registry ? 'registry' : 'workspace'}${runtime ? ' runtime=on' : ''}`);
  const failures = [];
  for (const recipe of recipes) {
    const started = Date.now();
    try {
      const detail = await checkRecipe(recipe);
      console.log(`  PASS  ${recipe.id.padEnd(16)} ${detail} (${Date.now() - started}ms)`);
    } catch (error) {
      failures.push(recipe.id);
      console.log(`  FAIL  ${recipe.id.padEnd(16)} (${Date.now() - started}ms)`);
      console.log(
        String(error.message || error)
          .split('\n')
          .map((line) => `        ${line}`)
          .join('\n'),
      );
    }
  }

  if (!keep) {
    for (const recipe of recipes) {
      fs.rmSync(path.join(WORK_DIR, recipe.id), { recursive: true, force: true });
    }
  }
  if (failures.length) {
    console.error(`[recipes] failed: ${failures.join(', ')}`);
    process.exit(1);
  }
  console.log(`[recipes] ok (${recipes.length} recipe${recipes.length === 1 ? '' : 's'})`);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
