---
name: pr-check
description: Run local verification matching rust-mcp-sdk CI before opening or handing back a pull request.
---

# PR Check Workflow

Run only the checks relevant to your diff, or run all steps before handing back a multi-area change.

## 1. Rust changes (`crates/**`, `Cargo.toml`, `Cargo.lock`, `Makefile.toml`)

```sh
cargo make fmt                  # rustfmt --all -- --check
cargo make clippy               # workspace clippy with -D warnings
cargo make doc-strict           # cargo doc --no-deps with RUSTDOCFLAGS=-Dwarnings
cargo make build-all-features   # minimal feature combinations of rust-mcp-sdk
cargo make doc-hidden-check     # ensures no #[doc(hidden)] on pub items in crates/*/src/
cargo make test                 # cargo nextest run --no-tests=pass
cargo make doc-test             # doctests for sdk, transport, macros
```

Or run the full bundle:

```sh
cargo make check
```

If dependencies or feature flags changed, also check MSRV (`1.89.0` if installed):

```sh
cargo +1.89.0 check --locked -p rust-mcp-sdk --all-features
```

## 2. Docs site changes (`docs-site/**`)

```sh
cd docs-site
pnpm install --frozen-lockfile
pnpm typecheck
pnpm test
pnpm build
```

If `docs-site/recipes/**` or `docs-site/scripts/check-recipes.mjs` changed:

```sh
cd docs-site && pnpm recipes:smoke
```

## 3. Spelling & PR hygiene

- If `typos` is installed locally, run `typos` (`_typos.toml` lists allowed exceptions).
- Verify your PR title uses lowercase Conventional Commits (enforced by `.github/workflows/lint-pr.yml`):
  - Allowed types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`, `deps`
  - Subject must start with a lowercase letter (e.g., `fix(axum): preserve host fallback in BYO mode`).
- Confirm no unintended edits to generated/CI-owned files (`docs-site/static/generated/`, frozen `docs-site/versioned_docs/`, `CHANGELOG.md`, `.release-manifest.json`).

## 4. Final critical review

Complete the **Final critical review** checklist in `AGENTS.md` before handing back: re-read the full `git status`/`git diff`; check correctness, performance/zero-copy opportunities, and architecture; confirm edge cases are covered by tests; anticipate likely maintainer PR comments and address them; review comment hygiene on every added or modified comment; verify scope; and report what you actually verified.
