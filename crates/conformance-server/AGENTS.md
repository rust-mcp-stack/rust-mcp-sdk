# conformance-server AGENTS.md

Scoped guide for AI agents modifying `crates/conformance-server/` (and the paired `crates/conformance-client/`).

## Rules

- Target spec is **MCP `2026-07-28` (stateless)** — `POST /mcp` only, `GET /health` for readiness, default port `3101` (`MCP_CONFORMANCE_PORT`).
- **Never weaken, skip, or hard-code around a conformance scenario** to make CI pass; fix the underlying SDK/transport behavior instead.
- Keep `CONFORMANCE_VERSION` aligned across `.github/workflows/conformance.yml` and `.github/workflows/tier-check.yml` (currently `0.2.0-alpha.12`).
- Use the `verify-conformance` workflow in [`.agents/skills/verify-conformance/SKILL.md`](../../.agents/skills/verify-conformance/SKILL.md) to run the suite locally.
- See [README.md](README.md) for the fixture inventory (tools, resources, prompts, protocol features).
