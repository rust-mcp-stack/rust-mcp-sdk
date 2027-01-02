# Changelog

## [2.5.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v2.4.0...rust-mcp-sdk-v2.5.0) (2027-01-02)


### 🚀 Features

* Bump rust-mcp-schema to 2.3.0 and adopt result builders ([#352](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/352)) ([888de94](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/888de94a57535167459addf2107bd0890c409462))


### 🐛 Bug Fixes

* **runtime:** Improve error handling with graceful errors ([f03501f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/f03501f521e743cc98c9986ef81189e05c8c107c))


### 📚 Documentation

* Update Cloudflare Workers documentation and README ([5f53b04](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/5f53b04c0352e1dbc86042a19f3baaf6ba384e2d))

## [2.4.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v2.3.0...rust-mcp-sdk-v2.4.0) (2026-12-30)


### 🚀 Features

* **cloudflare:** Add runtime-free cloudflare workers support, starter, and JWT auth ([66a9067](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/66a9067480073cececf38d8c2ed3966bee7d68bf))
* **cloudflare:** Add runtime-free Workers adapter and streaming MCP ([f754b57](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/f754b578aced4fa0d8de5ded5b32810bb940c65d))
* **cloudflare:** Add stateless Worker adapter and HTTP service ([6d2da58](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6d2da58fa98e5dab0cd6727e193ae5af977adde5))
* **sdk:** Add runtime-free server-stateless feature for wasm ([7c8b8af](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/7c8b8af2d7aff02c015bdbd4ccd6423e646ae272))


### 🚜 Code Refactoring

* **cloudflare:** Harden JWT verifier, split adapter modules, and ([ba649fd](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ba649fdef3ddda749e0ca4d4513a46b3aec249c0))

## [2.3.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v2.2.0...rust-mcp-sdk-v2.3.0) (2026-12-25)


### 🚀 Features

* **sdk:** Add injectable HTTP client abstraction ([#341](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/341)) ([0ba2b89](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0ba2b8904acb7996cd359aa1e5bfc9d62c71ed80))
* **sdk:** Split server-only features from reqwest client stack ([#340](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/340)) ([ce079a1](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ce079a1ca7141818741101e79bf3d70b6a91f1ea))


### 🐛 Bug Fixes

* Macros option schema anyof ([#336](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/336)) ([14fc030](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/14fc0309c05e7652654f1e0c464679fe62d1e219))


### 🚜 Code Refactoring

* **examples:** Update mcp server examples for Actix Web, Axum, Warp, Rocket, and Poem ([#339](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/339)) ([6bb2231](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6bb223176334880b1c6e7c6e194af4e71961f348))

## [2.2.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v2.1.2...rust-mcp-sdk-v2.2.0) (2026-12-20)


### 🚀 Features

* **adapters:** Add BYO mount helpers and Actix task-board examples ([#330](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/330)) ([1a7fb02](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1a7fb02acca8d2c7074fde0839fa747b832f72c8))
* **docs:** Add WebMCP tools, agent assets, and recipes ([#327](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/327)) ([008b2a5](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/008b2a5abe5a7e47df6c328c13336c5982dd40b2))
* **poem:** Add rust-mcp-poem adapter with full feature parity ([#333](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/333)) ([9538db5](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/9538db57157eda20499e1cf940f66cb715f51969))
* **rocket:** Add rust-mcp-rocket adapter with full feature parity ([#332](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/332)) ([28042d6](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/28042d6a3803c809e4b46a224c2e6859cf042f83))

## [2.1.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v2.1.1...rust-mcp-sdk-v2.1.2) (2026-12-18)


### 🐛 Bug Fixes

* Harden URL origin and host parsing ([#326](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/326)) ([2a9b1df](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/2a9b1dfbec70494c77f5d280a755a910f20d38b2))
* **http:** Accept integer and boolean Mcp-Param-* header values ([#318](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/318)) ([b5dfe37](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/b5dfe37b4895fe92b45b2ab5e956914b7f841bc5))
* **http:** Reject non-primitive Mcp-Param arguments before header check ([44b1e4b](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/44b1e4bf274d29c616e79f2a6e2c312f12e87dcc))

## [2.1.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v2.1.0...rust-mcp-sdk-v2.1.1) (2026-12-14)


### 🐛 Bug Fixes

* **auth:** Keep commas inside quoted WWW-Authenticate values ([#313](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/313)) ([af19233](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/af192331c4f97077be7c47d933e90d5e3e2f7919))
* **auth:** Match auth-param names case-insensitively and allow BWS ([#317](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/317)) ([0e18676](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0e18676a99443c6cdb5b2453010459e72f13d170))
* **auth:** Parse multi-challenge WWW-Authenticate headers ([#316](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/316)) ([4cf1e90](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4cf1e90e6f002b669f8cb9c7125be7c6bfb0716a))

## [2.1.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v2.0.1...rust-mcp-sdk-v2.1.0) (2026-11-29)


### 🐛 Bug Fixes

* **auth:** Fail closed when a token has no scope claim ([be55243](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/be55243b6385442c32105373de334119ad074c69))
* **conformance:** Pass Tier 1 with conformance 0.2.0-alpha.12 ([#300](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/300)) ([e029662](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e029662da23f193d38e1b792ecdaad69ac02a0ad))

## [2.0.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v2.0.0...rust-mcp-sdk-v2.0.1) (2026-11-28)


### 🐛 Bug Fixes

* **ci:** Adapt to Rust 1.100 Infallible lint and pin toolchain ([#298](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/298)) ([340065c](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/340065c8175495c93121981c53c38432b9f9f9af))

## [2.0.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v1.1.0...rust-mcp-sdk-v2.0.0) (2026-08-27)


### ⚠ BREAKING CHANGES

* migrate to MCP 2026-07-28 (stateless) ([#240](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/240))

### 🚀 Features

* Migrate to MCP 2026-07-28 (stateless) ([#240](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/240)) ([809faea](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/809faeae4ea4e636653026133f5836987377ab82))

## [1.1.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v1.0.1...rust-mcp-sdk-v1.1.0) (2026-08-26)


### 🚀 Features

* Add mcp_prompt macro and improve mcp_resource macro ([#232](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/232)) ([10fcf33](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/10fcf334512b3e282955131ac8c3077a929df84f))
* Rework mcp_prompt macro with typed from_arguments/render API ([#233](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/233)) ([1ec6838](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1ec68383396c992cef3383eb5c0223795383c8f0))
* **server:** Expose ServerRuntime::shutdown for BYO-server stores ([#234](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/234)) ([292c9ec](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/292c9ec67e4527e6830789d37b2199556aa948ea))


### 🐛 Bug Fixes

* Auth url_base utility function ([483af77](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/483af77cc706cb828918d96b5ae21e6830f303e7))
* Auth-backcompat-discovery ([#221](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/221)) ([6a3999f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6a3999f68a5ba989b54f6581cb9e694e479e7fa8))
* Generic token verifier introspect ([b05e360](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/b05e360c2975b0da8c0e4dc06e4d8f5031ea2a3b))


### 📚 Documentation

* Add versioned Docusaurus site, GitHub Pages deploy & release automation ([#239](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/239)) ([006b7bf](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/006b7bfec21cd41e006ed734505768703343bbb1))

## [1.0.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v1.0.0...rust-mcp-sdk-v1.0.1) (2026-07-26)


### 🐛 Bug Fixes

* Update stale upgrading sections in READMEs ([36a4139](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/36a4139d81f69bd502df5eb90856e094d9922624))

## [1.0.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.10.0...rust-mcp-sdk-v1.0.0) (2026-07-25)


### 🚀 Features

* V1.0.0 release preparation and audit ([#219](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/219)) ([b609d94](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/b609d9491b8308ed106fb1cf8070b57b1edef9b6))


### 🐛 Bug Fixes

* Prevent stdio stderr monitor busy loop ([#216](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/216)) ([fceead9](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/fceead9f571347d456e3550b7506efbe2e44a416))
* Race condition in the Streamable HTTP transport setup ([#197](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/197)) ([44e50c8](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/44e50c8dd51fe7a9feca57c4d854f1e09e81dac1))
* Race free logic , fixing tools-call-sampling and tools-call-elicitation conformance failures. ([48d8b01](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/48d8b013c0174f3a48a2bb13688eeb812f4cdb73))
* Resolve infinite test hang and conformance race with liveness-aware ([#202](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/202)) ([e0d8279](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e0d827930f7ea6eb1b1b494a4aa5bd4cd2ea5ab6))
* **server:** Resolve race condition in SSE transport tear-down ([7586a2b](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/7586a2bcede97fcffb41c5266364d7b0e4bf4f32))

## [0.10.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.9.0...rust-mcp-sdk-v0.10.0) (2026-06-24)


### ⚠ BREAKING CHANGES

* extract Axum to standalone rust-mcp-axum crate ([#146](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/146))
* extract Axum to standalone rust-mcp-axum crate

### 🚀 Features

* 100% MCP server and client conformance ([#185](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/185)) ([9c0c6ef](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/9c0c6ef0d1b8a08c9d406e4890ae99fa06ba9c1b))
* Add allowlist override for JWKS algorithms ([ee680a8](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ee680a8e3ffd4cc5e3c742c619b63c1cba063e43))
* Add MCP conformance server, CI workflow ([#176](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/176)) ([4422d5d](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4422d5d1f9fc2b39acfbf5e16f71c6237a4ff6af))
* Add McpAuthClient for client-side OAuth 2.0 support ([#184](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/184)) ([9d9be73](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/9d9be73aadfc7e23b3417f94db89c2e033b10555))
* Enforce request body size limits with shared McpMountOptions ([#163](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/163)) ([8dd749a](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/8dd749aa9aa5cac9aef8d7a931bb16e947e01a42))
* Extract Axum to standalone rust-mcp-axum crate ([0bd6cf6](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0bd6cf6721b25c1066c702d2bdf752143ad2ecf3))
* Extract Axum to standalone rust-mcp-axum crate ([#146](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/146)) ([ddc5600](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ddc56001cd561aef0eccadd0c3bb788c176575ff))
* Introduce framework-agnostic McpHttpError type ([4199845](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/41998454b9b99b74be090b66aa862211ecfd420b))
* Introduce framework-agnostic McpHttpError type ([#143](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/143)) ([2e3c4ca](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/2e3c4ca25dc2c0eb1d21e7b1be3a2fee7edee8b3))
* **session:** Make session store injectable with bounded default ([#167](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/167)) ([af601b5](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/af601b56e236fe0e10bb5659e7f6ed6b90917d51))


### 🐛 Bug Fixes

* **auth:** Pin JWT validation algorithms to an allowlist ([#148](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/148)) ([c1ee180](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/c1ee1808145fb29ef95b273fdb30bb7139e959eb))
* **auth:** Validate token audience by default ([#149](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/149)) ([1f714bf](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1f714bf728caefcc1f4c07d853ce90b2622456a1))
* Drop lock before sleep, configurable options ([#170](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/170)) ([0f15e56](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0f15e56c7d8a323237a1b463d4735ddc40ac3287))
* **http:** Auto-derive DNS rebinding allowed_hosts from bind address ([#165](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/165)) ([55d8a03](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/55d8a03764921329e0e81f0d406452ca3313bffd))
* **http:** Validate session-id and last-event-id headers ([#169](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/169)) ([67e5a2d](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/67e5a2dacef249191e9355a6fcd4b2bb22e2bb5c))


### ⚡ Performance Improvements

* **auth:** Reuse a shared reqwest::Client with timeouts ([#172](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/172)) ([c644426](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/c64442644076d5dbcd9437245aecff5c36b4fb32))
* Extract POST body as Bytes ([#166](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/166)) ([352a5fd](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/352a5fd890378181dda1f893e91ef4a5e16d6b63))
* Shard session store lock with monotonic time and O(1) capacity check ([#168](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/168)) ([a5181a9](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/a5181a9c62ec95420edd79485654cacd532dbf73))


### 📚 Documentation

* Documentation audit, examples upgrade, and test stabilization ([#174](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/174)) ([667e522](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/667e522f407291b34ec16b8fbd4068586207f2b6))
* Prepare v0.10.0 release ,upgrading.md, and migration guide ([#175](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/175)) ([4086a08](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4086a08742b1d46ff8abb17ce3796727de8e6ec3))


### 🚜 Code Refactoring

* Switch mcp http to framework-agnostic McpHttpError  ([#144](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/144)) ([e0c44c0](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e0c44c0e4f8aaed9bfc59b9274d11c346646a635))
* Switch mcp_http layer to framework-agnostic McpHttpError ([afaf4b1](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/afaf4b1ebfe070f565a1857ed707da678b9d16ae))

## [0.9.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.8.3...rust-mcp-sdk-v0.9.0) (2026-03-13)


### ⚠ BREAKING CHANGES

* update to rust-mcp-schema 0.10 with BTreeMap for deterministic serialization ([#137](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/137))
* introduce McpObserver for telemetry and message monitoring ([#136](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/136))

### 🚀 Features

* Introduce health check handler support ([#135](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/135)) ([88f908e](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/88f908ea4dc9d62c7a4b435660cf28bf1f7a69f8))
* Introduce McpObserver for telemetry and message monitoring ([#136](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/136)) ([58df88f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/58df88f9855224a4395fc092937a9f513f2ead39))
* Update to rust-mcp-schema 0.10 with BTreeMap for deterministic serialization ([#137](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/137)) ([2e6df18](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/2e6df18de13d590a5dae527e90e115c81c658900))


### 🐛 Bug Fixes

* ServerHandler task handling method return types ([#132](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/132)) ([45f1305](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/45f1305784fbec0dff58a42141f0a76f02c02509))

## [0.8.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.8.2...rust-mcp-sdk-v0.8.3) (2026-02-01)

## [0.8.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.8.1...rust-mcp-sdk-v0.8.2) (2026-01-18)


### 🐛 Bug Fixes

* Enable url serde feature to prevent error when auth is enabled ([b31c6fb](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/b31c6fba7f085f751f48ebeb479ad87aa80c3e06))

## [0.8.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.8.0...rust-mcp-sdk-v0.8.1) (2026-01-01)


### 🐛 Bug Fixes

* Make streamable-http feature enabled with hyper-server feature ([ed6b60c](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ed6b60c581d373358b50872cdbaad670da0e2bab))

## [0.8.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.7.4...rust-mcp-sdk-v0.8.0) (2026-01-01)


### ⚠ BREAKING CHANGES

* update to MCP Protocol 2025-11-25, new mcp_icon macro and various improvements ([#120](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/120))

### 🚀 Features

* Introduce mcp_resource and mcp_resource_template macros with documentation and examples (issue [#79](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/79)) ([#123](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/123)) ([6dc3500](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6dc35003692954ae5b627c44598655b02670f05d))
* Update to MCP Protocol 2025-11-25, new mcp_icon macro and various improvements ([#120](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/120)) ([e70f8b7](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e70f8b7e9d4ef028e66d4cd1bf5cd4c96d81adf9))


### 🐛 Bug Fixes

* Refactor examples and update documentation  ([#122](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/122)) ([001bd31](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/001bd31e45ab487313b0cc6710c02077ceb3f3c3))

## [0.7.4](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.7.3...rust-mcp-sdk-v0.7.4) (2025-11-23)


### 🚀 Features

* Add authentication flow support to MCP servers ([#119](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/119)) ([fe467d3](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/fe467d3661a60b6bb1f9d5b53697c1a94dc77c12))


### 🐛 Bug Fixes

* Issue 116 - custom_streamable_http_endpoint ([#117](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/117)) ([6f70e18](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6f70e18233bee5b56cf32e3fd1932973e1d38c6f))

## [0.7.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.7.2...rust-mcp-sdk-v0.7.3) (2025-11-08)


### 🚀 Features

* Refactor and improve middleware pipeline ([#114](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/114)) ([cc45f1c](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/cc45f1c2e6321ef740dda87d229aa51213a06808))

## [0.7.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.7.1...rust-mcp-sdk-v0.7.2) (2025-10-20)


### 🚀 Features

* Add middleware support to mcp_http_handler ([#112](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/112)) ([18b1e6f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/18b1e6f3e9671bfffa4bd59f64dc12fc2e44d818))


### 🚜 Code Refactoring

* Eventstore with better error handling and stability ([#109](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/109)) ([150e3a0](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/150e3a02ba593b2e41b16d2d621e770d292cfa23))

## [0.7.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.7.0...rust-mcp-sdk-v0.7.1) (2025-10-13)


### 🚀 Features

* Add server_supports_completion method ([#104](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/104)) ([6268726](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/62687262a30cce0928435c153b6016d56e85b8ee))
* **server:** Decouple core logic from HTTP server for improved architecture ([#106](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/106)) ([d10488b](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/d10488bac739bf28b45d636129eb598d4dd87fd2))


### ⚡ Performance Improvements

* Remove unnecessary mutex in the session store ([ea5d580](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ea5d58013ac051f2bbe7e9f5b3a20a3220e66c9b))


### 🚜 Code Refactoring

* Expose Store Traits and add ToMcpServerHandler for Improved Framework Flexibility ([#107](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/107)) ([5bf54d6](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/5bf54d6d442d6cb854242697fa50c29bca0b8483))

## [0.7.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.6.3...rust-mcp-sdk-v0.7.0) (2025-09-19)


### ⚠ BREAKING CHANGES

* add Streamable HTTP Client , multiple refactoring and improvements ([#98](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/98))
* update ServerHandler and ServerHandlerCore traits ([#96](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/96))

### 🚀 Features

* Add elicitation macros and add elicit_input() method ([#99](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/99)) ([3ab5fe7](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/3ab5fe73aaa10de2b5b23caee357ac15b37c845f))
* Add Streamable HTTP Client , multiple refactoring and improvements ([#98](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/98)) ([abb0c36](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/abb0c36126b0a397bc20a1de36c5a5a80924a01e))
* Add tls-no-provider feature ([#97](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/97)) ([5dacceb](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/5dacceb0c2d18b8334744a13d438c6916bb7244c))
* Event store support for resumability ([#101](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/101)) ([08742bb](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/08742bb9636f81ee79eda4edc192b3b8ed4c7287))
* Update ServerHandler and ServerHandlerCore traits ([#96](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/96)) ([a2d6d23](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/a2d6d23ab59fbc34d04526e2606f747f93a8468c))

## [0.6.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.6.2...rust-mcp-sdk-v0.6.3) (2025-08-31)

## [0.6.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.6.1...rust-mcp-sdk-v0.6.2) (2025-08-30)


### 🐛 Bug Fixes

* Tool-box macro panic on invalid requests ([#92](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/92)) ([54cc8ed](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/54cc8edb55c41455dd9211f296560e7a792a7b9c))

## [0.6.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.6.0...rust-mcp-sdk-v0.6.1) (2025-08-28)


### 🐛 Bug Fixes

* Session ID access in handlers and add helper for listing active ([#90](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/90)) ([f2f0afb](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/f2f0afb542f6ff036a28cf01e102b27ce940665b))

## [0.6.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.5.3...rust-mcp-sdk-v0.6.0) (2025-08-19)


### ⚠ BREAKING CHANGES

* improve request ID generation, remove deprecated methods and adding improvements

### 🚀 Features

* Improve request ID generation, remove deprecated methods and adding improvements ([95b91aa](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/95b91aad191e1b8777ca4a02612ab9183e0276d3))

## [0.5.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.5.2...rust-mcp-sdk-v0.5.3) (2025-08-19)


### 🐛 Bug Fixes

* Handle missing client details and abort keep-alive task on drop ([#83](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/83)) ([308b1db](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/308b1dbd1744ff06046902303d8bcd6c3a92ffbe))

## [0.5.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.5.1...rust-mcp-sdk-v0.5.2) (2025-08-16)


### 🚀 Features

* Integrate list root and client info into hyper runtime ([36dfa4c](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/36dfa4cdc821e958ffe78b909ed28f5577d113c8))


### 🐛 Bug Fixes

* Abort keep-alive task when transport is removed ([#82](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/82)) ([1ca8e49](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1ca8e49860e990c3562623e75dd723b0d1dc8256))
* Ensure server-initiated requests include a valid request_id ([#80](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/80)) ([5f9a966](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/5f9a966bb523bf61daefcff209199bc774fa5ed6))

## [0.5.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.5.0...rust-mcp-sdk-v0.5.1) (2025-08-12)


### 🚀 Features

* Add Streamable HTTP Support to MCP Server ([#76](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/76)) ([1864ce8](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1864ce85775912ef6062d70cf9a3dcaf18cf7308))
* Update examples and docs for streamable http ([#77](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/77)) ([e714482](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e714482e65d8b4ff6e0942b15609f920d78235d9))


### 📚 Documentation

* Update readme ([31d5d67](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/31d5d672bf340292a6f54961bab09afbe468539e))
* Update readme ([470a51a](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/470a51a8bf8b0ed78b8dfb171e43eb847d8a0666))

## [0.5.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.4.7...rust-mcp-sdk-v0.5.0) (2025-07-03)


### ⚠ BREAKING CHANGES

* implement support for the MCP protocol version 2025-06-18 ([#73](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/73))

### 🚀 Features

* Implement support for the MCP protocol version 2025-06-18 ([#73](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/73)) ([6a24f78](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6a24f782a7314c3adf302e0c24b42d3fcaae8753))


### 🐛 Bug Fixes

* Address issue with improper server start failure handling ([#72](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/72)) ([fc4d664](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/fc4d6646e050ab84ab15fcd8a2f95109df4af256))
* Exclude assets from published packages ([#70](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/70)) ([0b73873](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0b738738939708449d9037abbc563d9470f55f8a))

## [0.4.7](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.4.6...rust-mcp-sdk-v0.4.7) (2025-06-29)


### 🚀 Features

* Make hyper optional ([#63](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/63)) ([8dd95a2](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/8dd95a2a112d6c661ddc3deede2dd606b4ff743b))

## [0.4.6](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.4.5...rust-mcp-sdk-v0.4.6) (2025-06-23)


### 🐛 Bug Fixes

* Allow optional trailing commas in tool_box macro ([#58](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/58)) ([ce0cc4f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ce0cc4f564a95d964f28e4f52e8d4fa5d4ae9e60))

## [0.4.5](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.4.4...rust-mcp-sdk-v0.4.5) (2025-06-20)

## [0.4.4](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.4.3...rust-mcp-sdk-v0.4.4) (2025-06-20)


### 🚀 Features

* Enable rustls support in reqwest ([d6c6293](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/d6c6293c4ac66fadafee7385b80e0f4cd002e7e4))

## [0.4.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.4.2...rust-mcp-sdk-v0.4.3) (2025-06-17)


### 🚀 Features

* Improve schema version configuration using Cargo features ([#51](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/51)) ([836e765](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/836e765613bcaf61b71bb8e0ffe7c9e2877feb22))

## [0.4.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.4.1...rust-mcp-sdk-v0.4.2) (2025-05-30)


### 🚀 Features

* Multi protocol version - phase 1 ([#49](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/49)) ([4c4daf0](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4c4daf0b1dce2554ecb7ed4fb723a1c3dd07e541))

## [0.4.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.4.0...rust-mcp-sdk-v0.4.1) (2025-05-28)

## [0.4.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.3.3...rust-mcp-sdk-v0.4.0) (2025-05-28)


### ⚠ BREAKING CHANGES

* make rust-mcp-sdk the sole dependency ([#43](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/43))

### 🚀 Features

* Make rust-mcp-sdk the sole dependency ([#43](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/43)) ([d1973ca](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/d1973ca037c1c6367261bb48a9a4ec89c3a448ac))

## [0.3.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.3.2...rust-mcp-sdk-v0.3.3) (2025-05-25)


### 🐛 Bug Fixes

* Prevent termination caused by client using older mcp schema versions ([#40](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/40)) ([084d9d3](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/084d9d36c37c135256873bffd46d2ca03a1fb330))

## [0.3.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.3.1...rust-mcp-sdk-v0.3.2) (2025-05-25)


### 🚀 Features

* Improve build process and dependencies ([#38](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/38)) ([e88c4f1](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e88c4f1c4c4743b13aedbf2a3d65fedb12942555))

## [0.3.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.3.0...rust-mcp-sdk-v0.3.1) (2025-05-24)

## [0.3.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.2.6...rust-mcp-sdk-v0.3.0) (2025-05-23)


### ⚠ BREAKING CHANGES

* update crates to default to the latest MCP schema version. ([#35](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/35))

### 🚀 Features

* Update crates to default to the latest MCP schema version. ([#35](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/35)) ([6cbc3da](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6cbc3da9d99d62723643000de74c4bd9e48fa4b4))

## [0.2.6](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.2.5...rust-mcp-sdk-v0.2.6) (2025-05-20)

## [0.2.5](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.2.4...rust-mcp-sdk-v0.2.5) (2025-05-20)


### 🚀 Features

* Add sse transport support ([#32](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/32)) ([1cf1877](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1cf187757810e142e97216476ca73ecba020c320))

## [0.2.4](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.2.3...rust-mcp-sdk-v0.2.4) (2025-05-01)


### 📚 Documentation

* Update documentation ([#26](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/26)) ([4cf3cb1](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4cf3cb1db8effe10632adb32e7a350cdcdedd69b))

## [0.2.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.2.2...rust-mcp-sdk-v0.2.3) (2025-05-01)


### 🐛 Bug Fixes

* Remove unnecessary error wrapper ([#24](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/24)) ([b919fba](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/b919fbabd143125df35486f9fd0d5af0c156a2d8))

## [0.2.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.2.1...rust-mcp-sdk-v0.2.2) (2025-04-26)


### 🚀 Features

* Upgrade to rust-mcp-schema v0.4.0 ([#21](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/21)) ([819d113](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/819d1135b469e4aa8e857c81e25c81c331084fb1))


### 🐛 Bug Fixes

* Capture launch errors in client-runtime ([#19](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/19)) ([c0d05ab](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/c0d05ab73b1ac7edc7c410f2f14f0b86d4343c1d))

## [0.2.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.2.0...rust-mcp-sdk-v0.2.1) (2025-04-20)


### 🚀 Features

* Introduce Cargo features to isolate client and server code ([#18](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/18)) ([1fa9a6f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1fa9a6f60ec2ece34b68e49855c13489a0889d48))


### 📚 Documentation

* Add projects list to readme ([#16](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/16)) ([deee010](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/deee010c84228c00a7f4426d560f7ceb5d2d274f))

## [0.2.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.3...rust-mcp-sdk-v0.2.0) (2025-04-16)


### ⚠ BREAKING CHANGES

* naming & less constrained dependencies ([#8](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/8))

### 🚜 Code Refactoring

* Naming & less constrained dependencies ([#8](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/8)) ([2aa469b](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/2aa469b1f7f53f6cda23141c961467ece738047e))

## [0.1.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.2...rust-mcp-sdk-v0.1.3) (2025-04-05)


### 🚀 Features

* Update to latest version of rust-mcp-schema ([#9](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/9)) ([05f4729](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/05f47296e7ef5eff93c5c4e7370a2d1c055328b5))

## [0.1.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.1...rust-mcp-sdk-v0.1.2) (2025-03-30)


### 🚀 Features

* Re-export transport and macros for seamless user experience ([#4](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/4)) ([ff9e3af](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ff9e3af0e43a6e915f968445b1fbdb54a5069a8b))


### 📚 Documentation

* Add step by step guide to the project to help getting started quickly ([#6](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/6)) ([571f36a](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/571f36a452164bea24065eddb8d8591f665f2d80))

## [0.1.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.0...rust-mcp-sdk-v0.1.1) (2025-03-29)


### Bug Fixes

* Update crate readme links and docs ([#2](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/2)) ([4f8a5b7](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4f8a5b74559b97bf9e7229c120c383caf7f53a36))

## [0.1.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.0...rust-mcp-sdk-v0.1.0) (2025-03-29)


### Features

* Initial release v0.1.0 ([4c08beb](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4c08beb73b102c77e65b724b284008071b7f5ef4))

## [0.1.7](https://github.com/hashemix/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.6...rust-mcp-sdk-v0.1.7) (2025-03-24)


### Bug Fixes

* Them all ([2f4990f](https://github.com/hashemix/rust-mcp-sdk/commit/2f4990fbeb9ef5e5b40a7ccb31e9583e318a36ad))

## [0.1.6](https://github.com/hashemix/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.5...rust-mcp-sdk-v0.1.6) (2025-03-24)


### Bug Fixes

* Sdk ([75fded9](https://github.com/hashemix/rust-mcp-sdk/commit/75fded976925cf24c25cdffacab7f31e468c0f08))

## [0.1.5](https://github.com/hashemix/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.4...rust-mcp-sdk-v0.1.5) (2025-03-24)


### Bug Fixes

* Sdk change ([5a4d636](https://github.com/hashemix/rust-mcp-sdk/commit/5a4d63675bf71bf26443453d9f00bf91b49d29d1))

## [0.1.4](https://github.com/hashemix/rust-mcp-sdk/compare/rust-mcp-sdk-v0.1.3...rust-mcp-sdk-v0.1.4) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))

## [0.1.3](https://github.com/hashemix/rust-mcp-sdk/compare/v0.1.2...v0.1.3) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))

## [0.1.2](https://github.com/hashemix/rust-mcp-sdk/compare/v0.1.1...v0.1.2) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))

## [0.1.1](https://github.com/hashemix/rust-mcp-sdk/compare/Rust MCP SDK-v0.1.0...Rust MCP SDK-v0.1.1) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))
