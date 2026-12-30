import { fetch as wasmFetch, initSync } from "../pkg/{{crate_name}}.js";
import wasmModule from "../pkg/{{crate_name}}_bg.wasm";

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
