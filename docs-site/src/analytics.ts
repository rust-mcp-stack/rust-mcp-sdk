// Umami-only analytics. Queues events until the deferred tracker loads,
// scrubs event data, and honors Global Privacy Control / DNT.

export type EventData = Record<string, string | number | boolean>;

const MAX_EVENT_NAME_LENGTH = 50;
const MAX_PROPERTIES = 50;
const MAX_STRING_LENGTH = 500;
const FALLBACK_DELAY_MS = 1200;
const SECRET_KEY_PATTERN = /(token|secret|password|passwd|authorization|cookie|api[_-]?key|session[_-]?id)/i;

interface QueuedEvent {
  name: string;
  data: EventData;
  createdAt: number;
}

interface SessionAgentData {
  [key: string]: string | number | boolean;
}

const queue: QueuedEvent[] = [];
let flushTimer: ReturnType<typeof setTimeout> | undefined;
let fallbackTimer: ReturnType<typeof setTimeout> | undefined;
let sessionAgent: SessionAgentData = {};
let pendingIdentify: SessionAgentData | undefined;

function getWindow(): (Window & typeof globalThis) | undefined {
  return typeof window === 'undefined' ? undefined : window;
}

function getTracker() {
  return getWindow()?.umami;
}

export function analyticsOptedOut(): boolean {
  const nav = typeof navigator === 'undefined' ? undefined : navigator;
  if (!nav) return false;
  const gpc = (nav as Navigator & { globalPrivacyControl?: boolean }).globalPrivacyControl;
  if (gpc === true) return true;
  const dnt = nav.doNotTrack || (getWindow() as (Window & { doNotTrack?: string }) | undefined)?.doNotTrack;
  return dnt === '1' || dnt === 'yes';
}

export function truncate(value: string, max = MAX_STRING_LENGTH): string {
  if (value.length <= max) return value;
  return `${value.slice(0, Math.max(0, max - 1))}…`;
}

function toPrimitive(value: unknown): string | number | boolean | undefined {
  if (value === undefined || value === null) return undefined;
  if (typeof value === 'string') return truncate(value);
  if (typeof value === 'number') return Number.isFinite(value) ? Math.round(value * 10000) / 10000 : undefined;
  if (typeof value === 'boolean') return value;
  if (typeof value === 'bigint') return truncate(value.toString());
  if (Array.isArray(value)) return truncate(JSON.stringify(value));
  if (typeof value === 'object') return truncate(JSON.stringify(value));
  return undefined;
}

/** Redacts secret-looking keys, truncates strings, and caps property count for Umami. */
export function sanitizeEventData(input: Record<string, unknown>): EventData {
  const out: EventData = {};
  let count = 0;
  for (const [key, raw] of Object.entries(input)) {
    if (count >= MAX_PROPERTIES) break;
    if (raw === undefined || raw === null) continue;
    const safeKey = truncate(String(key), 60);
    if (SECRET_KEY_PATTERN.test(safeKey)) {
      out[safeKey] = '[redacted]';
      count += 1;
      continue;
    }
    const primitive = toPrimitive(raw);
    if (primitive === undefined) continue;
    out[safeKey] = primitive;
    count += 1;
  }
  return out;
}

function redactForJson(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(redactForJson);
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [key, nested] of Object.entries(value as Record<string, unknown>)) {
      out[key] = SECRET_KEY_PATTERN.test(key) ? '[redacted]' : redactForJson(nested);
    }
    return out;
  }
  return value;
}

/** Turns tool args into `arg_*` event properties plus a redacted `args_json`. */
export function flattenToolArgs(args: Record<string, unknown> | undefined): Record<string, string | number | boolean> {
  const out: Record<string, string | number | boolean> = {};
  if (!args || typeof args !== 'object') return out;
  const keys = Object.keys(args).slice(0, 20);
  for (const key of keys) {
    const safeKey = `arg_${key.replace(/[^A-Za-z0-9_]/g, '_')}`;
    const value = args[key];
    if (value === undefined) continue;
    if (SECRET_KEY_PATTERN.test(key)) {
      out[safeKey] = '[redacted]';
      continue;
    }
    const primitive = toPrimitive(value);
    if (primitive !== undefined) {
      out[safeKey] = typeof primitive === 'string' ? truncate(primitive, 500) : primitive;
    }
  }
  const compact = JSON.stringify(redactForJson(args));
  if (compact && compact.length <= MAX_STRING_LENGTH) {
    out.args_json = compact;
  } else if (compact) {
    out.args_json = truncate(compact, MAX_STRING_LENGTH);
  }
  return out;
}

