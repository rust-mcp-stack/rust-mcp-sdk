import { assertValidVersion, fetchAssetJson, optionalString } from '../assets';
import { getSnippet, listSnippetTopics } from '../snippets';
import type { ToolContext } from '../types';

interface DocsIndexShape {
  versions: string[];
  latest: string;
}

export async function getCodeExample(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const topicInput = optionalString(args.topic);
  const topic = topicInput ?? 'mcp_tool';
  const index = await fetchAssetJson<DocsIndexShape>(ctx, 'webmcp-search-index.json');
  const version = assertValidVersion(args.version, index.versions, index.latest);
  const snippet = getSnippet(topic);
  if (!snippet) {
    return JSON.stringify(
      {
        topic,
        version,
        found: false,
        available_topics: listSnippetTopics(),
        message: `Unknown topic "${topic}". Choose one of available_topics, or call get_code_example with no arguments for the default mcp_tool snippet.`,
      },
      null,
      2,
    );
  }
  const transport = optionalString(args.transport);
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
