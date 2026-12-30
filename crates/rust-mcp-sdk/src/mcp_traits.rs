mod details;
mod request_context;
pub use details::*;
pub use request_context::*;

/// Native runtime bound (`Send + Sync`); relaxed on `wasm32`, where bindings are `!Send`
/// and request-scoped handlers may borrow.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSendSync: Send + Sync {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + Sync + ?Sized> MaybeSendSync for T {}

/// Same as [`MaybeSendSync`], plus `'static` on native for `ServerHandler` bounds.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSendSyncStatic: Send + Sync + 'static {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + Sync + 'static + ?Sized> MaybeSendSyncStatic for T {}

/// Runtime bound without `Send + Sync` requirements on `wasm32`.
#[cfg(target_arch = "wasm32")]
pub trait MaybeSendSync {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSendSync for T {}

/// Handler bound without `Send + Sync + 'static` requirements on `wasm32`.
#[cfg(target_arch = "wasm32")]
pub trait MaybeSendSyncStatic {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSendSyncStatic for T {}

pub(super) mod id_generator;
#[cfg(feature = "client")]
mod mcp_client;
mod mcp_handler;
#[cfg(feature = "server")]
mod mcp_http_server;
#[cfg(any(feature = "server", feature = "server-stateless"))]
mod mcp_server;
mod request_id_gen;

mod mcp_observer;
pub use mcp_observer::*;

pub use id_generator::*;
#[cfg(feature = "client")]
pub use mcp_client::*;
pub use mcp_handler::*;
#[cfg(feature = "server")]
pub use mcp_http_server::*;
#[cfg(any(feature = "server", feature = "server-stateless"))]
pub(crate) use mcp_server::is_subscription_scoped;
#[cfg(any(feature = "server", feature = "server-stateless"))]
pub(crate) use mcp_server::notification_matches_filter;
#[cfg(any(feature = "server", feature = "server-stateless"))]
pub use mcp_server::*;
pub use request_id_gen::*;
