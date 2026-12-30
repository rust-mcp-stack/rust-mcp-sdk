import { trackEvent } from '../../analytics';
import { fetchAssetJson, isWildcard, optionalString, withBase } from '../assets';
import type { ToolContext } from '../types';

interface RecipeFile {
  path: string;
  content: string;
  language: string;
}

interface RecipeFull {
  id: string;
  title: string;
  summary: string;
  sdk_version: string;
  transport: string;
  auth: string;
  tags: string[];
  use_case: string;
  architecture: string;
  commands: string[];
  verify: string[];
  next_steps: string[];
  docs_links: string[];
  download_url: string;
  files: RecipeFile[];
}

function substitute(value: string, vars: Record<string, string>): string {
  let out = value;
  for (const [key, val] of Object.entries(vars)) {
    out = out.replaceAll(`{{${key}}}`, val);
  }
  return out;
}

export async function scaffoldProject(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const projectName = optionalString(args.name) ?? 'my-mcp-server';
  if (!/^[a-z][a-z0-9_-]{0,63}$/.test(projectName)) {
    throw new Error('name must be a lowercase project name matching ^[a-z][a-z0-9_-]{0,63}$');
  }
  const recipeId = optionalString(args.recipe_id)?.toLowerCase() ?? 'stdio-server';
  if (!/^[a-z][a-z0-9-]{0,63}$/.test(recipeId)) {
    return JSON.stringify(
      {
        recipe_id: recipeId,
        found: false,
        available_recipes: [],
        message: 'recipe_id must be a lowercase recipe identifier. Call list_recipes to see available recipe IDs.',
      },
      null,
      2,
    );
  }
  let tools: string[] = [];
  if (!isWildcard(args.tools) && args.tools !== undefined) {
    if (!Array.isArray(args.tools) || args.tools.some((t) => typeof t !== 'string' || !/^[a-z][a-z0-9_]{0,63}$/.test(t))) {
      throw new Error('tools must be an array of simple snake_case identifiers');
    }
    tools = Array.from(new Set(args.tools as string[])).slice(0, 20);
  }
  const description = optionalString(args.description)?.slice(0, 200);

  let recipe: RecipeFull;
  try {
    recipe = await fetchAssetJson<RecipeFull>(ctx, `recipes/${recipeId}.json`);
  } catch {
    let availableRecipes: string[] = [];
    try {
      const index = await fetchAssetJson<{ recipes: Array<{ id: string }> }>(ctx, 'recipes/index.json');
      availableRecipes = index.recipes.map((r) => r.id);
    } catch {
      // Keep the empty list if the recipe index is unavailable.
    }
    return JSON.stringify(
      {
        recipe_id: recipeId,
        found: false,
        available_recipes: availableRecipes,
        message: `Recipe "${recipeId}" was not found. Choose one of available_recipes, or call scaffold_project with no arguments for stdio-server.`,
      },
      null,
      2,
    );
  }

  const vars = {
    project_name: projectName,
    crate_name: projectName.replaceAll('-', '_'),
    description: description || recipe.summary,
  };
  const files = recipe.files.map((file) => ({
    path: file.path,
    language: file.language,
    content:
      file.path === 'AGENTS.md' && tools.length
        ? `${substitute(file.content, vars).trimEnd()}\n\n## Requested tools\n\n${tools.map((t) => `- \`${t}\``).join('\n')}\n`
        : substitute(file.content, vars),
  }));
  const commands = recipe.commands.map((c) => substitute(c, vars));
  const verify = recipe.verify.map((v) => substitute(v, vars));
  const nextSteps = recipe.next_steps.map((n) => substitute(n, vars));

  trackEvent('scaffold-generated', {
    recipe_id: recipe.id,
    sdk_version: recipe.sdk_version,
    transport: recipe.transport,
    auth: recipe.auth,
    custom_tool_count: tools.length,
    project_name: projectName,
    file_count: files.length,
    download_url: recipe.download_url,
  });

  return JSON.stringify(
    {
      project_name: projectName,
      recipe_id: recipe.id,
      sdk_version: recipe.sdk_version,
      transport: recipe.transport,
      auth: recipe.auth,
      files,
      commands,
      verify,
      next_steps: nextSteps,
      download_url: withBase(ctx.baseUrl, recipe.download_url),
      docs_links: (recipe.docs_links || []).map((link) => withBase(ctx.baseUrl, link)),
      next_tools: ['get_client_config', 'read_skill'],
    },
    null,
    2,
  );
}
