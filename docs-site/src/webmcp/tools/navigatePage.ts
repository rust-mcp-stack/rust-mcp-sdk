import { assertValidVersion, fetchAssetJson, normalizeBaseUrl, optionalString, safeRelativePath, withBase } from '../assets';
import type { ToolContext } from '../types';

interface DocsIndexEntry {
  version: string;
  title: string;
  routePath: string;
}

interface DocsIndexShape {
  versions: string[];
  latest: string;
  entries?: DocsIndexEntry[];
}

export async function navigatePage(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const index = await fetchAssetJson<DocsIndexShape>(ctx, 'webmcp-search-index.json');
  const input = optionalString(args.path);
  const requestedVersion = assertValidVersion(args.version, index.versions, index.latest);
  let value = input ?? 'getting-started/welcome';

  if (input) {
    if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(value) || value.startsWith('//')) {
      throw new Error('Only same-origin docs paths are allowed');
    }
    const base = normalizeBaseUrl(ctx.baseUrl);
    if (value.startsWith(base)) value = `/${value.slice(base.length)}`;
    value = value.replace(/^\/+/, '');
    if (value.startsWith('docs/')) value = value.slice('docs/'.length);
  }

  let version = requestedVersion;
  for (const candidate of index.versions) {
    if (value.startsWith(`${candidate}/`)) {
      version = candidate;
      value = value.slice(candidate.length + 1);
      break;
    }
  }
  const docRel = safeRelativePath(value);
  if (docRel.startsWith('md/')) throw new Error('navigate_page only accepts docs routes');
  const routePath = version === index.latest ? `/docs/${docRel}` : `/docs/${version}/${docRel}`;
  const target = withBase(ctx.baseUrl, routePath);

  if (index.entries && !index.entries.some((entry) => entry.routePath === routePath)) {
    const suggestions = index.entries
      .filter((entry) => entry.version === version)
      .sort((a, b) => {
        const aStart = a.routePath.includes('/getting-started/') ? 0 : 1;
        const bStart = b.routePath.includes('/getting-started/') ? 0 : 1;
        return aStart - bStart || a.title.localeCompare(b.title);
      })
      .slice(0, 5)
      .map((entry) => ({ title: entry.title, path: withBase(ctx.baseUrl, entry.routePath) }));
    return JSON.stringify(
      {
        navigated: false,
        requested: target,
        version,
        message:
          'That docs page does not exist. Call navigate_page with no arguments for the welcome page, or choose one of suggestions.',
        suggestions,
      },
      null,
      2,
    );
  }

  ctx.navigate(target);
  return JSON.stringify({ navigated: target, version }, null, 2);
}
