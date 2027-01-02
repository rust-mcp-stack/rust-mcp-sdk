# Changelog

## [2.5.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v2.4.0...rust-mcp-extra-v2.5.0) (2027-01-02)


### 🚀 Features

* Bump rust-mcp-schema to 2.3.0 and adopt result builders ([#352](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/352)) ([888de94](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/888de94a57535167459addf2107bd0890c409462))


### 🐛 Bug Fixes

* **runtime:** Improve error handling with graceful errors ([f03501f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/f03501f521e743cc98c9986ef81189e05c8c107c))

## [2.4.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v2.3.0...rust-mcp-extra-v2.4.0) (2026-12-30)


### 🚀 Features

* **cloudflare:** Add runtime-free cloudflare workers support, starter, and JWT auth ([66a9067](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/66a9067480073cececf38d8c2ed3966bee7d68bf))
* **sdk:** Add runtime-free server-stateless feature for wasm ([7c8b8af](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/7c8b8af2d7aff02c015bdbd4ccd6423e646ae272))

## [2.3.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v2.2.0...rust-mcp-extra-v2.3.0) (2026-12-25)


### 🚀 Features

* **sdk:** Split server-only features from reqwest client stack ([#340](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/340)) ([ce079a1](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ce079a1ca7141818741101e79bf3d70b6a91f1ea))

## [2.2.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v2.1.2...rust-mcp-extra-v2.2.0) (2026-12-20)


### 🚀 Features

* **adapters:** Add BYO mount helpers and Actix task-board examples ([#330](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/330)) ([1a7fb02](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1a7fb02acca8d2c7074fde0839fa747b832f72c8))

## [2.1.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v2.1.1...rust-mcp-extra-v2.1.2) (2026-12-18)


### 📚 Documentation

* **v2.x:** Documentation website for MCP 2026-07-28 ([#325](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/325)) ([26fcda0](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/26fcda0697487496646504e2a7fc85e320934e23))

## [2.1.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v2.1.0...rust-mcp-extra-v2.1.1) (2026-12-14)

## [2.1.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v2.0.1...rust-mcp-extra-v2.1.0) (2026-11-29)


### 🐛 Bug Fixes

* **auth:** Fail closed when a token has no scope claim ([be55243](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/be55243b6385442c32105373de334119ad074c69))

## [2.0.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v2.0.0...rust-mcp-extra-v2.0.1) (2026-11-28)


### 🐛 Bug Fixes

* **ci:** Adapt to Rust 1.100 Infallible lint and pin toolchain ([#298](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/298)) ([340065c](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/340065c8175495c93121981c53c38432b9f9f9af))

## [2.0.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v1.0.2...rust-mcp-extra-v2.0.0) (2026-08-27)


### ⚠ BREAKING CHANGES

* migrate to MCP 2026-07-28 (stateless) ([#240](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/240))

### 🚀 Features

* Migrate to MCP 2026-07-28 (stateless) ([#240](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/240)) ([809faea](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/809faeae4ea4e636653026133f5836987377ab82))

## [1.0.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v1.0.1...rust-mcp-extra-v1.0.2) (2026-08-26)


### 🐛 Bug Fixes

* Generic token verifier introspect ([b05e360](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/b05e360c2975b0da8c0e4dc06e4d8f5031ea2a3b))


### 📚 Documentation

* Add versioned Docusaurus site, GitHub Pages deploy & release automation ([#239](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/239)) ([006b7bf](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/006b7bfec21cd41e006ed734505768703343bbb1))

## [1.0.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v1.0.0...rust-mcp-extra-v1.0.1) (2026-07-26)

## [1.0.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.3.3...rust-mcp-extra-v1.0.0) (2026-07-25)


### 🚀 Features

* V1.0.0 release preparation and audit ([#219](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/219)) ([b609d94](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/b609d9491b8308ed106fb1cf8070b57b1edef9b6))

## [0.3.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.3.2...rust-mcp-extra-v0.3.3) (2026-06-24)

## [0.3.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.3.1...rust-mcp-extra-v0.3.2) (2026-06-24)

## [0.3.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.3.0...rust-mcp-extra-v0.3.1) (2026-06-24)

## [0.3.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.2.4...rust-mcp-extra-v0.3.0) (2026-06-24)


### ⚠ BREAKING CHANGES

* extract Axum to standalone rust-mcp-axum crate ([#146](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/146))
* extract Axum to standalone rust-mcp-axum crate

### 🚀 Features

* Add allowlist override for JWKS algorithms ([ee680a8](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ee680a8e3ffd4cc5e3c742c619b63c1cba063e43))
* Extract Axum to standalone rust-mcp-axum crate ([0bd6cf6](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0bd6cf6721b25c1066c702d2bdf752143ad2ecf3))
* Extract Axum to standalone rust-mcp-axum crate ([#146](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/146)) ([ddc5600](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ddc56001cd561aef0eccadd0c3bb788c176575ff))


### 🐛 Bug Fixes

* **auth:** Pin JWT validation algorithms to an allowlist ([#148](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/148)) ([c1ee180](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/c1ee1808145fb29ef95b273fdb30bb7139e959eb))
* **auth:** Validate token audience by default ([#149](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/149)) ([1f714bf](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1f714bf728caefcc1f4c07d853ce90b2622456a1))
* Update getting started document ([#162](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/162)) ([3e22cfe](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/3e22cfee318a104f5c3a0e28a8e0b04410612c32))


### ⚡ Performance Improvements

* **auth:** Reuse a shared reqwest::Client with timeouts ([#172](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/172)) ([c644426](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/c64442644076d5dbcd9437245aecff5c36b4fb32))


### 📚 Documentation

* Documentation audit, examples upgrade, and test stabilization ([#174](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/174)) ([667e522](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/667e522f407291b34ec16b8fbd4068586207f2b6))


### 🚜 Code Refactoring

* Switch mcp http to framework-agnostic McpHttpError  ([#144](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/144)) ([e0c44c0](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e0c44c0e4f8aaed9bfc59b9274d11c346646a635))
* Switch mcp_http layer to framework-agnostic McpHttpError ([afaf4b1](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/afaf4b1ebfe070f565a1857ed707da678b9d16ae))

## [0.2.4](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.2.3...rust-mcp-extra-v0.2.4) (2026-03-13)

## [0.2.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.2.2...rust-mcp-extra-v0.2.3) (2026-02-01)

## [0.2.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.2.1...rust-mcp-extra-v0.2.2) (2026-01-18)

## [0.2.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.2.0...rust-mcp-extra-v0.2.1) (2026-01-01)

## [0.2.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.1.4...rust-mcp-extra-v0.2.0) (2026-01-01)


### ⚠ BREAKING CHANGES

* update to MCP Protocol 2025-11-25, new mcp_icon macro and various improvements ([#120](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/120))

### 🚀 Features

* Update to MCP Protocol 2025-11-25, new mcp_icon macro and various improvements ([#120](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/120)) ([e70f8b7](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e70f8b7e9d4ef028e66d4cd1bf5cd4c96d81adf9))

## [0.1.4](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.1.3...rust-mcp-extra-v0.1.4) (2025-11-23)


### 🚀 Features

* Add authentication flow support to MCP servers ([#119](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/119)) ([fe467d3](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/fe467d3661a60b6bb1f9d5b53697c1a94dc77c12))

## [0.1.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.1.2...rust-mcp-extra-v0.1.3) (2025-11-08)


### 🚀 Features

* Refactor and improve middleware pipeline ([#114](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/114)) ([cc45f1c](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/cc45f1c2e6321ef740dda87d229aa51213a06808))

## [0.1.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.1.1...rust-mcp-extra-v0.1.2) (2025-10-20)


### 🚀 Features

* Add middleware support to mcp_http_handler ([#112](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/112)) ([18b1e6f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/18b1e6f3e9671bfffa4bd59f64dc12fc2e44d818))

## [0.1.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-extra-v0.1.0...rust-mcp-extra-v0.1.1) (2025-10-13)


### 🚀 Features

* Initial release v0.1.0 ([4c08beb](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4c08beb73b102c77e65b724b284008071b7f5ef4))
* Introduce `rust-mcp-extra` crate for extended id, session, and event store support ([#108](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/108)) ([5fddd3c](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/5fddd3cee12d622c19c23a67d4f381475d914031))
