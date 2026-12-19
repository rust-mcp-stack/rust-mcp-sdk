# Documentation Site

The [rust-mcp-sdk documentation](https://rust-mcp-stack.github.io/rust-mcp-sdk/), built with [Docusaurus](https://docusaurus.io/) and managed with [pnpm](https://pnpm.io/).

## Quick start

```bash
pnpm install        # first time / after package.json changes
pnpm start          # dev server with hot reload
pnpm build          # production build → build/
pnpm typecheck      # TypeScript check
pnpm test           # Vitest suite
```

Requires Node >= 20.

## Tests and checks

Run from `docs-site/`:

| Command | What it checks | Requirements |
|---|---|---|
| `pnpm test` | Vitest: WebMCP tools/registration/analytics plus recipe invariants (manifest ↔ folders, placeholders, dependency requirements, `docs_links`, generated JSON/tarballs, `scaffold_project`) | Node, <1s |
| `pnpm recipes:check` | Copies each recipe to `.recipe-check/`, fills placeholders, points `rust-mcp-*` at workspace crates, runs `cargo check` | Rust toolchain |
| `pnpm recipes:smoke` | Everything in `recipes:check`, plus `cargo build` and a runtime smoke test (`server/discover` + tool call over stdio/HTTP; VM check for the WebMCP bridge) | Rust toolchain |
| `pnpm recipes:check:registry` | Compiles recipes against published crates.io versions instead of workspace paths | Rust toolchain + network |
| `pnpm typecheck` | TypeScript | Node |
| `pnpm build` | Full Docusaurus production build | Node |

`pnpm test` and `pnpm build` regenerate `static/generated/` first with `pnpm assets`. Running `vitest` directly requires `pnpm assets` beforehand.

Recipe script flags: `--recipe <id>` (single recipe), `--keep` (keep `.recipe-check/<id>/` for inspection), `--runtime` (build + smoke), `--registry` (published crates). `.recipe-check/` is gitignored.

### When checks run

| Trigger | `docs.yml`: typecheck, `pnpm test`, build | `recipes.yml`: `recipes:smoke` |
|---|---|---|
| PR / push to `main` touching `docs-site/**` | yes | only when `docs-site/recipes/**`, `docs-site/scripts/check-recipes.mjs`, `crates/**`, `Cargo.toml`, or `Cargo.lock` changed |
| `workflow_dispatch` | manual | manual (`recipes:smoke`) + `recipes:check:registry` |

Deployment in `docs.yml` only runs on pushes to `main`.

### What to run locally

- Docs/content edits: `pnpm test` and `pnpm build`
- `recipes/**` edits: `pnpm recipes:smoke`
- `crates/**` API changes: `pnpm recipes:check`
- Before a release: `pnpm recipes:check:registry`

## How docs are organized

| Path | What it is | Editable? |
|------|-----------|-----------|
| `docs/` | In-progress docs ("current") — hidden from the site, used as the source for future snapshots | ✅ yes |
| `versioned_docs/version-{major}.x/` | Served snapshot per major line (e.g. `/docs/2.x/`, `/docs/1.x/`); `2.x` is refreshed from `docs/`, `1.x` is frozen | ✅ manual |
| `versions.json` / `version-labels.json` | Which snapshots exist / dropdown labels (exact for current line, major-only for archived) | ✅ manual (see "Version model") |
| `sidebars.ts` | Navigation for latest docs **and** the template for snapshot sidebars | ✅ yes |
| `.docs-major` | The major that `docs/` currently describes (e.g. `2`) — informational only | ✅ manual |

Snapshot URLs are stable (`/docs/1.x/…` never changes). Labels show the exact release for the current line (`2.1.1 (latest)`) and major-only for archived lines (`1.x`); exact versions do not create new docs versions.

## Version model

The site deliberately decouples **default** from **latest**:

- The first entry of `versions.json` is the **latest** and is served at `/docs`
  by default (`DEFAULT_VERSION` passes it to `lastVersion`), shown in the
  dropdown with a `(latest)` suffix (e.g. `2.1.1 (latest)`).
- Older entries are archived lines served at `/docs/<major>.x/` and labelled
  major-only (e.g. `1.x`).
- The in-progress `docs/` folder ("current") is hidden from the site via
  `includeCurrentVersion: false`.
- Snapshots are per major line (`versioned_docs/version-1.x`, `version-2.x`).
  A patch/minor release refreshes the existing major snapshot in place.

Stable `rust-mcp-sdk-v*` releases automatically refresh the rolling major snapshot from `docs/` via the `Version Docs` workflow: the released line's label is set to the exact version, older lines are relabelled major-only, and the first entry of `versions.json` becomes the default `/docs` version. The `.docs-major` gate skips prereleases, companion-crate releases, and releases for a different major, so archived snapshots are never overwritten.

## Deployment vs. versioning

These are independent:

| Event | What happens |
|-------|--------------|
| Merge any `docs-site/**` change to `main` | Deploys immediately — no release needed |
| Publish a stable `rust-mcp-sdk-v*` release | `Version Docs` refreshes the matching major snapshot, sets that line's label to the exact release, relabels older lines major-only, and pushes (triggers a docs deploy) |
| Publish a prerelease, companion-crate release, or another major | Docs are untouched (skipped by the tag filter / `.docs-major` gate) |
| Run the `Version Docs` workflow manually (`workflow_dispatch`) | Snapshots `docs/` into the given major's folder on demand |

## Common scenarios to keep in mind

**Fixing a typo or updating content**
Edit the file under `docs/` **and** refresh the `2.x` snapshot (see "Manually
refreshing a snapshot" — `docs/` is hidden from the site), open a PR, merge.
Live after deploy.

**Adding a new page**
Create `docs/<section>/<page>.mdx` **and** register it in `sidebars.ts` — unregistered pages build but never appear in navigation. This applies to every future version snapshot too.

**Releasing a patch/minor (e.g. `v2.1.2`, `v2.2.0`)**
Automatic: merging the release PR publishes the release and `Version Docs`
re-snapshots `docs/` into `version-{major}.x/`, sets the `2.x` label to the new
exact version (e.g. `2.1.2 (latest)`), keeps archived labels major-only, and
pushes the update. To refresh manually, run the workflow (`workflow_dispatch`)
with the version number.

**Releasing a new major whose docs aren't ready yet (e.g. `v3.0.0`)**
Publish the release normally — the `.docs-major` gate skips the docs snapshot.
When the docs are ready, follow the next scenario.

**Releasing a new major whose docs ARE ready**
1. Rewrite `docs/` for the new major and update `docs-site/.docs-major` (e.g. to `3`).
2. Publish the release (or trigger `Version Docs` manually with the version
   number). It snapshots `docs/` into `version-3.x/`, adds `3.x` to the front of
   `versions.json`, labels `3.x` with the exact release, relabels `2.x`/`1.x`
   major-only, and `DEFAULT_VERSION` picks the first entry — so 3.x becomes the
   default `/docs` version automatically.

**Maintaining a superseded major (e.g. v1 after v2 ships)**
A superseded major's snapshot is frozen — the `.docs-major` gate prevents
releases of other majors from re-snapshotting it. To update it:

- Edit files under `versioned_docs/version-{major}.x/` **directly** (safe once superseded — nothing re-snapshots it).
- If you add a new page, also add it to `versioned_sidebars/version-{major}.x-sidebars.json`.
- Keep its label major-only (`2.x`); the release workflow enforces this automatically.

**Broken links fail CI**
The site builds with `onBrokenLinks: 'throw'`. If CI fails after a docs change, check for a bad link first. Relative links between pages are preferred over absolute paths.

### Manually refreshing a snapshot

Two equivalent ways:

**A. Via GitHub Actions (preferred)**
Run the `Version Docs` workflow (`workflow_dispatch`) with the target version (e.g. `2.1.2`). It snapshots `docs/` into `versioned_docs/version-{major}.x/`, adds/updates `versions.json` and `version-labels.json` (exact label for the refreshed line, major-only for archived lines), and pushes (which triggers the deploy).

**B. Locally**
```bash
cd docs-site
rm -rf versioned_docs/version-2.x versioned_sidebars/version-2.x-sidebars.json
node -e "const fs=require('fs');const v=JSON.parse(fs.readFileSync('versions.json'));const i=v.indexOf('2.x');if(i>=0)v.splice(i,1);fs.writeFileSync('versions.json',JSON.stringify(v,null,2)+'\n');"
pnpm docusaurus docs:version 2.x
# then set the 2.x label in version-labels.json to the release version
```

Committing these changes under `docs-site/**` triggers the deploy automatically.
