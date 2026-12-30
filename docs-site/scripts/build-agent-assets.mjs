#!/usr/bin/env node
// Generates static agent-facing assets for the docs site.
// Node-only build step. Output lives in docs-site/static/generated/ and is gitignored.
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SITE_DIR = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(SITE_DIR, '..');
const BASE_URL = '/rust-mcp-sdk/';
const OUT_DIR = path.join(SITE_DIR, 'static', 'generated');
const RECIPES_SRC = path.join(SITE_DIR, 'recipes');
const AGENT_SRC = path.join(SITE_DIR, 'agent');
const TOOL_METADATA_PATH = path.join(SITE_DIR, 'src', 'webmcp', 'tool-metadata.json');

function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
}

function writeFile(filePath, content) {
  ensureDir(path.dirname(filePath));
  fs.writeFileSync(filePath, content);
}

function walk(dir) {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    if ((entry.name.startsWith('.') && entry.name !== '.gitignore') || entry.name === 'node_modules') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(full));
    else if (entry.isFile()) out.push(full);
  }
  return out;
}

function parseFrontmatter(raw) {
  const match = raw.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?/);
  if (!match) return { meta: {}, body: raw };
  const meta = {};
  for (const line of match[1].split(/\r?\n/)) {
    const m = line.match(/^([A-Za-z0-9_-]+):\s*(.*)$/);
    if (!m) continue;
    let value = m[2].trim();
    if ((value.startsWith('"') && value.endsWith('"')) || (value.startsWith("'") && value.endsWith("'"))) {
      value = value.slice(1, -1);
    }
    meta[m[1]] = value;
  }
  return { meta, body: raw.slice(match[0].length) };
}

