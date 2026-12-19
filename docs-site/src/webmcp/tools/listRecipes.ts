import { fetchAssetJson, optionalString, withBase } from '../assets';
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
  const version = optionalString(args.version)?.toLowerCase();
  const transport = optionalString(args.transport)?.toLowerCase();
  const auth = optionalString(args.auth)?.toLowerCase();
  const tag = optionalString(args.tag)?.toLowerCase();

  const recipes = index.recipes
    .filter((r) => (version ? r.sdk_version.toLowerCase() === version : true))
    .filter((r) => (transport ? r.transport.toLowerCase() === transport : true))
    .filter((r) => (auth ? r.auth.toLowerCase() === auth : true))
    .filter((r) => (tag ? r.tags.some((t) => t.toLowerCase() === tag) : true))
    .map((r) => ({
      ...r,
      json_path: withBase(ctx.baseUrl, r.json_path),
      md_path: withBase(ctx.baseUrl, r.md_path),
      download_url: withBase(ctx.baseUrl, r.download_url),
    }));

  const available = {
    versions: Array.from(new Set(index.recipes.map((r) => r.sdk_version))).sort(),
    transports: Array.from(new Set(index.recipes.map((r) => r.transport))).sort(),
    auth: Array.from(new Set(index.recipes.map((r) => r.auth))).sort(),
    tags: Array.from(new Set(index.recipes.flatMap((r) => r.tags))).sort(),
  };

  return JSON.stringify(
    {
      filters: {
        version: version ?? 'any',
        transport: transport ?? 'any',
        auth: auth ?? 'any',
        tag: tag ?? 'any',
      },
      total: recipes.length,
      unfiltered_total: index.recipes.length,
      recipes,
      available,
      next: recipes.length
        ? 'Call scaffold_project with a recipe_id, or call list_recipes with no arguments for all recipes.'
        : `No recipes matched those filters. Use "any", "*", or empty values (or call list_recipes with no arguments) to return all ${index.recipes.length} recipes.`,
    },
    null,
    2,
  );
}
