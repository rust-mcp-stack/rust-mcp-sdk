import { trackEvent } from '../analytics';
import { getBaseUrlFromDocument } from './assets';
import { getPassiveHints } from './agent';
import { detectWebMcpApiVariant, registerWithWebMcp, type WebMcpApiVariant } from './api';
import { createToolRegistry } from './registry';
import type { ToolContext } from './types';

let registered = false;
let registeredVariant: WebMcpApiVariant | null = null;
let customNavigator: ((path: string) => void) | undefined;

/** Called by Root so navigate_page uses the Docusaurus router. */
export function setWebMcpNavigator(navigate: (path: string) => void): void {
  customNavigator = navigate;
}

function navigateImpl(path: string): void {
  if (customNavigator) {
    customNavigator(path);
    return;
  }
  if (typeof window !== 'undefined') {
    window.location.assign(path);
  }
}

function buildContext(baseUrl: string): ToolContext {
  return {
    baseUrl,
    fetchFn: ((input: RequestInfo | URL, init?: RequestInit) => fetch(input, init)) as typeof fetch,
    getLocation: () => {
      if (typeof window === 'undefined') return { pathname: '/', search: '', href: '/' };
      return {
        pathname: window.location.pathname,
        search: window.location.search,
        href: window.location.href,
      };
    },
    navigate: navigateImpl,
    getPageText: () => (typeof document !== 'undefined' ? document.body?.innerText || '' : ''),
  };
}

function docsVersionForPath(pathname: string): string {
  const match = pathname.match(/\/docs\/(\d+\.x)(?:\/|$)/);
  return match ? match[1] : '2.x';
}

export function ensureWebMcpRegistered(): WebMcpApiVariant | null {
  if (typeof window === 'undefined' || typeof document === 'undefined') return null;
  if (registered || window.__rustMcpWebmcpRegistered) return registeredVariant;

  const variant = detectWebMcpApiVariant();
  if (!variant) {
    // No WebMCP API in this browser; mark checked so we don't retry.
    registered = true;
    registeredVariant = null;
    return null;
  }
  const baseUrl = getBaseUrlFromDocument();
  const tools = createToolRegistry(buildContext(baseUrl), variant);
  const activeVariant = registerWithWebMcp(tools);
  registered = true;
  registeredVariant = activeVariant;
  window.__rustMcpWebmcpRegistered = true;

  trackEvent('webmcp-registered', {
    api: activeVariant || 'unknown',
    tool_count: tools.length,
    page: window.location.pathname,
    docs_version: docsVersionForPath(window.location.pathname),
    ...getPassiveHints(),
  });
  return activeVariant;
}

/** Test helper. */
export function resetWebMcpRegistrationForTests(): void {
  registered = false;
  registeredVariant = null;
  customNavigator = undefined;
  if (typeof window !== 'undefined') {
    delete window.__rustMcpWebmcpRegistered;
  }
}
