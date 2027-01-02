# Changelog

## [2.4.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v2.3.0...rust-mcp-axum-v2.4.0) (2027-01-02)


### 🚀 Features

* Bump rust-mcp-schema to 2.3.0 and adopt result builders ([#352](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/352)) ([888de94](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/888de94a57535167459addf2107bd0890c409462))


### 🐛 Bug Fixes

* **axum,actix:** Return error when ssl feature is disabled ([6e47256](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6e472568adfbec1e6b81cd6891b9f67cc37c7bdd))
* **runtime:** Improve error handling with graceful errors ([f03501f](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/f03501f521e743cc98c9986ef81189e05c8c107c))

## [2.3.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v2.2.0...rust-mcp-axum-v2.3.0) (2026-12-30)


### 🚀 Features

* **cloudflare:** Add runtime-free cloudflare workers support, starter, and JWT auth ([66a9067](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/66a9067480073cececf38d8c2ed3966bee7d68bf))
* **sdk:** Add runtime-free server-stateless feature for wasm ([7c8b8af](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/7c8b8af2d7aff02c015bdbd4ccd6423e646ae272))

## [2.2.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v2.1.0...rust-mcp-axum-v2.2.0) (2026-12-25)


### 🚀 Features

* **sdk:** Add injectable HTTP client abstraction ([#341](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/341)) ([0ba2b89](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0ba2b8904acb7996cd359aa1e5bfc9d62c71ed80))
* **sdk:** Split server-only features from reqwest client stack ([#340](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/340)) ([ce079a1](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ce079a1ca7141818741101e79bf3d70b6a91f1ea))


### 🚜 Code Refactoring

* **examples:** Update mcp server examples for Actix Web, Axum, Warp, Rocket, and Poem ([#339](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/339)) ([6bb2231](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6bb223176334880b1c6e7c6e194af4e71961f348))

## [2.1.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v2.0.4...rust-mcp-axum-v2.1.0) (2026-12-20)


### 🚀 Features

* **adapters:** Add BYO mount helpers and Actix task-board examples ([#330](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/330)) ([1a7fb02](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1a7fb02acca8d2c7074fde0839fa747b832f72c8))

## [2.0.4](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v2.0.3...rust-mcp-axum-v2.0.4) (2026-12-18)


### 🐛 Bug Fixes

* Harden URL origin and host parsing ([#326](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/326)) ([2a9b1df](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/2a9b1dfbec70494c77f5d280a755a910f20d38b2))


### 📚 Documentation

* **v2.x:** Documentation website for MCP 2026-07-28 ([#325](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/325)) ([26fcda0](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/26fcda0697487496646504e2a7fc85e320934e23))

## [2.0.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v2.0.2...rust-mcp-axum-v2.0.3) (2026-12-14)

## [2.0.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v2.0.1...rust-mcp-axum-v2.0.2) (2026-11-29)

## [2.0.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v2.0.0...rust-mcp-axum-v2.0.1) (2026-11-28)

## [2.0.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v1.0.2...rust-mcp-axum-v2.0.0) (2026-08-27)


### ⚠ BREAKING CHANGES

* migrate to MCP 2026-07-28 (stateless) ([#240](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/240))

### 🚀 Features

* Migrate to MCP 2026-07-28 (stateless) ([#240](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/240)) ([809faea](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/809faeae4ea4e636653026133f5836987377ab82))

## [1.0.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v1.0.1...rust-mcp-axum-v1.0.2) (2026-08-26)


### 📚 Documentation

* Add versioned Docusaurus site, GitHub Pages deploy & release automation ([#239](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/239)) ([006b7bf](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/006b7bfec21cd41e006ed734505768703343bbb1))

## [1.0.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v1.0.0...rust-mcp-axum-v1.0.1) (2026-07-26)

## [1.0.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v0.2.3...rust-mcp-axum-v1.0.0) (2026-07-25)


### 🚀 Features

* V1.0.0 release preparation and audit ([#219](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/219)) ([b609d94](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/b609d9491b8308ed106fb1cf8070b57b1edef9b6))

## [0.2.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v0.2.2...rust-mcp-axum-v0.2.3) (2026-06-24)


### 🐛 Bug Fixes

* Update crate metadata ([7619890](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/7619890583143b716100ac1cf4736549b5c0c96e))

## [0.2.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v0.2.1...rust-mcp-axum-v0.2.2) (2026-06-24)


### 🐛 Bug Fixes

* Initial publish ([0d815bd](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0d815bdf7cda2fd8dc6fe7626a317fe6d2a024bf))

## [0.2.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v0.2.0...rust-mcp-axum-v0.2.1) (2026-06-24)


### 🐛 Bug Fixes

* Missig version in mcp-actix and mc-axum ([c33d2e6](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/c33d2e6800ac79af60b0affaa5d5cbe192b76d74))

## [0.2.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-axum-v0.1.0...rust-mcp-axum-v0.2.0) (2026-06-24)


### ⚠ BREAKING CHANGES

* extract Axum to standalone rust-mcp-axum crate ([#146](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/146))
* extract Axum to standalone rust-mcp-axum crate

### 🚀 Features

* Enforce request body size limits with shared McpMountOptions ([#163](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/163)) ([8dd749a](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/8dd749aa9aa5cac9aef8d7a931bb16e947e01a42))
* Extract Axum to standalone rust-mcp-axum crate ([0bd6cf6](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0bd6cf6721b25c1066c702d2bdf752143ad2ecf3))
* Extract Axum to standalone rust-mcp-axum crate ([#146](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/146)) ([ddc5600](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ddc56001cd561aef0eccadd0c3bb788c176575ff))
* Initial release v0.1.0 ([4c08beb](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4c08beb73b102c77e65b724b284008071b7f5ef4))
* **session:** Make session store injectable with bounded default ([#167](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/167)) ([af601b5](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/af601b56e236fe0e10bb5659e7f6ed6b90917d51))


### 🐛 Bug Fixes

* **http:** Auto-derive DNS rebinding allowed_hosts from bind address ([#165](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/165)) ([55d8a03](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/55d8a03764921329e0e81f0d406452ca3313bffd))


### ⚡ Performance Improvements

* Extract POST body as Bytes ([#166](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/166)) ([352a5fd](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/352a5fd890378181dda1f893e91ef4a5e16d6b63))


### 📚 Documentation

* Documentation audit, examples upgrade, and test stabilization ([#174](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/174)) ([667e522](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/667e522f407291b34ec16b8fbd4068586207f2b6))
* Prepare v0.10.0 release ,upgrading.md, and migration guide ([#175](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/175)) ([4086a08](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4086a08742b1d46ff8abb17ce3796727de8e6ec3))
