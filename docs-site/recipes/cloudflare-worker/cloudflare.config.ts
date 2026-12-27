import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "{{project_name}}",
    entrypoint: "src/worker.js",
    compatibilityDate: "2026-12-26",
  },
});
