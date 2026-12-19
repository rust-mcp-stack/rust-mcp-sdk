// Umami analytics tracker (https://umami.is/docs/tracker) injected via
// headTags in docusaurus.config.ts for production builds only.
export interface UmamiTracker {
  track(event?: string, data?: Record<string, unknown>): void;
  identify?(dataOrId: Record<string, unknown> | string, data?: Record<string, unknown>): void;
}

export interface WebMcpToolDescriptor {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
  annotations?: Record<string, boolean>;
  execute: (args: Record<string, unknown>) => unknown;
}

export interface WebMcpModelContext {
  registerTool?: (tool: WebMcpToolDescriptor) => void;
  provideContext?: (context: { tools: WebMcpToolDescriptor[] }) => void;
}

declare global {
  interface Window {
    umami?: UmamiTracker;
    __rustMcpWebmcpRegistered?: boolean;
    docusaurus?: unknown;
  }

  interface Navigator {
    modelContext?: WebMcpModelContext;
  }

  interface Document {
    modelContext?: WebMcpModelContext;
  }
}

export {};
