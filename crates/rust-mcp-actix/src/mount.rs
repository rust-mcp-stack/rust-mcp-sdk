use actix_web::web::PayloadConfig;
use actix_web::{web, Scope};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler, McpMountOptions};
use std::sync::Arc;

/// Registers MCP routes on an Actix [`web::ServiceConfig`] without a
/// catch-all scope or global 404 handler.
///
/// Use this for BYO apps so host routes, 404s, and body limits stay intact.
///
/// ```ignore
/// HttpServer::new(move || {
///     let state = state.clone();
///     let handler = handler.clone();
///     let opts = opts.clone();
///     App::new()
///         .configure(move |cfg| rust_mcp_actix::mcp_configure(cfg, state, handler, &opts))
///         .service(web::scope("/api").route("", web::get().to(my_handler)))
/// })
/// .bind("127.0.0.1:8080")?
/// .run()
/// .await?;
/// ```
pub fn mcp_configure(
    cfg: &mut web::ServiceConfig,
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    opts: &McpMountOptions,
) {
    mcp_configure_with_sse(cfg, state, http_handler, opts, true);
}

pub(crate) fn mcp_configure_with_sse(
    cfg: &mut web::ServiceConfig,
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    opts: &McpMountOptions,
    include_sse: bool,
) {
    let state_data = web::Data::new(state);
    let handler_data = web::Data::from(http_handler.clone());
    let payload_limit = opts.max_request_body_size;

    cfg.service(
        web::resource(&opts.streamable_http_endpoint)
            .app_data(state_data.clone())
            .app_data(handler_data.clone())
            .app_data(PayloadConfig::new(payload_limit))
            .route(web::get().to(crate::routes::streamable_http::handle_streamable_http_get))
            .route(web::post().to(crate::routes::streamable_http::handle_streamable_http_post))
            .route(web::delete().to(crate::routes::streamable_http::handle_streamable_http_delete)),
    );

    #[cfg(any(feature = "sse", feature = "server-sse"))]
    if include_sse {
        let sse_msg_data = web::Data::new(crate::routes::sse::SseMessageEndpoint(
            opts.sse_messages_endpoint.clone(),
        ));
        cfg.service(
            web::resource(&opts.sse_endpoint)
                .app_data(state_data.clone())
                .app_data(handler_data.clone())
                .app_data(sse_msg_data)
                .route(web::get().to(crate::routes::sse::handle_sse)),
        )
        .service(
            web::resource(&opts.sse_messages_endpoint)
                .app_data(state_data.clone())
                .app_data(handler_data.clone())
                .app_data(PayloadConfig::new(payload_limit))
                .route(web::post().to(crate::routes::messages::handle_messages)),
        );
    }

    #[cfg(not(any(feature = "sse", feature = "server-sse")))]
    let _ = include_sse;

    #[cfg(any(feature = "auth", feature = "server-auth"))]
    if let Some(auth_endpoints) = http_handler.oauth_endpoints() {
        for endpoint in auth_endpoints {
            let handler = http_handler.clone();
            cfg.service(
                web::resource(endpoint)
                    .app_data(state_data.clone())
                    .app_data(PayloadConfig::new(payload_limit))
                    .default_service(web::route().to(
                        move |req: actix_web::HttpRequest,
                              state: web::Data<Arc<McpAppState>>,
                              payload: String| {
                            let handler = handler.clone();
                            async move {
                                let request =
                                    crate::bridge::from_actix_request(&req, Some(&payload));
                                match handler
                                    .handle_auth_requests(request, state.get_ref().clone())
                                    .await
                                {
                                    Ok(res) => crate::bridge::to_actix_response(res).await,
                                    Err(err) => crate::bridge::to_actix_error(err),
                                }
                            }
                        },
                    )),
            );
        }
    }

    if let Some(ref endpoint) = opts.health_endpoint {
        cfg.service(
            web::resource(endpoint)
                .app_data(handler_data)
                .route(web::get().to(crate::routes::health::handle_health_check)),
        );
    }
}

/// Builds an Actix [`Scope`] with all MCP endpoint routes mounted.
///
/// Wraps routes in `web::scope("")` with a catch-all 404 handler.
/// Prefer [`mcp_configure`] when mounting alongside existing routes.
///
/// ```ignore
/// HttpServer::new(move || {
///     App::new()
///         .service(web::scope("/api").route("", web::get().to(my_handler)))
///         .service(rust_mcp_actix::mcp_scope(state.clone(), handler.clone(), &opts))
/// })
/// .bind("127.0.0.1:8080")?
/// .run()
/// .await?;
/// ```
pub fn mcp_scope(
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    opts: &McpMountOptions,
) -> Scope {
    mcp_scope_with_sse(state, http_handler, opts, true)
}

pub(crate) fn mcp_scope_with_sse(
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    opts: &McpMountOptions,
    include_sse: bool,
) -> Scope {
    #[allow(unused_mut)]
    let mut scope = web::scope("")
        .app_data(web::Data::new(state))
        .app_data(web::Data::from(http_handler.clone()))
        .app_data(PayloadConfig::new(opts.max_request_body_size))
        .service(
            web::resource(&opts.streamable_http_endpoint)
                .route(web::get().to(crate::routes::streamable_http::handle_streamable_http_get))
                .route(web::post().to(crate::routes::streamable_http::handle_streamable_http_post))
                .route(
                    web::delete().to(crate::routes::streamable_http::handle_streamable_http_delete),
                ),
        );

    #[cfg(any(feature = "sse", feature = "server-sse"))]
    if include_sse {
        scope = scope
            .app_data(web::Data::new(crate::routes::sse::SseMessageEndpoint(
                opts.sse_messages_endpoint.clone(),
            )))
            .service(
                web::resource(&opts.sse_endpoint)
                    .route(web::get().to(crate::routes::sse::handle_sse)),
            )
            .service(
                web::resource(&opts.sse_messages_endpoint)
                    .route(web::post().to(crate::routes::messages::handle_messages)),
            );
    }

    #[cfg(not(any(feature = "sse", feature = "server-sse")))]
    let _ = include_sse;

    // Mount auth routes
    #[cfg(any(feature = "auth", feature = "server-auth"))]
    let scope = if let Some(auth_scope) = crate::routes::auth::auth_routes(http_handler) {
        scope.service(auth_scope)
    } else {
        scope
    };

    // Mount health check if enabled
    let scope = if let Some(ref endpoint) = opts.health_endpoint {
        scope.service(
            web::resource(endpoint)
                .route(web::get().to(crate::routes::health::handle_health_check)),
        )
    } else {
        scope
    };

    // Fallback for unmatched routes
    scope.default_service(web::route().to(crate::routes::fallback::not_found))
}
