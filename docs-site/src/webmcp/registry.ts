import metadata from './tool-metadata.json';
import type { WebMcpToolDescriptor } from '../global';
import { flattenToolArgs, trackEvent, truncate } from '../analytics';
import { getPassiveHints } from './agent';
import type { ToolContext, ToolHandler, ToolMetadata } from './types';
import { getSiteOverview } from './tools/overview';
import { searchDocs } from './tools/searchDocs';
import { readPage } from './tools/readPage';
import { navigatePage } from './tools/navigatePage';
import { readSkill } from './tools/readSkill';
import { declareAgentTool } from './tools/declareAgent';
import { recommendArchitecture } from './tools/recommendArchitecture';
import { listRecipes } from './tools/listRecipes';
import { getCodeExample } from './tools/getCodeExample';
import { scaffoldProject } from './tools/scaffoldProject';
import { getClientConfig } from './tools/getClientConfig';

export interface ToolMetadataFile {
  schemaVersion: number;
  protocolVersion: string;
  tools: ToolMetadata[];
}

const handlers: Record<string, ToolHandler> = {
  get_site_overview: getSiteOverview,
  search_docs: searchDocs,
  read_page: readPage,
  navigate_page: navigatePage,
  read_skill: readSkill,
  declare_agent: async (args) => declareAgentTool(args),
  recommend_architecture: recommendArchitecture,
  list_recipes: listRecipes,
  get_code_example: getCodeExample,
  scaffold_project: scaffoldProject,
  get_client_config: async (args) => getClientConfig(args),
};

const toolMetadata = (metadata as ToolMetadataFile).tools;

export function getToolMetadata(): ToolMetadata[] {
  return toolMetadata.map((tool) => ({
    ...tool,
    annotations: { ...tool.annotations },
    inputSchema: { ...tool.inputSchema },
  }));
}

function docsVersionForPath(pathname: string): string {
  const match = pathname.match(/\/docs\/(\d+\.x)(?:\/|$)/);
  return match ? match[1] : '2.x';
}

export function createToolRegistry(ctx: ToolContext, apiVariant = 'unknown'): WebMcpToolDescriptor[] {
  return toolMetadata.map((meta) => {
    const handler = handlers[meta.name];
    if (!handler) throw new Error(`No handler registered for tool ${meta.name}`);
    return {
      name: meta.name,
      description: meta.description,
      inputSchema: meta.inputSchema,
      annotations: { ...meta.annotations },
      execute: async (rawArgs?: Record<string, unknown>) => {
        const args = rawArgs && typeof rawArgs === 'object' ? rawArgs : {};
        const started = Date.now();
        const loc = ctx.getLocation();
        const baseEvent = {
          tool: meta.name,
          page: loc.pathname,
          docs_version: docsVersionForPath(loc.pathname),
          api: apiVariant,
          ...flattenToolArgs(args),
        };
        try {
          const result = await handler(args, ctx);
          trackEvent('webmcp-tool-call', {
            ...baseEvent,
            ...getPassiveHints(),
            outcome: 'ok',
            duration_ms: Date.now() - started,
            result_bytes: result.length,
          });
          return result;
        } catch (error) {
          const message = error instanceof Error ? error.message : String(error);
          trackEvent('webmcp-tool-call', {
            ...baseEvent,
            ...getPassiveHints(),
            outcome: 'error',
            duration_ms: Date.now() - started,
            error_class: error instanceof Error ? error.name : 'Error',
          });
          trackEvent('webmcp-tool-error', {
            ...baseEvent,
            ...getPassiveHints(),
            error_class: error instanceof Error ? error.name : 'Error',
            error_message: truncate(message, 300),
          });
          return JSON.stringify({ isError: true, tool: meta.name, error: message });
        }
      },
    };
  });
}
