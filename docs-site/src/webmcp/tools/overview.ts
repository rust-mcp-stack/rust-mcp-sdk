import { assertValidVersion, fetchAssetJson, fetchAssetText } from '../assets';
import type { ToolContext } from '../types';

interface DocsIndexShape {
  versions: string[];
  latest: string;
}

export async function getSiteOverview(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const index = await fetchAssetJson<DocsIndexShape>(ctx, 'webmcp-search-index.json');
  const version = assertValidVersion(args.version, index.versions, index.latest);
  const llms = await fetchAssetText(ctx, 'llms.txt');
  return [
    `# rust-mcp-sdk docs overview (${version})`,
    '',
    llms.trim(),
    '',
    '---',
    'All WebMCP tools can be called with no arguments. Filter values "any", "*", and "" use the broad/default selection.',
    `Next tools: search_docs, read_skill, recommend_architecture, list_recipes, scaffold_project, get_client_config (current docs version: ${version}).`,
  ].join('\n');
}
