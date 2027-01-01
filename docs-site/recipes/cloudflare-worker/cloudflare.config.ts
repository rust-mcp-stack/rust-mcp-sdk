import { bindings, defineConfig } from "cf/config";

export default defineConfig((ctx) => ({
  worker: {
    name: "{{project_name}}",
    entrypoint: "src/worker.js",
    compatibilityDate: "2026-12-26",
    env: {
      // Local dev keeps explicit localhost bindings. Production defaults to
      // empty allowlists so the starter works immediately after deploy; set
      // exact production host/origin values here before exposing real traffic.
      ALLOWED_HOSTS: bindings.text(
        ctx.mode === "production" ? "" : "localhost,127.0.0.1",
      ),
      ALLOWED_ORIGINS: bindings.text(
        ctx.mode === "production" ? "" : "http://localhost:5173",
      ),
      // Per-IP limit, counted per Cloudflare edge location. Kept generous for
      // interactive clients; tune for your traffic. Omit `scope: "global"`
      // unless your account supports it (otherwise deploys fail with error 10023).
      MCP_RATE_LIMITER: bindings.rateLimit({
        namespace: "1001",
        simple: {
          limit: 120,
          period: 60,
        },
      }),
    },
  },
}));
