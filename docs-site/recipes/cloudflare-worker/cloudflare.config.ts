import { bindings, defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "{{project_name}}",
    entrypoint: "src/worker.js",
    compatibilityDate: "2026-12-26",
    env: {
      ALLOWED_HOSTS: bindings.text("localhost,127.0.0.1"),
      ALLOWED_ORIGINS: bindings.text("http://localhost:5173"),
    },
  },
});
