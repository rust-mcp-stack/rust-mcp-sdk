import { fetch as wasmFetch, initSync } from "../pkg/cloudflare_conformance_server.js";
import wasmModule from "../pkg/cloudflare_conformance_server_bg.wasm";

let initialized = false;

export default {
  async fetch(request, env, ctx) {
    if (!initialized) {
      initSync({ module: wasmModule });
      initialized = true;
    }
    return wasmFetch(request, env, ctx);
  },
};
