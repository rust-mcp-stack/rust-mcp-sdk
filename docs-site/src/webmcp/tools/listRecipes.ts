import { fetchAssetJson, withBase } from '../assets';
import type { ToolContext } from '../types';

interface RecipeSummary {
  id: string;
  title: string;
  summary: string;
  sdk_version: string;
  transport: string;
  auth: string;
  tags: string[];
  use_case: string;
  json_path: string;
  md_path: string;
  download_url: string;
}

interface RecipeIndexShape {
  recipes: RecipeSummary[];
}

export async function listRecipes(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const index = await fetchAssetJson<RecipeIndexShape>(ctx, 'recipes/index.json');
  const version = typeof args.version === 'string' ? args.version : undefined;
  const transport = typeof args.transport === 'string' ? args.transport : undefined;
  const auth = typeof args.auth === 'string' ? args.auth : undefined;
  const tag = typeof args.tag === 'string' ? args.tag.toLowerCase() : undefined;

  const recipes = index.recipes
    .filter((r) => (version ? r.sdk_version === version : true))
    .filter((r) => (transport ? r.transport === transport : true))
    .filter((r) => (auth ? r.auth === auth : true))
    .filter((r) => (tag ? r.tags.some((t) => t.toLowerCase() === tag) : true))
    .map((r) => ({
      ...r,
      json_path: withBase(ctx.baseUrl, r.json_path),
      md_path: withBase(ctx.baseUrl, r.md_path),
      download_url: withBase(ctx.baseUrl, r.download_url),
    }));

  return JSON.stringify(
    {
      filters: { version, transport, auth, tag },
      total: recipes.length,
      recipes,
      next: recipes.length ? 'Call scaffold_project with a recipe_id and project name.' : 'Try removing a filter or call list_recipes without filters.',
    },
    null,
    2,
  );
}
