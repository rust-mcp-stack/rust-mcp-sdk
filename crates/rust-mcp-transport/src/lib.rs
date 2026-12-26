// Copyright (c) 2025 mcp-rust-stack
// Licensed under the MIT License. See LICENSE file for details.
// Modifications to this file must be documented with a description of the changes made.

#[cfg(feature = "sse-client")]
mod client_sse;
#[cfg(feature = "streamable-http-client")]
mod client_streamable_http;
mod constants;
pub mod error;
pub mod http_client;
#[cfg(not(target_arch = "wasm32"))]
mod mcp_stream;
#[cfg(not(target_arch = "wasm32"))]
mod message_dispatcher;
#[cfg(feature = "__reqwest")]
mod reqwest_client;
mod schema;
#[cfg(feature = "sse-server")]
mod sse;
#[cfg(feature = "stdio")]
mod stdio;
#[cfg(not(target_arch = "wasm32"))]
mod transport;
mod utils;

#[cfg(feature = "sse-client")]
pub use client_sse::*;
#[cfg(feature = "streamable-http-client")]
pub use client_streamable_http::*;
pub use constants::*;
pub use http_client::*;
#[cfg(not(target_arch = "wasm32"))]
pub use message_dispatcher::*;
#[cfg(feature = "__reqwest")]
pub use reqwest_client::ReqwestHttpClient;
#[cfg(feature = "sse-server")]
pub use sse::*;
#[cfg(feature = "stdio")]
pub use stdio::*;
#[cfg(not(target_arch = "wasm32"))]
pub use transport::*;

#[cfg(any(
    feature = "sse-server",
    feature = "sse-client",
    feature = "streamable-http-client"
))]
pub use utils::SseEvent;

// Type alias for session identifier, represented as a String
pub type SessionId = String;
// Type alias for stream identifier (that will be used at the transport scope), represented as a String
pub type StreamId = String;

// Type alias for event (MCP message) identifier, represented as a String
pub type EventId = String;
