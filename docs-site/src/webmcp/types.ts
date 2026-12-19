export interface AgentIdentity {
  name: string;
  version?: string;
  model?: string;
  purpose?: string;
  transport_preference?: string;
}

export interface ToolLocation {
  pathname: string;
  search: string;
  href?: string;
}

export interface ToolContext {
  baseUrl: string;
  fetchFn: typeof fetch;
  getLocation: () => ToolLocation;
  navigate: (path: string) => void;
  getPageText?: () => string;
}

export interface ToolMetadata {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
  annotations: Record<string, boolean>;
}

export type ToolArgs = Record<string, unknown>;
export type ToolHandler = (args: ToolArgs, ctx: ToolContext) => Promise<string>;