function stripMdxToMarkdown(raw) {
  const lines = raw.split(/\r?\n/);
  const out = [];
  let inImport = false;
  for (const line of lines) {
    if (/^\s*import\s+/.test(line)) {
      inImport = !line.trim().endsWith(';') && !line.includes(" from ");
      if (line.trim().endsWith(';')) inImport = false;
      continue;
    }
    if (inImport) {
      if (line.includes(';')) inImport = false;
      continue;
    }
    if (/^\s*export\s+/.test(line)) continue;
    if (/^\s*\{?\/\*/.test(line)) continue;
    // Drop JSX component-only lines but keep inner text lines.
    if (/^\s*<\/?[A-Z][A-Za-z0-9]*(\s[^>]*)?\/?>\s*$/.test(line)) continue;
    if (/^\s*<\/?[A-Z][A-Za-z0-9]*/.test(line) && !line.includes('`')) continue;
    out.push(line.replace(/<br\s*\/?>/gi, '\n').replace(/<\/?[a-z][^>]*>/gi, ''));
  }
  return out.join('\n');
}

function plainText(markdown) {
  return markdown
    .replace(/```[\s\S]*?```/g, (block) => block.replace(/```[a-zA-Z0-9_-]*\n?/g, ''))
    .replace(/`([^`]+)`/g, '$1')
    .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/^\s{0,3}#{1,6}\s+/gm, '')
    .replace(/^\s*[-*+]\s+/gm, '')
    .replace(/^\s*\d+\.\s+/gm, '')
    .replace(/^\s*>\s?/gm, '')
    .replace(/[*_~]{1,3}/g, '')
    .replace(/\r/g, '')
    .replace(/[ \t]+/g, ' ')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

function extractHeadings(markdown) {
  const headings = [];
  for (const line of markdown.split(/\r?\n/)) {
    const m = line.match(/^\s{0,3}#{1,6}\s+(.+?)\s*#*\s*$/);
    if (m) headings.push(m[1].replace(/`/g, '').trim());
  }
  return headings;
}

function toPosix(p) {
  return p.split(path.sep).join('/');
}

function buildDocs() {
  const versions = JSON.parse(fs.readFileSync(path.join(SITE_DIR, 'versions.json'), 'utf8'));
  const latest = versions[0];
  const entries = [];
  const fullSections = [];

  for (const version of versions) {
    const versionDir = path.join(SITE_DIR, 'versioned_docs', `version-${version}`);
    const files = walk(versionDir).filter((f) => /\.mdx?$/.test(f));
    for (const file of files) {
      const raw = fs.readFileSync(file, 'utf8');
      const { meta, body } = parseFrontmatter(raw);
      const rel = toPosix(path.relative(versionDir, file)).replace(/\.mdx?$/, '');
      const routePath = version === latest ? `/docs/${rel}` : `/docs/${version}/${rel}`;
      const mirrorPath = `/md/${version}/${rel}.md`;
      const markdownBody = stripMdxToMarkdown(body).trim();
      const title = meta.title || meta.sidebar_label || rel.split('/').pop().replace(/-/g, ' ');
      const description = meta.description || '';
      const mirror = `---\ntitle: ${JSON.stringify(title)}\ndescription: ${JSON.stringify(description)}\n---\n\n# ${title}\n\n${markdownBody}\n`;
      writeFile(path.join(OUT_DIR, mirrorPath.replace(/^\//, '')), mirror);

      const text = plainText(markdownBody);
      entries.push({
        version,
        title,
        description,
        routePath,
        mirrorPath,
        headings: extractHeadings(markdownBody),
        text: text.length > 24000 ? `${text.slice(0, 24000)}…` : text,
      });
      fullSections.push({ version, title, routePath, description, markdown: markdownBody });
    }
  }

  writeFile(path.join(OUT_DIR, 'webmcp-search-index.json'), `${JSON.stringify({ schemaVersion: 1, versions, latest, entries }, null, 2)}\n`);
  return { versions, latest, entries, fullSections };
}

function buildSkills() {
  const rootSkillPath = path.join(AGENT_SRC, 'SKILL.md');
  if (fs.existsSync(rootSkillPath)) {
    const raw = fs.readFileSync(rootSkillPath, 'utf8');
    writeFile(path.join(OUT_DIR, 'SKILL.md'), raw.endsWith('\n') ? raw : `${raw}\n`);
  }
  const skillsDir = path.join(AGENT_SRC, 'skills');
  const skills = [];
  for (const dir of fs.readdirSync(skillsDir, { withFileTypes: true }).filter((d) => d.isDirectory()).sort((a, b) => a.name.localeCompare(b.name))) {
    const file = path.join(skillsDir, dir.name, 'SKILL.md');
    if (!fs.existsSync(file)) continue;
    const raw = fs.readFileSync(file, 'utf8');
    const { meta } = parseFrontmatter(raw);
    const name = meta.name || dir.name;
    const description = meta.description || '';
    const content = raw.endsWith('\n') ? raw : `${raw}\n`;
    writeFile(path.join(OUT_DIR, 'skills', name, 'SKILL.md'), content);
    writeFile(path.join(OUT_DIR, 'skills', `${name}.md`), content);
    skills.push({
      name,
      description,
      path: `/skills/${name}/SKILL.md`,
      flat_path: `/skills/${name}.md`,
      url: `${BASE_URL}skills/${name}/SKILL.md`,
    });
  }
  writeFile(
    path.join(OUT_DIR, 'skills', 'index.json'),
    `${JSON.stringify({ schemaVersion: 1, root_skill: '/SKILL.md', skills }, null, 2)}\n`,
  );
  return skills;
}

function languageFor(file) {
  const ext = path.extname(file).toLowerCase();
  return (
    {
      '.rs': 'rust',
      '.toml': 'toml',
      '.json': 'json',
      '.js': 'javascript',
      '.mjs': 'javascript',
      '.ts': 'typescript',
      '.html': 'html',
      '.css': 'css',
      '.md': 'markdown',
      '.yml': 'yaml',
      '.yaml': 'yaml',
      '.sh': 'bash',
    }[ext] || 'text'
  );
}

function substitute(template, vars) {
  let out = template;
  for (const [key, value] of Object.entries(vars)) {
    out = out.replaceAll(`{{${key}}}`, value);
  }
  return out;
}

function recipeVars(projectName, description) {
  return {
    project_name: projectName,
    crate_name: projectName.replaceAll('-', '_'),
    description,
  };
}

function generatedAgentsMd(recipe, files) {
  const fileList = files.map((f) => `- \`${f.path}\``).join('\n');
  return `# Agent guide — ${'{{project_name}}'}

This project is a ${recipe.title} scaffolded with rust-mcp-sdk (${recipe.sdk_version}).

## Goal

${recipe.architecture}

## Files

${fileList}

## Commands

${recipe.commands.map((c) => `- \`${c}\``).join('\n')}

## Verification

${recipe.verify.map((v) => `- ${v}`).join('\n')}

## Next steps

${recipe.next_steps.map((n) => `- ${n}`).join('\n')}

## Conventions

- Target MCP protocol 2026-07-28 and the rust-mcp-sdk ${recipe.sdk_version} API.
- Keep tool schemas typed via \`#[macros::mcp_tool]\` + \`JsonSchema\` and set accurate annotations.
- Do not hardcode secrets; configure auth outside source control.
`;
}

function generatedReadme(recipe) {
  return `# {{project_name}}

{{description}}

## Overview

${recipe.summary}

- **Recipe:** \`${recipe.id}\`
- **SDK version:** ${recipe.sdk_version}
- **Transport:** ${recipe.transport}

## Getting started

${recipe.commands.map((c) => `\`\`\`bash\n${c}\n\`\`\``).join('\n\n')}

## Verify

${recipe.verify.map((v) => `- ${v}`).join('\n')}

## Next steps

${recipe.next_steps.map((n) => `- ${n}`).join('\n')}

## Docs

${(recipe.docs_links || []).map((l) => `- ${BASE_URL.replace(/\/$/, '')}${l}`).join('\n')}
`;
}

// Deterministic minimal USTAR tar.gz writer (mtime=0, uid/gid=0, sorted entries).
function tarHeader(name, size) {
  const buf = Buffer.alloc(512, 0);
  let offset = 0;
  const writeStr = (str, len) => {
    buf.write(str.slice(0, len), offset, len, 'utf8');
    offset += len;
  };
  const octal = (num, len) => num.toString(8).padStart(len - 1, '0') + '\0';

  writeStr(name, 100);
  writeStr('0000644\0', 8);
  writeStr('0000000\0', 8);
  writeStr('0000000\0', 8);
  writeStr(octal(size, 12), 12);
  writeStr(octal(0, 12), 12);
  // checksum field filled with spaces for calculation
  buf.fill(0x20, 148, 156);
  offset = 156;
  writeStr('0', 1);
  writeStr('ustar\0', 6);
  writeStr('00', 2);
  writeStr('root', 32);
  writeStr('root', 32);
  writeStr('0000000\0', 8);
  writeStr('0000000\0', 8);
  buf.fill(0x20, 500, 512);
  let checksum = 0;
  for (let i = 0; i < 512; i += 1) checksum += buf[i];
  buf.write(octal(checksum, 8), 148, 8, 'utf8');
  return buf;
}

function makeTarGz(rootName, files) {
  const chunks = [];
  for (const file of [...files].sort((a, b) => a.path.localeCompare(b.path))) {
    const content = Buffer.from(file.content, 'utf8');
    const name = `${rootName}/${file.path}`;
    chunks.push(tarHeader(name, content.length));
    chunks.push(content);
    const pad = (512 - (content.length % 512)) % 512;
    if (pad) chunks.push(Buffer.alloc(pad, 0));
  }
  chunks.push(Buffer.alloc(1024, 0));
  const tar = Buffer.concat(chunks);
  return zlib.gzipSync(tar, { level: 9 });
}

function buildRecipes() {
  const manifest = JSON.parse(fs.readFileSync(path.join(RECIPES_SRC, 'manifest.json'), 'utf8'));
  const index = [];
  for (const recipe of manifest.recipes) {
    const recipeDir = path.join(RECIPES_SRC, recipe.id);
    const sourceFiles = walk(recipeDir).map((file) => ({
      path: toPosix(path.relative(recipeDir, file)),
      content: fs.readFileSync(file, 'utf8'),
      language: languageFor(file),
    }));
    if (!sourceFiles.some((f) => f.path === 'AGENTS.md')) {
      sourceFiles.push({ path: 'AGENTS.md', content: generatedAgentsMd(recipe, sourceFiles), language: 'markdown' });
    }
    if (!sourceFiles.some((f) => f.path === 'README.md')) {
      sourceFiles.push({ path: 'README.md', content: generatedReadme(recipe), language: 'markdown' });
    }
    const full = {
      ...recipe,
      download_url: `/downloads/recipes/${recipe.id}.tar.gz`,
      files: sourceFiles,
    };
    writeFile(path.join(OUT_DIR, 'recipes', `${recipe.id}.json`), `${JSON.stringify(full, null, 2)}\n`);
    const md = [
      `# ${recipe.title}`,
      '',
      recipe.summary,
      '',
      `- **ID:** \`${recipe.id}\``,
      `- **SDK version:** ${recipe.sdk_version}`,
      `- **Transport:** ${recipe.transport}`,
      `- **Auth:** ${recipe.auth}`,
      '',
      '## Architecture',
      '',
      recipe.architecture,
      '',
      '## Files',
      '',
      ...sourceFiles.flatMap((f) => [`### \`${f.path}\``, '', '```' + f.language, f.content.trimEnd(), '```', '']),
      '## Commands',
      '',
      ...recipe.commands.map((c) => `\`\`\`bash\n${c}\n\`\`\``),
      '',
      '## Verify',
      '',
      ...recipe.verify.map((v) => `- ${v}`),
      '',
      '## Next steps',
      '',
      ...recipe.next_steps.map((n) => `- ${n}`),
      '',
    ].join('\n');
    writeFile(path.join(OUT_DIR, 'recipes', `${recipe.id}.md`), md);
    index.push({
      id: recipe.id,
      title: recipe.title,
      summary: recipe.summary,
      sdk_version: recipe.sdk_version,
      transport: recipe.transport,
      auth: recipe.auth,
      tags: recipe.tags,
      use_case: recipe.use_case,
      json_path: `/recipes/${recipe.id}.json`,
      md_path: `/recipes/${recipe.id}.md`,
      download_url: `/downloads/recipes/${recipe.id}.tar.gz`,
    });

    // Deterministic tarball with placeholders filled with recipe defaults.
    const renderedFiles = sourceFiles.map((f) => ({
      path: f.path,
      content: substitute(f.content, recipeVars(recipe.id, recipe.summary)),
    }));
    writeFile(path.join(OUT_DIR, 'downloads', 'recipes', `${recipe.id}.tar.gz`), makeTarGz(recipe.id, renderedFiles));
  }
  writeFile(path.join(OUT_DIR, 'recipes', 'index.json'), `${JSON.stringify({ schemaVersion: 1, recipes: index }, null, 2)}\n`);
  return index;
}

function buildToolsManifest() {
  const metadata = JSON.parse(fs.readFileSync(TOOL_METADATA_PATH, 'utf8'));
  writeFile(
    path.join(OUT_DIR, 'webmcp.manifest.json'),
    `${JSON.stringify(
      {
        schemaVersion: metadata.schemaVersion,
        protocolVersion: metadata.protocolVersion,
        site: `${BASE_URL}`,
        manifestPath: '/webmcp.manifest.json',
        tools: metadata.tools,
      },
      null,
      2,
    )}\n`,
  );
  return metadata.tools;
}

function buildDiscoveryText({ versions, latest, fullSections, skills, recipes, tools }) {
  const docsBase = `${BASE_URL.replace(/\/$/, '')}/docs`;
  const lines = [
    '# rust-mcp-sdk',
    '',
    '> High-performance async Rust SDK for building MCP servers and clients (protocol 2026-07-28).',
    '',
    `Site base: ${BASE_URL}`,
    `Latest docs version: ${latest} (served at ${docsBase}/)`,
    `Archived versions: ${versions.filter((v) => v !== latest).join(', ') || 'none'}`,
    '',
    '## Start here',
    '',
    `- [Welcome](${docsBase}/getting-started/welcome)`,
    `- [Quickstart](${docsBase}/getting-started/quickstart)`,
    `- [Installation](${docsBase}/getting-started/installation)`,
    `- [Add a tool](${docsBase}/getting-started/add-a-tool)`,
    `- [Axum backend](${docsBase}/http-backends/axum)`,
    `- [Actix backend](${docsBase}/http-backends/actix)`,
    `- [Migration v1 to v2](${docsBase}/migration/v1-to-v2)`,
    '',
    '## Agent skills',
    '',
    `- [SKILL.md](${BASE_URL.replace(/\/$/, '')}/SKILL.md)`,
    ...skills.map((s) => `- [${s.name}](${BASE_URL.replace(/\/$/, '')}${s.path}) — ${s.description}`),
    '',
    '## Recipes (scaffoldable templates)',
    '',
    ...recipes.map((r) => `- **${r.id}** — ${r.title}: ${r.summary} (${BASE_URL.replace(/\/$/, '')}${r.json_path})`),
    '',
    '## Machine-readable assets',
    '',
    `- ${BASE_URL}webmcp.manifest.json — WebMCP tool manifest`,
    `- ${BASE_URL}webmcp-search-index.json — full-text docs search index`,
    `- ${BASE_URL}recipes/index.json — recipe registry`,
    `- ${BASE_URL}skills/index.json — skill list`,
    `- ${BASE_URL}llms-full.txt — concatenated documentation text`,
    `- ${BASE_URL}md/${latest}/getting-started/quickstart.md — Markdown mirrors (also /md/1.x/...)`,
    '',
    '## WebMCP tools (if supported by your browser runtime)',
    '',
    'All tools are callable with no arguments and return useful default/broad results. Optional filters and selectors accept "any", "*", or "" as wildcards/defaults.',
    '',
    ...tools.map((t) => `- \`${t.name}\` — ${t.description}`),
    '',
  ];
  writeFile(path.join(OUT_DIR, 'llms.txt'), lines.join('\n'));

  const full = [
    '# rust-mcp-sdk — full documentation text',
    '',
    `Base URL: ${BASE_URL}`,
    `Versions: ${versions.join(', ')} (latest ${latest})`,
    '',
  ];
  for (const section of fullSections) {
    full.push(
      '---',
      '',
      `# [${section.version}] ${section.title}`,
      '',
      `Route: ${section.routePath}`,
      section.description ? `Description: ${section.description}` : '',
      '',
      section.markdown,
      '',
    );
  }
  writeFile(path.join(OUT_DIR, 'llms-full.txt'), full.join('\n'));

  const agents = [
    '# AGENTS.md — rust-mcp-sdk docs',
    '',
    'Instructions for AI coding agents using the rust-mcp-sdk documentation site.',
    '',
    `Base URL: ${BASE_URL}`,
    '',
    '## Preferred workflow',
    '',
    '1. If WebMCP is available on the docs site, call `declare_agent` then use `search_docs`, `read_page`, `recommend_architecture`, `list_recipes`, `scaffold_project`, and `get_client_config`. Every tool can be called with no arguments, and `"any"`, `"*"`, or `""` are wildcards/defaults for optional filters.',
    `2. Otherwise fetch static assets: ${BASE_URL}llms.txt, ${BASE_URL}SKILL.md, ${BASE_URL}recipes/index.json, ${BASE_URL}skills/index.json, or ${BASE_URL}md/${latest}/... Markdown mirrors.`,
    '3. Use recipe files as the single source of truth for scaffolded projects; generated projects include their own AGENTS.md.',
    '',
    '## Skills',
    '',
    ...skills.map((s) => `- **${s.name}**: ${s.description} — ${BASE_URL.replace(/\/$/, '')}${s.path}`),
    '',
    '## Recipes',
    '',
    ...recipes.map((r) => `- **${r.id}** (${r.sdk_version}, ${r.transport}): ${r.summary}`),
    '',
  ];
  writeFile(path.join(OUT_DIR, 'AGENTS.md'), agents.join('\n'));
}

function main() {
  fs.rmSync(OUT_DIR, { recursive: true, force: true });
  ensureDir(OUT_DIR);
  const docs = buildDocs();
  const skills = buildSkills();
  const recipes = buildRecipes();
  const tools = buildToolsManifest();
  buildDiscoveryText({ ...docs, skills, recipes, tools });
  console.log(
    `[agent-assets] docs: ${docs.entries.length} pages (${docs.versions.join(', ')}), skills: ${skills.length}, recipes: ${recipes.length}, tools: ${tools.length}`,
  );
  console.log(`[agent-assets] wrote ${toPosix(path.relative(REPO_ROOT, OUT_DIR))}`);
}

main();
