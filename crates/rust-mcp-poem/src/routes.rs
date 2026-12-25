use crate::reply::{error_reply, plain_reply, to_poem_response};
use poem::http::StatusCode;
use poem::{Endpoint, Request, Response, Route};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler, McpMountOptions};
use std::sync::Arc;

#[allow(dead_code)]
#[derive(Clone, Copy)]
enum RouteKind {
    Mcp,
    Health,
    Auth,
    Sse,
    SseMessage,
}

#[derive(Clone)]
struct McpEndpoint {
    kind: RouteKind,
    state: Arc<McpAppState>,
    handler: Arc<McpHttpHandler>,
    max_body_size: usize,
    #[cfg_attr(not(any(feature = "sse", feature = "server-sse")), allow(dead_code))]
    sse_message_endpoint: Option<String>,
}

impl Endpoint for McpEndpoint {
    type Output = Response;

    async fn call(&self, req: Request) -> poem::Result<Self::Output> {
        let method =
            http::Method::from_bytes(req.method().as_str().as_bytes()).unwrap_or(http::Method::GET);
        if matches!(self.kind, RouteKind::Health) && method != http::Method::GET {
            return Ok(plain_reply(StatusCode::NOT_FOUND, "Not found"));
        }

        let content_length = req
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<usize>().ok());
        if content_length.is_some_and(|length| length > self.max_body_size) {
            return Ok(plain_reply(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Request body too large",
            ));
        }

        let uri = req.uri().clone();
        let headers = req.headers().clone();
        let body = match req.into_body().into_bytes_limit(self.max_body_size).await {
            Ok(body) => body,
            Err(poem::error::ReadBodyError::PayloadTooLarge) => {
                return Ok(plain_reply(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "Request body too large",
                ));
            }
            Err(_) => {
                return Ok(plain_reply(
                    StatusCode::BAD_REQUEST,
                    "Failed to read request body",
                ));
            }
        };

        let requires_utf8 = matches!(self.kind, RouteKind::Mcp) && method == http::Method::POST
            || matches!(self.kind, RouteKind::SseMessage)
            || matches!(self.kind, RouteKind::Auth);
        let body = if requires_utf8 {
            match std::str::from_utf8(&body) {
                Ok(body) => Some(body),
                Err(_) => {
                    return Ok(plain_reply(
                        StatusCode::BAD_REQUEST,
                        "Request body must be valid UTF-8",
                    ));
                }
            }
        } else {
            None
        };

        let request = McpHttpHandler::create_request(method, uri, headers, body);
        let response = match self.kind {
            RouteKind::Mcp => {
                self.handler
                    .handle_streamable_http(request, Arc::clone(&self.state))
                    .await
            }
            RouteKind::Health => self.handler.handle_health(request).await,
            RouteKind::Auth => {
                #[cfg(any(feature = "auth", feature = "server-auth"))]
                {
                    self.handler
                        .handle_auth_requests(request, Arc::clone(&self.state))
                        .await
                }
                #[cfg(not(any(feature = "auth", feature = "server-auth")))]
                {
                    return Ok(plain_reply(StatusCode::NOT_FOUND, "Not found"));
                }
            }
            RouteKind::Sse => {
                #[cfg(any(feature = "sse", feature = "server-sse"))]
                {
                    self.handler
                        .handle_sse_connection(
                            request,
                            Arc::clone(&self.state),
                            self.sse_message_endpoint.as_deref(),
                        )
                        .await
                }
                #[cfg(not(any(feature = "sse", feature = "server-sse")))]
                {
                    return Ok(plain_reply(StatusCode::NOT_FOUND, "Not found"));
                }
            }
            RouteKind::SseMessage => {
                #[cfg(any(feature = "sse", feature = "server-sse"))]
                {
                    self.handler
                        .handle_sse_message(request, Arc::clone(&self.state))
                        .await
                }
                #[cfg(not(any(feature = "sse", feature = "server-sse")))]
                {
                    return Ok(plain_reply(StatusCode::NOT_FOUND, "Not found"));
                }
            }
        };

        Ok(match response {
            Ok(response) => to_poem_response(response).await,
            Err(error) => error_reply(error),
        })
    }
}

fn endpoint(
    kind: RouteKind,
    state: &Arc<McpAppState>,
    handler: &Arc<McpHttpHandler>,
    mount: &McpMountOptions,
) -> McpEndpoint {
    McpEndpoint {
        kind,
        state: Arc::clone(state),
        handler: Arc::clone(handler),
        max_body_size: mount.max_request_body_size,
        sse_message_endpoint: Some(mount.sse_messages_endpoint.clone()),
    }
}

/// Builds a Poem route containing MCP and optional health/auth/SSE endpoints.
pub fn mcp_route(
    state: Arc<McpAppState>,
    handler: Arc<McpHttpHandler>,
    mount: &McpMountOptions,
) -> Route {
    mcp_route_with_sse(state, handler, mount, true)
}

/// Builds a Poem route with runtime control over legacy SSE routes.
pub fn mcp_route_with_sse(
    state: Arc<McpAppState>,
    handler: Arc<McpHttpHandler>,
    mount: &McpMountOptions,
    include_sse: bool,
) -> Route {
    let mut route = Route::new().at(
        &mount.streamable_http_endpoint,
        endpoint(RouteKind::Mcp, &state, &handler, mount),
    );

    if let Some(health) = mount.health_endpoint.as_deref() {
        route = route.at(health, endpoint(RouteKind::Health, &state, &handler, mount));
    }

    #[cfg(any(feature = "auth", feature = "server-auth"))]
    if let Some(endpoints) = handler.oauth_endpoints() {
        for path in endpoints {
            route = route.at(path, endpoint(RouteKind::Auth, &state, &handler, mount));
        }
    }

    #[cfg(any(feature = "sse", feature = "server-sse"))]
    if include_sse {
        route = route
            .at(
                &mount.sse_endpoint,
                endpoint(RouteKind::Sse, &state, &handler, mount),
            )
            .at(
                &mount.sse_messages_endpoint,
                endpoint(RouteKind::SseMessage, &state, &handler, mount),
            );
    }

    #[cfg(not(any(feature = "sse", feature = "server-sse")))]
    let _ = include_sse;
    route
}
