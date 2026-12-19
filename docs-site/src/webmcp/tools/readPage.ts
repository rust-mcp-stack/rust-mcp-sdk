import {
  assertValidVersion,
  fetchAssetJson,
  fetchAssetText,
  normalizeBaseUrl,
  optionalString,
  safeRelativePath,
} from '../assets';
import type { ToolContext } from '../types';

interface SearchEntry {
  version: string;
  routePath: string;
  mirrorPath: string;
}

interface SearchIndexShape {
  versions: string[];
  latest: string;
  entries: SearchEntry[];
}

function stripBase(baseUrl: string, pathname: string): string {
  const base = normalizeBaseUrl(baseUrl);
  let value = pathname;
  if (value.startsWith(base)) value = `/${value.slice(base.length)}`;
  if (!value.startsWith('/')) value = `/${value}`;
  return value;
}

export async function readPage(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const index = await fetchAssetJson<SearchIndexShape>(ctx, 'webmcp-search-index.json');
  const indexVersions = index.versions;
  const requestedVersion = optionalString(args.version);
  let version = assertValidVersion(args.version, indexVersions, index.latest);
  const pathInput = optionalString(args.path);
  const location = ctx.getLocation();
  let cleanInput = stripBase(ctx.baseUrl, pathInput ?? `${location.pathname}${location.search}`)
    .split('?')[0]
    .split('#')[0]
    .replace(/^\/+|\/+$/g, '');
  if (!pathInput && !cleanInput) cleanInput = 'docs/getting-started/welcome';
  const clean = safeRelativePath(cleanInput);
  let docPath = clean;

  if (docPath.startsWith('docs/')) {
    docPath = docPath.slice('docs/'.length);
    for (const candidate of indexVersions) {
      if (docPath === candidate) break;
      if (docPath.startsWith(`${candidate}/`)) {
        if (!requestedVersion) version = candidate;
        docPath = docPath.slice(candidate.length + 1);
        break;
      }
    }
  } else if (docPath.startsWith('md/')) {
    // Accept direct mirror paths like md/2.x/getting-started/quickstart.md.
    const parts = docPath.split('/');
    if (parts.length >= 3 && indexVersions.includes(parts[1])) {
      version = assertValidVersion(requestedVersion ?? parts[1], indexVersions, parts[1]);
      docPath = parts.slice(2).join('/').replace(/\.md$/, '');
    }
  } else if (!requestedVersion) {
    // Accept version-prefixed paths like 1.x/getting-started/quickstart.
    for (const candidate of indexVersions) {
      if (docPath.startsWith(`${candidate}/`)) {
        version = candidate;
        docPath = docPath.slice(candidate.length + 1);
        break;
      }
    }
  }

  if (!docPath) throw new Error('path does not point to a docs page');

  const routeCandidates =
    version === index.latest ? [`/docs/${docPath}`] : [`/docs/${version}/${docPath}`, `/docs/${docPath}`];
  const entry = index.entries.find(
    (e) => e.version === version && (routeCandidates.includes(e.routePath) || e.mirrorPath === `/md/${version}/${docPath}.md`),
  );
  const mirrorPath = entry?.mirrorPath || `/md/${version}/${docPath}.md`;

  try {
    return await fetchAssetText(ctx, mirrorPath);
  } catch (error) {
    if (!pathInput) {
      const fallback = ctx.getPageText?.();
      if (fallback && fallback.trim()) {
        return `# Current page\n\n${fallback.trim()}`;
      }
    }
    throw new Error(
      `Could not read docs page "${docPath}" for version ${version}. Use search_docs to find a valid path. (${(error as Error).message})`,
    );
  }
}
