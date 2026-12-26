#[cfg(feature = "client")]
pub mod mcp_client_handler;
#[cfg(feature = "client")]
pub mod mcp_client_handler_core;
#[cfg(any(feature = "server", feature = "server-stateless"))]
pub mod mcp_server_handler;
#[cfg(any(feature = "server", feature = "server-stateless"))]
pub mod mcp_server_handler_core;
#[cfg(any(feature = "server", feature = "server-stateless"))]
pub mod request_state_codec;
