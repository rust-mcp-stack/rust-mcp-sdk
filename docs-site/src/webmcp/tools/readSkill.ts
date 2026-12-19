import { fetchAssetJson, fetchAssetText, optionalString } from '../assets';
import type { ToolContext } from '../types';

interface SkillIndexShape {
  root_skill?: string;
  skills: Array<{ name: string; description: string; path: string; flat_path: string; url?: string }>;
}

function skillListing(index: SkillIndexShape, extra?: Record<string, unknown>): string {
  return JSON.stringify(
    {
      ...extra,
      root_skill: index.root_skill,
      skills: index.skills,
      next: 'Pass name to read a skill, e.g. enable-webmcp or scaffold-mcp-server. Call read_skill with no arguments to list skills again.',
    },
    null,
    2,
  );
}

export async function readSkill(args: Record<string, unknown>, ctx: ToolContext): Promise<string> {
  const index = await fetchAssetJson<SkillIndexShape>(ctx, 'skills/index.json');
  const name = optionalString(args.name);
  if (!name) {
    return skillListing(index);
  }
  if (!/^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/.test(name)) {
    throw new Error('Invalid skill name');
  }
  if (/^(rust-mcp-sdk|SKILL|root)$/i.test(name)) {
    return fetchAssetText(ctx, 'SKILL.md');
  }
  const entry = index.skills.find((s) => s.name === name);
  const candidates = entry ? [entry.path, entry.flat_path] : [`/skills/${name}/SKILL.md`, `/skills/${name}.md`];
  let lastError: unknown;
  for (const candidate of candidates) {
    try {
      return await fetchAssetText(ctx, candidate);
    } catch (error) {
      lastError = error;
    }
  }
  return skillListing(index, {
    found: false,
    requested: name,
    message: `Skill "${name}" was not found. Choose one of the available skills below.`,
    error_detail: (lastError as Error)?.message || 'not found',
  });
}
