#[cfg(any(feature = "auth", feature = "server-auth"))]
pub mod auth_routes;
pub mod fallback_routes;
pub mod health_check_route;
#[cfg(any(feature = "sse", feature = "server-sse"))]
pub mod messages_routes;
#[cfg(any(feature = "sse", feature = "server-sse"))]
pub mod sse_routes;
pub mod streamable_http_routes;

use axum::{extract::DefaultBodyLimit, Extension, Router};
use rust_mcp_sdk::mcp_http::McpAppState;
use rust_mcp_sdk::mcp_http::McpHttpHandler;
use rust_mcp_sdk::mcp_http::McpMountOptions;
use std::sync::Arc;

fn build_mcp_routes(
    state: Arc<McpAppState>,
    mount_options: &McpMountOptions,
    http_handler: McpHttpHandler,
    include_sse: bool,
    with_fallback: bool,
) -> Router {
    let http_handler = Arc::new(http_handler);
    let mut router = Router::new();

    #[cfg(any(feature = "auth", feature = "server-auth"))]
    {
        router = router.merge(auth_routes::routes(http_handler.clone()));
    }

    router = router.merge(streamable_http_routes::routes(
        &mount_options.streamable_http_endpoint,
    ));

    if let Some(health_check_endpoint) = mount_options.health_endpoint.as_ref() {
        router = router.merge(health_check_route::routes(health_check_endpoint));
    }

    #[cfg(any(feature = "sse", feature = "server-sse"))]
    if include_sse {
        router = router
            .merge(sse_routes::routes(
                &mount_options.sse_endpoint,
                &mount_options.sse_messages_endpoint,
            ))
            .merge(messages_routes::routes(
                &mount_options.sse_messages_endpoint,
            ));
    }
    #[cfg(not(any(feature = "sse", feature = "server-sse")))]
    let _ = include_sse;

    let router = router
        .with_state(state)
        .layer(Extension(http_handler))
        .layer(DefaultBodyLimit::max(mount_options.max_request_body_size));

    if with_fallback {
        router.fallback(fallback_routes::not_found)
    } else {
        router
    }
}

/// Returns the MCP routes without a global `.fallback(...)` handler.
///
/// Use this when merging into an existing router so the host keeps its 404
/// handler and avoids a conflicting fallback.
pub fn mcp_routes_without_fallback(
    state: Arc<McpAppState>,
    mount_options: &McpMountOptions,
    http_handler: McpHttpHandler,
) -> Router {
    build_mcp_routes(state, mount_options, http_handler, true, false)
}

pub(crate) fn mcp_routes_for_server(
    state: Arc<McpAppState>,
    mount_options: &McpMountOptions,
    http_handler: McpHttpHandler,
    sse_support: bool,
) -> Router {
    build_mcp_routes(state, mount_options, http_handler, sse_support, true)
}

/// Constructs the Axum router with all MCP application routes.
///
/// This is the **BYO-server** mount function — use it to mount MCP endpoints
/// on an existing Axum router:
///
/// ```ignore
/// let my_app = axum::Router::new()
///     .route("/api/custom", get(my_handler))
///     .merge(rust_mcp_axum::mcp_routes(state, &mount_opts, http_handler));
/// ```
///
/// Combines routes for Server-Sent Events, message handling, auth, health check,
/// and fallback routes, attaching the shared application state to the router.
///
/// If the host router defines its own fallback, use
/// [`mcp_routes_without_fallback`] instead.
pub fn mcp_routes(
    state: Arc<McpAppState>,
    mount_options: &McpMountOptions,
    http_handler: McpHttpHandler,
) -> Router {
    build_mcp_routes(state, mount_options, http_handler, true, true)
}
