import type { WebMcpToolDescriptor } from '../global';

export type WebMcpApiVariant =
  | 'document.modelContext.registerTool'
  | 'navigator.modelContext.registerTool'
  | 'navigator.modelContext.provideContext';

export function detectWebMcpApiVariant(): WebMcpApiVariant | null {
  if (typeof document === 'undefined') return null;
  if (typeof document.modelContext?.registerTool === 'function') {
    return 'document.modelContext.registerTool';
  }
  if (typeof navigator !== 'undefined') {
    if (typeof navigator.modelContext?.registerTool === 'function') {
      return 'navigator.modelContext.registerTool';
    }
    if (typeof navigator.modelContext?.provideContext === 'function') {
      return 'navigator.modelContext.provideContext';
    }
  }
  return null;
}

export function registerWithWebMcp(tools: WebMcpToolDescriptor[]): WebMcpApiVariant | null {
  const variant = detectWebMcpApiVariant();
  if (!variant) return null;
  if (variant === 'document.modelContext.registerTool') {
    for (const tool of tools) document.modelContext?.registerTool?.(tool);
    return variant;
  }
  if (variant === 'navigator.modelContext.registerTool') {
    for (const tool of tools) navigator.modelContext?.registerTool?.(tool);
    return variant;
  }
  navigator.modelContext?.provideContext?.({ tools });
  return variant;
}
