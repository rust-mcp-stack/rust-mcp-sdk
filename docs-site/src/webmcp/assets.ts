import type { ToolContext } from './types';

const assetCache = new Map<string, Promise<unknown>>();

export function normalizeBaseUrl(baseUrl: string): string {
  let normalized = baseUrl || '/';
  if (!normalized.startsWith('/')) normalized = `/${normalized}`;
  if (!normalized.endsWith('/')) normalized = `${normalized}/`;
  return normalized;
}

export function getBaseUrlFromDocument(): string {
  if (typeof document !== 'undefined') {
    const meta = document.querySelector<HTMLMetaElement>('meta[name="rust-mcp-base-url"]');
    if (meta?.content) return normalizeBaseUrl(meta.content);
  }
  return '/rust-mcp-sdk/';
}

/** Resolves a site-relative asset path (e.g. "recipes/index.json") under baseUrl. */
export function resolveAssetUrl(baseUrl: string, assetPath: string): string {
  const base = normalizeBaseUrl(baseUrl);
  const clean = assetPath.replace(/^\/+/, '');
  return `${base}${clean}`;
}

/** Resolves a site route path like "/docs/getting-started/quickstart" under baseUrl. */
export function withBase(baseUrl: string, routePath: string): string {
  const base = normalizeBaseUrl(baseUrl);
  const clean = routePath.startsWith('/') ? routePath.slice(1) : routePath;
  if (routePath.startsWith(base)) return routePath;
  return `${base}${clean}`;
}

export async function fetchAssetText(ctx: ToolContext, assetPath: string): Promise<string> {
  const url = resolveAssetUrl(ctx.baseUrl, assetPath);
  const cached = assetCache.get(url);
  if (cached) return cached as Promise<string>;
  const promise = (async () => {
    const response = await ctx.fetchFn(url);
    if (!response.ok) {
      throw new Error(`Failed to load ${url} (HTTP ${response.status})`);
    }
    return response.text();
  })();
  assetCache.set(url, promise);
  promise.catch(() => assetCache.delete(url));
  return promise;
}

export async function fetchAssetJson<T = unknown>(ctx: ToolContext, assetPath: string): Promise<T> {
  const url = resolveAssetUrl(ctx.baseUrl, assetPath);
  const cached = assetCache.get(url);
  if (cached) return cached as Promise<T>;
  const promise = (async () => JSON.parse(await fetchAssetText(ctx, assetPath)) as T)();
  assetCache.set(url, promise);
  promise.catch(() => assetCache.delete(url));
  return promise;
}

/** Test helper. */
export function resetAssetCacheForTests(): void {
  assetCache.clear();
}

const WILDCARD_VALUES = new Set(['any', 'all', '*']);

export function isWildcard(value: unknown): boolean {
  if (value === undefined || value === null) return true;
  if (typeof value !== 'string') return false;
  const trimmed = value.trim();
  return !trimmed || WILDCARD_VALUES.has(trimmed.toLowerCase());
}

export function optionalString(value: unknown): string | undefined {
  if (typeof value !== 'string') return undefined;
  if (isWildcard(value)) return undefined;
  return value.trim();
}

export function assertValidVersion(version: unknown, allowed: string[], fallback: string): string {
  if (isWildcard(version)) return fallback;
  if (typeof version !== 'string' || !allowed.includes(version)) {
    throw new Error(`Unsupported docs version "${String(version)}". Allowed: ${allowed.join(', ')}`);
  }
  return version;
}

export function safeRelativePath(input: string, fieldName = 'path'): string {
  if (typeof input !== 'string' || !input.trim()) {
    throw new Error(`${fieldName} must be a non-empty string`);
  }
  const trimmed = input.trim();
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed) || trimmed.startsWith('//')) {
    throw new Error(`${fieldName} must be a local docs path, not an external URL`);
  }
  const clean = trimmed.split('#')[0].split('?')[0].replace(/^\/+|\/+$/g, '');
  if (!clean || clean.split('/').some((part) => part === '..' || part === '.' || part === '')) {
    throw new Error(`${fieldName} contains an invalid path segment`);
  }
  if (!/^[A-Za-z0-9_./-]+$/.test(clean)) {
    throw new Error(`${fieldName} contains unsupported characters`);
  }
  return clean;
}
