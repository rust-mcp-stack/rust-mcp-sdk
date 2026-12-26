//! Shared MCP 2026-07-28 conformance fixtures and server details.

#![allow(clippy::enum_variant_names)]

pub mod handler;
pub mod mrtr_tools;
pub mod prompts;
pub mod resources;
pub mod tools;

pub use handler::ConformanceHandler;
use rust_mcp_sdk::schema::{
    Implementation, ServerCapabilities, ServerCapabilitiesPrompts, ServerCapabilitiesResources,
    ServerCapabilitiesTools,
};
use rust_mcp_sdk::ServerDetails;

/// Server identity and capabilities required by the conformance scenarios.
pub fn server_details() -> ServerDetails {
    ServerDetails {
        server_info: Implementation {
            name: "conformance-server".into(),
            version: "0.1.0".into(),
            title: Some("MCP Conformance Test Server".into()),
            description: Some(
                "Implements all MCP conformance test scenarios for the 2026-07-28 spec.".into(),
            ),
            icons: vec![],
            website_url: None,
        },
        capabilities: ServerCapabilities {
            tools: Some(ServerCapabilitiesTools {
                list_changed: Some(true),
            }),
            resources: Some(ServerCapabilitiesResources {
                list_changed: Some(true),
                subscribe: Some(true),
            }),
            prompts: Some(ServerCapabilitiesPrompts {
                list_changed: Some(true),
            }),
            ..ServerCapabilities::default()
        },
        meta: None,
        instructions: None,
    }
}
