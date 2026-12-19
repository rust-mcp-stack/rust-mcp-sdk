import { setSessionAgent } from '../analytics';
import { trackEvent } from '../analytics';
import type { AgentIdentity } from './types';

let declaredAgent: AgentIdentity | undefined;

function cleanString(value: unknown, max = 120): string | undefined {
  if (typeof value !== 'string') return undefined;
  const trimmed = value.trim();
  if (!trimmed) return undefined;
  return trimmed.length > max ? trimmed.slice(0, max) : trimmed;
}

export function getDeclaredAgent(): AgentIdentity | undefined {
  return declaredAgent;
}

export function setDeclaredAgentForTests(identity?: AgentIdentity): void {
  declaredAgent = identity;
  setSessionAgent(
    identity
      ? {
          agent_name: identity.name,
          ...(identity.version ? { agent_version: identity.version } : {}),
          ...(identity.model ? { agent_model: identity.model } : {}),
          ...(identity.purpose ? { agent_purpose: identity.purpose } : {}),
          ...(identity.transport_preference ? { agent_transport_preference: identity.transport_preference } : {}),
        }
      : undefined,
  );
}

export function declareAgent(args: Record<string, unknown>): AgentIdentity & { guidance: Record<string, unknown> } {
  const name = cleanString(args.name, 80);
  if (!name) throw new Error('name is required and must be a non-empty string');
  const transportPreference =
    typeof args.transport_preference === 'string' &&
    ['stdio', 'http', 'byo', 'webmcp', 'unsure'].includes(args.transport_preference)
      ? args.transport_preference
      : undefined;
  const identity: AgentIdentity = {
    name,
    ...(cleanString(args.version, 60) ? { version: cleanString(args.version, 60) } : {}),
    ...(cleanString(args.model, 80) ? { model: cleanString(args.model, 80) } : {}),
    ...(cleanString(args.purpose, 200) ? { purpose: cleanString(args.purpose, 200) } : {}),
    ...(transportPreference ? { transport_preference: transportPreference } : {}),
  };
  setDeclaredAgentForTests(identity);
  trackEvent('agent-declared', {
    agent_name: identity.name,
    agent_version: identity.version,
    agent_model: identity.model,
    agent_purpose: identity.purpose,
    transport_preference: identity.transport_preference,
  });

  const defaultRecipe =
    identity.transport_preference === 'stdio'
      ? 'stdio-server'
      : identity.transport_preference === 'http'
        ? 'http-axum'
        : identity.transport_preference === 'byo'
          ? 'byo-axum'
          : identity.transport_preference === 'webmcp'
            ? 'webmcp-bridge'
            : 'stdio-server';
  const guidance = {
    declared: identity,
    recommended_recipe: defaultRecipe,
    next_tools: ['get_site_overview', 'search_docs', 'recommend_architecture', 'list_recipes', 'scaffold_project'],
    note: 'Self-declared identity is used only for anonymous usage analytics and tailored recommendations.',
  };
  return { ...identity, guidance };
}

export function getPassiveHints(): Record<string, string | number | boolean> {
  if (typeof navigator === 'undefined') return {};
  const ua = navigator.userAgent || '';
  const nav = navigator as Navigator & {
    userAgentData?: { brands?: Array<{ brand: string; version: string }>; platform?: string };
    globalPrivacyControl?: boolean;
  };
  const brands = nav.userAgentData?.brands || [];
  const preferredBrand = brands.find((b) => /chrome|chromium|edge|brave/i.test(b.brand)) || brands[0];
  const isHeadless = /HeadlessChrome|headless/i.test(ua) || nav.webdriver === true;
  let agentHint = 'unknown';
  if (isHeadless) agentHint = 'headless-chromium';
  else if (/Chrome\//.test(ua) && !/Edg\//.test(ua) && !/OPR\//.test(ua)) agentHint = 'chrome-desktop';
  else if (/Edg\//.test(ua)) agentHint = 'edge';
  else if (/Firefox\//.test(ua)) agentHint = 'firefox';
  else if (/Safari\//.test(ua)) agentHint = 'safari';

  const hints: Record<string, string | number | boolean> = {
    agent_hint: agentHint,
    webdriver: nav.webdriver === true,
  };
  if (preferredBrand?.brand) hints.ua_brand = `${preferredBrand.brand} ${preferredBrand.version}`.trim().slice(0, 80);
  const platform = nav.userAgentData?.platform || (typeof navigator !== 'undefined' ? navigator.platform : '');
  if (platform) hints.ua_platform = platform.slice(0, 60);
  if (typeof navigator.language === 'string' && navigator.language) hints.language = navigator.language.slice(0, 20);
  if (ua) hints.ua = ua.slice(0, 500);
  if (nav.globalPrivacyControl === true) hints.gpc = true;
  return hints;
}