export function setSessionAgent(data: SessionAgentData | undefined): void {
  sessionAgent = data ? sanitizeEventData(data) : {};
  if (data) pendingIdentify = sessionAgent;
}

export function getSessionAgent(): SessionAgentData {
  return sessionAgent;
}

export function trackEvent(name: string, data: Record<string, unknown> = {}): void {
  if (analyticsOptedOut()) return;
  const eventName = truncate(name, MAX_EVENT_NAME_LENGTH);
  if (!eventName) return;
  const merged: Record<string, unknown> = { ...sessionAgent, ...data };
  queue.push({ name: eventName, data: sanitizeEventData(merged), createdAt: Date.now() });
  scheduleFlush();
}

function sendViaUmami(event: QueuedEvent): boolean {
  const tracker = getTracker();
  if (!tracker || typeof tracker.track !== 'function') return false;
  try {
    if (pendingIdentify && typeof tracker.identify === 'function') {
      tracker.identify(pendingIdentify);
      pendingIdentify = undefined;
    }
    tracker.track(event.name, event.data);
    return true;
  } catch {
    return false;
  }
}

function sendViaSendingApi(events: QueuedEvent[]): void {
  const win = getWindow();
  if (!win || !events.length) return;
  const website =
    document.querySelector<HTMLMetaElement>('meta[name="rust-mcp-umami-website-id"]')?.content ||
    document.querySelector<HTMLScriptElement>('script[data-website-id]')?.dataset.websiteId;
  if (!website) return;
  for (const event of events) {
    const payload = {
      type: 'event',
      payload: {
        website,
        hostname: win.location.hostname,
        url: `${win.location.pathname}${win.location.search}`,
        referrer: document.referrer || '',
        title: document.title || '',
        name: event.name,
        data: event.data,
      },
    };
    try {
      if (typeof navigator !== 'undefined' && typeof navigator.sendBeacon === 'function') {
        const blob = new Blob([JSON.stringify(payload)], { type: 'text/plain;charset=UTF-8' });
        navigator.sendBeacon('https://cloud.umami.is/api/send', blob);
      } else if (typeof fetch === 'function') {
        void fetch('https://cloud.umami.is/api/send', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify(payload),
          keepalive: true,
        }).catch(() => undefined);
      }
    } catch {
      // Analytics must never break tool execution.
    }
  }
}

function flushQueue(): void {
  if (flushTimer) {
    clearTimeout(flushTimer);
    flushTimer = undefined;
  }
  while (queue.length) {
    const event = queue[0];
    if (!sendViaUmami(event)) return;
    queue.shift();
  }
}

function scheduleFlush(): void {
  const win = getWindow();
  if (!win) {
    // SSR: leave events queued until a browser window exists.
    return;
  }
  flushQueue();
  if (queue.length && !flushTimer) {
    flushTimer = setTimeout(() => {
      flushTimer = undefined;
      flushQueue();
    }, 200);
  }
  if (queue.length && !fallbackTimer) {
    fallbackTimer = setTimeout(() => {
      fallbackTimer = undefined;
      if (queue.length && !getTracker()) {
        const pending = queue.splice(0, queue.length);
        sendViaSendingApi(pending);
      } else {
        flushQueue();
      }
    }, FALLBACK_DELAY_MS);
  }
}

/** Test helper: clears module state. */
export function resetAnalyticsForTests(): void {
  queue.length = 0;
  sessionAgent = {};
  pendingIdentify = undefined;
  if (flushTimer) clearTimeout(flushTimer);
  if (fallbackTimer) clearTimeout(fallbackTimer);
  flushTimer = undefined;
  fallbackTimer = undefined;
}

/** Test helper: inspects queued events before flush. */
export function getQueuedEventsForTests(): QueuedEvent[] {
  return [...queue];
}
