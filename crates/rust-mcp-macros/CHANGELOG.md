# Changelog

## [2.1.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v2.0.2...rust-mcp-macros-v2.1.0) (2027-01-02)


### 🚀 Features

* Bump rust-mcp-schema to 2.3.0 and adopt result builders ([#352](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/352)) ([888de94](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/888de94a57535167459addf2107bd0890c409462))

## [2.0.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v2.0.1...rust-mcp-macros-v2.0.2) (2026-12-25)


### 🐛 Bug Fixes

* Macros option schema anyof ([#336](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/336)) ([14fc030](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/14fc0309c05e7652654f1e0c464679fe62d1e219))


### 🚜 Code Refactoring

* **macros:** Use schema crate nullable schema conversion ([#338](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/338)) ([4118029](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/41180295ce0c2f76e283f697e9d03c578a57923b))

## [2.0.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v2.0.0...rust-mcp-macros-v2.0.1) (2026-12-18)


### 📚 Documentation

* **v2.x:** Documentation website for MCP 2026-07-28 ([#325](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/325)) ([26fcda0](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/26fcda0697487496646504e2a7fc85e320934e23))

## [2.0.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v1.1.0...rust-mcp-macros-v2.0.0) (2026-08-27)


### ⚠ BREAKING CHANGES

* migrate to MCP 2026-07-28 (stateless) ([#240](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/240))

### 🚀 Features

* Migrate to MCP 2026-07-28 (stateless) ([#240](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/240)) ([809faea](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/809faeae4ea4e636653026133f5836987377ab82))

## [1.1.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v1.0.0...rust-mcp-macros-v1.1.0) (2026-08-26)


### 🚀 Features

* Add mcp_prompt macro and improve mcp_resource macro ([#232](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/232)) ([10fcf33](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/10fcf334512b3e282955131ac8c3077a929df84f))
* Rework mcp_prompt macro with typed from_arguments/render API ([#233](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/233)) ([1ec6838](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1ec68383396c992cef3383eb5c0223795383c8f0))


### 📚 Documentation

* Add versioned Docusaurus site, GitHub Pages deploy & release automation ([#239](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/239)) ([006b7bf](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/006b7bfec21cd41e006ed734505768703343bbb1))

## [1.0.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.9.1...rust-mcp-macros-v1.0.0) (2026-07-25)


### 🐛 Bug Fixes

* **macros:** Emit Option&lt;T&gt; as a JSON Schema type union instead of the OpenAPI nullable keyword ([#200](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/200)) ([4444c6c](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4444c6cd381822b83b7fa0d7f21d77e1d6fdc9a4))
* **macros:** Emit valid schemas for unrestricted JSON values ([#218](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/218)) ([e4f0af8](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e4f0af8f8d1eff458386fc9b63e8fcae5370043a))

## [0.9.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.9.0...rust-mcp-macros-v0.9.1) (2026-06-24)


### 📚 Documentation

* Documentation audit, examples upgrade, and test stabilization ([#174](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/174)) ([667e522](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/667e522f407291b34ec16b8fbd4068586207f2b6))
* Prepare v0.10.0 release ,upgrading.md, and migration guide ([#175](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/175)) ([4086a08](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4086a08742b1d46ff8abb17ce3796727de8e6ec3))

## [0.9.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.8.1...rust-mcp-macros-v0.9.0) (2026-03-13)


### ⚠ BREAKING CHANGES

* update to rust-mcp-schema 0.10 with BTreeMap for deterministic serialization ([#137](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/137))

### 🚀 Features

* Update to rust-mcp-schema 0.10 with BTreeMap for deterministic serialization ([#137](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/137)) ([2e6df18](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/2e6df18de13d590a5dae527e90e115c81c658900))


### 🐛 Bug Fixes

* Upgrade dependencies to fix security vulnerabilities ([19473ee](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/19473ee0e9e51a18a4ee80ce23881f61346d7d17))

## [0.8.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.8.0...rust-mcp-macros-v0.8.1) (2026-02-01)


### 🚀 Features

* Add support for imported serde_json::Number in JsonSchema derive ([#130](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/130)) ([9b2b29e](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/9b2b29ed087d4e6c8a70eab0aeaab202e12b4661))
* Add support for type aliases in the mcp_tool macro ([#129](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/129)) ([6eab1ac](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6eab1ac9e1d85adf68a0d92674fa598f46e27f73))

## [0.8.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.5.3...rust-mcp-macros-v0.8.0) (2026-01-01)


### ⚠ BREAKING CHANGES

* update to MCP Protocol 2025-11-25, new mcp_icon macro and various improvements ([#120](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/120))

### 🚀 Features

* Introduce mcp_resource and mcp_resource_template macros with documentation and examples (issue [#79](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/79)) ([#123](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/123)) ([6dc3500](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6dc35003692954ae5b627c44598655b02670f05d))
* Update to MCP Protocol 2025-11-25, new mcp_icon macro and various improvements ([#120](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/120)) ([e70f8b7](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/e70f8b7e9d4ef028e66d4cd1bf5cd4c96d81adf9))

## [0.5.3](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.5.2...rust-mcp-macros-v0.5.3) (2025-11-23)


### 🚀 Features

* Add authentication flow support to MCP servers ([#119](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/119)) ([fe467d3](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/fe467d3661a60b6bb1f9d5b53697c1a94dc77c12))

## [0.5.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.5.1...rust-mcp-macros-v0.5.2) (2025-09-19)


### 🚀 Features

* Add elicitation macros and add elicit_input() method ([#99](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/99)) ([3ab5fe7](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/3ab5fe73aaa10de2b5b23caee357ac15b37c845f))

## [0.5.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.5.0...rust-mcp-macros-v0.5.1) (2025-08-12)


### 🚀 Features

* Add Streamable HTTP Support to MCP Server ([#76](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/76)) ([1864ce8](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/1864ce85775912ef6062d70cf9a3dcaf18cf7308))

## [0.5.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.4.2...rust-mcp-macros-v0.5.0) (2025-07-03)


### ⚠ BREAKING CHANGES

* implement support for the MCP protocol version 2025-06-18 ([#73](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/73))

### 🚀 Features

* Implement support for the MCP protocol version 2025-06-18 ([#73](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/73)) ([6a24f78](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6a24f782a7314c3adf302e0c24b42d3fcaae8753))


### 🐛 Bug Fixes

* Exclude assets from published packages ([#70](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/70)) ([0b73873](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/0b738738939708449d9037abbc563d9470f55f8a))

## [0.4.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.4.1...rust-mcp-macros-v0.4.2) (2025-06-17)


### 🚀 Features

* Improve schema version configuration using Cargo features ([#51](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/51)) ([836e765](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/836e765613bcaf61b71bb8e0ffe7c9e2877feb22))

## [0.4.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.4.0...rust-mcp-macros-v0.4.1) (2025-05-30)


### 🚀 Features

* Multi protocol version - phase 1 ([#49](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/49)) ([4c4daf0](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4c4daf0b1dce2554ecb7ed4fb723a1c3dd07e541))

## [0.4.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.3.0...rust-mcp-macros-v0.4.0) (2025-05-28)


### ⚠ BREAKING CHANGES

* make rust-mcp-sdk the sole dependency ([#43](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/43))

### 🚀 Features

* Make rust-mcp-sdk the sole dependency ([#43](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/43)) ([d1973ca](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/d1973ca037c1c6367261bb48a9a4ec89c3a448ac))

## [0.3.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.2.1...rust-mcp-macros-v0.3.0) (2025-05-23)


### ⚠ BREAKING CHANGES

* update crates to default to the latest MCP schema version. ([#35](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/35))

### 🚀 Features

* Update crates to default to the latest MCP schema version. ([#35](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/35)) ([6cbc3da](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/6cbc3da9d99d62723643000de74c4bd9e48fa4b4))

## [0.2.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.2.0...rust-mcp-macros-v0.2.1) (2025-05-01)


### 🚀 Features

* Concat support for mcp_tool macro ([#23](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/23)) ([f8bb8f2](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/f8bb8f2563cb0f1c8c693aa7ff400bf137da09d8))

## [0.2.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.1.2...rust-mcp-macros-v0.2.0) (2025-04-16)


### ⚠ BREAKING CHANGES

* naming & less constrained dependencies ([#8](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/8))

### 🚜 Code Refactoring

* Naming & less constrained dependencies ([#8](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/8)) ([2aa469b](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/2aa469b1f7f53f6cda23141c961467ece738047e))

## [0.1.2](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.1.1...rust-mcp-macros-v0.1.2) (2025-03-30)


### 🚀 Features

* Re-export transport and macros for seamless user experience ([#4](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/4)) ([ff9e3af](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/ff9e3af0e43a6e915f968445b1fbdb54a5069a8b))

## [0.1.1](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.1.0...rust-mcp-macros-v0.1.1) (2025-03-29)


### Bug Fixes

* Update crate readme links and docs ([#2](https://github.com/rust-mcp-stack/rust-mcp-sdk/issues/2)) ([4f8a5b7](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4f8a5b74559b97bf9e7229c120c383caf7f53a36))

## [0.1.0](https://github.com/rust-mcp-stack/rust-mcp-sdk/compare/rust-mcp-macros-v0.1.0...rust-mcp-macros-v0.1.0) (2025-03-29)


### Features

* Initial release v0.1.0 ([4c08beb](https://github.com/rust-mcp-stack/rust-mcp-sdk/commit/4c08beb73b102c77e65b724b284008071b7f5ef4))

## [0.1.7](https://github.com/hashemix/rust-mcp-sdk/compare/rust-mcp-macros-v0.1.6...rust-mcp-macros-v0.1.7) (2025-03-24)


### Bug Fixes

* Them all ([2f4990f](https://github.com/hashemix/rust-mcp-sdk/commit/2f4990fbeb9ef5e5b40a7ccb31e9583e318a36ad))

## [0.1.6](https://github.com/hashemix/rust-mcp-sdk/compare/rust-mcp-macros-v0.1.5...rust-mcp-macros-v0.1.6) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))


### Bug Fixes

* M ([0c3c76c](https://github.com/hashemix/rust-mcp-sdk/commit/0c3c76c25ce7cb2aa16eae7bcd3c85184f2d1d27))
* Macro ([0b3e1f1](https://github.com/hashemix/rust-mcp-sdk/commit/0b3e1f1f80c1d04b2ca6598ebf17d0b98ae07055))
* Macro change ([fd0be0d](https://github.com/hashemix/rust-mcp-sdk/commit/fd0be0d9e798603ab5f7a59e64f5cf04eaddc4bc))
* Macro only ([ee2933c](https://github.com/hashemix/rust-mcp-sdk/commit/ee2933cd16e7111474326c25607e9d1a58c25043))

## [0.1.5](https://github.com/hashemix/rust-mcp-sdk/compare/rust-mcp-macros-v0.1.4...rust-mcp-macros-v0.1.5) (2025-03-24)


### Bug Fixes

* Macro change ([fd0be0d](https://github.com/hashemix/rust-mcp-sdk/commit/fd0be0d9e798603ab5f7a59e64f5cf04eaddc4bc))
* Macro only ([ee2933c](https://github.com/hashemix/rust-mcp-sdk/commit/ee2933cd16e7111474326c25607e9d1a58c25043))

## [0.1.4](https://github.com/hashemix/rust-mcp-sdk/compare/rust-mcp-macros-v0.1.3...rust-mcp-macros-v0.1.4) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))


### Bug Fixes

* M ([0c3c76c](https://github.com/hashemix/rust-mcp-sdk/commit/0c3c76c25ce7cb2aa16eae7bcd3c85184f2d1d27))

## [0.1.3](https://github.com/hashemix/rust-mcp-sdk/compare/v0.1.2...v0.1.3) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))

## [0.1.2](https://github.com/hashemix/rust-mcp-sdk/compare/v0.1.1...v0.1.2) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))

## [0.1.1](https://github.com/hashemix/rust-mcp-sdk/compare/macros-v0.1.0...macros-v0.1.1) (2025-03-24)


### Features

* Initial release ([6f6c8ce](https://github.com/hashemix/rust-mcp-sdk/commit/6f6c8cec8fe1277fc39f4ddce6f17b36129bedee))
