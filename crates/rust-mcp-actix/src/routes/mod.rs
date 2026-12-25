#[cfg(any(feature = "auth", feature = "server-auth"))]
pub mod auth;
pub mod fallback;
pub mod health;
#[cfg(any(feature = "sse", feature = "server-sse"))]
pub mod messages;
#[cfg(any(feature = "sse", feature = "server-sse"))]
pub mod sse;
pub mod streamable_http;
