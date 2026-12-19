import { assertValidVersion, fetchAssetJson, normalizeBaseUrl, safeRelativePath, withBase } from '../assets';
import type { ToolContext } from '../types';

interface DocsIndexShape {
  versions: string[];
  latest: string;
}

export async function navigatePage(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const input = typeof args.path === 'string' ? args.path.trim() : '';
  if (!input) throw new Error('path is required');
  const index = await fetchAssetJson<DocsIndexShape>(ctx, 'webmcp-search-index.json');
  const requestedVersion = assertValidVersion(args.version, index.versions, index.latest);

  let value = input;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(value) || value.startsWith('//')) {
    throw new Error('Only same-origin docs paths are allowed');
  }
  const base = normalizeBaseUrl(ctx.baseUrl);
  if (value.startsWith(base)) value = `/${value.slice(base.length)}`;
  value = value.replace(/^\/+/, '');
  if (value.startsWith('docs/')) value = value.slice('docs/'.length);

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
  ctx.navigate(target);
  return JSON.stringify({ navigated: target, version }, null, 2);
}
