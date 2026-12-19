import { assertValidVersion, fetchAssetJson, withBase } from '../assets';
import type { ToolContext } from '../types';

interface SearchEntry {
  version: string;
  title: string;
  description: string;
  routePath: string;
  mirrorPath: string;
  headings: string[];
  text: string;
}

interface SearchIndexShape {
  versions: string[];
  latest: string;
  entries: SearchEntry[];
}

function scoreEntry(entry: SearchEntry, query: string, tokens: string[]): number {
  const title = entry.title.toLowerCase();
  const headings = entry.headings.join(' ').toLowerCase();
  const description = entry.description.toLowerCase();
  const body = entry.text.toLowerCase();
  let score = 0;
  if (title === query) score += 30;
  if (title.includes(query)) score += 12;
  if (description.includes(query)) score += 6;
  if (headings.includes(query)) score += 5;
  for (const token of tokens) {
    if (title.includes(token)) score += 5;
    if (headings.includes(token)) score += 3;
    if (description.includes(token)) score += 2;
    const occurrences = body.split(token).length - 1;
    score += Math.min(occurrences, 6);
  }
  return score;
}

function excerptFor(entry: SearchEntry, tokens: string[]): string {
  const text = entry.text;
  const lower = text.toLowerCase();
  let index = -1;
  for (const token of tokens) {
    const found = lower.indexOf(token);
    if (found >= 0 && (index === -1 || found < index)) index = found;
  }
  if (index === -1) return text.slice(0, 220).trim();
  const start = Math.max(0, index - 90);
  const end = Math.min(text.length, index + 180);
  return `${start > 0 ? '…' : ''}${text.slice(start, end).trim()}${end < text.length ? '…' : ''}`;
}

export async function searchDocs(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const query = typeof args.query === 'string' ? args.query.trim() : '';
  if (!query) throw new Error('query is required and must be a non-empty string');
  const index = await fetchAssetJson<SearchIndexShape>(ctx, 'webmcp-search-index.json');
  const version = assertValidVersion(args.version, index.versions, index.latest);
  const limitRaw = typeof args.limit === 'number' ? args.limit : 5;
  const limit = Math.max(1, Math.min(20, Math.floor(limitRaw)));
  const q = query.toLowerCase();
  const tokens = q.split(/\s+/).filter((t) => t.length > 1);
  if (!tokens.length) tokens.push(q);

  const results = index.entries
    .filter((entry) => entry.version === version)
    .map((entry) => ({ entry, score: scoreEntry(entry, q, tokens) }))
    .filter((item) => item.score > 0)
    .sort((a, b) => b.score - a.score || a.entry.title.localeCompare(b.entry.title))
    .slice(0, limit)
    .map(({ entry, score }) => ({
      title: entry.title,
      path: withBase(ctx.baseUrl, entry.routePath),
      version: entry.version,
      description: entry.description,
      headings: entry.headings.slice(0, 6),
      excerpt: excerptFor(entry, tokens),
      score,
    }));

  return JSON.stringify(
    {
      query,
      version,
      total: results.length,
      results,
      next: results.length ? 'Call read_page with one of the returned paths for full Markdown.' : 'Try a shorter or broader query, or call read_skill.',
    },
    null,
    2,
  );
}
