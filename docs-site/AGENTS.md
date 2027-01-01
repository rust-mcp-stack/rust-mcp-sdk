# docs-site AGENTS.md

Scoped guide for AI agents modifying `docs-site/` (Docusaurus 3, `pnpm@10.32.1`, Node >= 20).

## Contributor vs Consumer Assets

- This file and the root `AGENTS.md` are for **contributors editing this repository**.
- `docs-site/agent/` (`SKILL.md`, `skills/`) and generated `llms.txt` / `AGENTS.md` are **consumer-facing assets** published for users building with `rust-mcp-sdk`.

## Commands (run inside `docs-site/`)

```sh
pnpm install --frozen-lockfile
pnpm assets                 # regenerate static/generated/ agent & WebMCP assets
pnpm typecheck              # tsc
pnpm test                   # pnpm assets && vitest run
pnpm build                  # pnpm assets && docusaurus build
pnpm recipes:check          # validate recipe structure
pnpm recipes:smoke          # build and smoke-test recipes
```

## Rules

- `.docs-major` is currently `2` — `docs/` tracks **2.x (MCP `2026-07-28`)**.
- **Admonition titles must use directive label syntax:** `:::note[Title]`, not the legacy `:::note Title`. Because `docusaurus.config.ts` enables `future.v4`, Docusaurus disables `mdx1Compat.admonitions` and legacy space-separated titles render as literal text. Bare `:::note` with no title is fine. `pnpm test` fails on malformed or unbalanced admonitions.
- Do **not** hand-edit `docs-site/static/generated/` (gitignored, built by `scripts/build-agent-assets.mjs`). Edit sources under `docs-site/agent/`, `docs-site/docs/`, or `docs-site/recipes/`.
- Do **not** manually edit frozen `docs-site/versioned_docs/` snapshots unless fixing a specific released-major bug; rolling snapshots are managed by `.github/workflows/docs-version.yml`.
- If you edit `docs-site/recipes/**` or `docs-site/scripts/check-recipes.mjs`, run `pnpm recipes:smoke` (matches `.github/workflows/recipes.yml`).
- Run `pnpm typecheck && pnpm test && pnpm build` before finishing `docs-site/` changes.
