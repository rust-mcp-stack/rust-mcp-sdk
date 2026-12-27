import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "cloudflare-conformance-server",
    entrypoint: "src/worker.js",
    compatibilityDate: "2026-12-26",
  },
});
