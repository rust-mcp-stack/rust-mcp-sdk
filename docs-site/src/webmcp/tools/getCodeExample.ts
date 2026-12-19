import { assertValidVersion, fetchAssetJson } from '../assets';
import { getSnippet, listSnippetTopics } from '../snippets';
import type { ToolContext } from '../types';

interface DocsIndexShape {
  versions: string[];
  latest: string;
}

export async function getCodeExample(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const topic = typeof args.topic === 'string' ? args.topic.trim() : '';
  if (!topic) throw new Error(`topic is required. Available topics: ${listSnippetTopics().join(', ')}`);
  const index = await fetchAssetJson<DocsIndexShape>(ctx, 'webmcp-search-index.json');
  const version = assertValidVersion(args.version, index.versions, index.latest);
  const snippet = getSnippet(topic);
  if (!snippet) {
    throw new Error(`Unknown topic "${topic}". Available topics: ${listSnippetTopics().join(', ')}`);
  }
  const transport = typeof args.transport === 'string' ? args.transport : undefined;
  return JSON.stringify(
    {
      topic,
      version,
      ...(transport ? { transport } : {}),
      title: snippet.title,
      language: snippet.language,
      code: snippet.code,
      notes: snippet.notes,
      ...(snippet.recipe ? { related_recipe: snippet.recipe } : {}),
      ...(version !== index.latest
        ? {
            version_note: `Snippets are written for rust-mcp-sdk ${index.latest}. For ${version} API differences, read the ${version} docs mirror (${ctx.baseUrl}md/${version}/...).`,
          }
        : {}),
      next_tools: ['list_recipes', 'scaffold_project'],
    },
    null,
    2,
  );
}
