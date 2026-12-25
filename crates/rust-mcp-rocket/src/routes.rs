use crate::reply::{error_reply, plain_reply, to_rocket_response};
use rocket::data::{Data, ToByteUnit};
use rocket::http::Method as RocketMethod;
use rocket::request::Request;
use rocket::route::Outcome;
use rocket::route::{Handler, Route};
use rocket::tokio::io::AsyncReadExt;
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
struct McpRoute {
    kind: RouteKind,
    state: Arc<McpAppState>,
    handler: Arc<McpHttpHandler>,
    max_body_size: usize,
    #[cfg_attr(not(any(feature = "sse", feature = "server-sse")), allow(dead_code))]
    sse_message_endpoint: Option<String>,
}

#[rocket::async_trait]
impl Handler for McpRoute {
    async fn handle<'r>(&self, request: &'r Request<'_>, data: Data<'r>) -> Outcome<'r> {
        let limit = self.max_body_size;
        let content_length = request
            .headers()
            .get_one("content-length")
            .and_then(|value| value.parse::<usize>().ok());
        if content_length.is_some_and(|length| length > limit) {
            return Outcome::Success(plain_reply(
                http::StatusCode::PAYLOAD_TOO_LARGE,
                "Request body too large",
            ));
        }

        let mut stream = data.open((limit as u64).saturating_add(1).bytes());
        let mut payload = Vec::new();
        if stream.read_to_end(&mut payload).await.is_err() {
            return Outcome::Success(plain_reply(
                http::StatusCode::BAD_REQUEST,
                "Failed to read request body",
            ));
        }
        if payload.len() > limit {
            return Outcome::Success(plain_reply(
                http::StatusCode::PAYLOAD_TOO_LARGE,
                "Request body too large",
            ));
        }

        let method = http::Method::from_bytes(request.method().as_str().as_bytes())
            .unwrap_or(http::Method::GET);
        let uri_str = match request.uri().query() {
            Some(query) => format!("{}?{}", request.uri().path(), query),
            None => request.uri().path().to_string(),
        };
        let uri = uri_str
            .parse::<http::Uri>()
            .unwrap_or_else(|_| http::Uri::from_static("/"));

        let mut headers = http::HeaderMap::new();
        for header in request.headers().iter() {
            if let (Ok(name), Ok(value)) = (
                http::HeaderName::from_bytes(header.name().as_str().as_bytes()),
                http::HeaderValue::from_str(header.value()),
            ) {
                headers.insert(name, value);
            }
        }

        let requires_utf8 = matches!(self.kind, RouteKind::Mcp) && method == http::Method::POST
            || matches!(self.kind, RouteKind::SseMessage)
            || matches!(self.kind, RouteKind::Auth);
        let body = if requires_utf8 {
            match std::str::from_utf8(&payload) {
                Ok(body) => Some(body),
                Err(_) => {
                    return Outcome::Success(plain_reply(
                        http::StatusCode::BAD_REQUEST,
                        "Request body must be valid UTF-8",
                    ));
                }
            }
        } else {
            None
        };

        let sdk_request = McpHttpHandler::create_request(method, uri, headers, body);
        let response = match self.kind {
            RouteKind::Mcp => {
                self.handler
                    .handle_streamable_http(sdk_request, Arc::clone(&self.state))
                    .await
            }
            RouteKind::Health => self.handler.handle_health(sdk_request).await,
            RouteKind::Auth => {
                #[cfg(any(feature = "auth", feature = "server-auth"))]
                {
                    self.handler
                        .handle_auth_requests(sdk_request, Arc::clone(&self.state))
                        .await
                }
                #[cfg(not(any(feature = "auth", feature = "server-auth")))]
                {
                    return Outcome::Success(plain_reply(http::StatusCode::NOT_FOUND, "Not found"));
                }
            }
            RouteKind::Sse => {
                #[cfg(any(feature = "sse", feature = "server-sse"))]
                {
                    self.handler
                        .handle_sse_connection(
                            sdk_request,
                            Arc::clone(&self.state),
                            self.sse_message_endpoint.as_deref(),
                        )
                        .await
                }
                #[cfg(not(any(feature = "sse", feature = "server-sse")))]
                {
                    return Outcome::Success(plain_reply(http::StatusCode::NOT_FOUND, "Not found"));
                }
            }
            RouteKind::SseMessage => {
                #[cfg(any(feature = "sse", feature = "server-sse"))]
                {
                    self.handler
                        .handle_sse_message(sdk_request, Arc::clone(&self.state))
                        .await
                }
                #[cfg(not(any(feature = "sse", feature = "server-sse")))]
                {
                    return Outcome::Success(plain_reply(http::StatusCode::NOT_FOUND, "Not found"));
                }
            }
        };

        let response = match response {
            Ok(response) => to_rocket_response(response).await,
            Err(error) => error_reply::<'r>(error),
        };
        Outcome::Success(response)
    }
}

const ALL_METHODS: [RocketMethod; 9] = [
    RocketMethod::Get,
    RocketMethod::Put,
    RocketMethod::Post,
    RocketMethod::Delete,
    RocketMethod::Options,
    RocketMethod::Head,
    RocketMethod::Trace,
    RocketMethod::Connect,
    RocketMethod::Patch,
];

fn route(
    method: RocketMethod,
    path: &str,
    kind: RouteKind,
    state: &Arc<McpAppState>,
    handler: &Arc<McpHttpHandler>,
    mount: &McpMountOptions,
) -> Route {
    Route::new(
        method,
        path,
        McpRoute {
            kind,
            state: Arc::clone(state),
            handler: Arc::clone(handler),
            max_body_size: mount.max_request_body_size,
            sse_message_endpoint: Some(mount.sse_messages_endpoint.clone()),
        },
    )
}

/// Builds Rocket routes for MCP, optional health, auth, and SSE endpoints.
pub fn mcp_routes(
    state: Arc<McpAppState>,
    handler: Arc<McpHttpHandler>,
    mount: &McpMountOptions,
) -> Vec<Route> {
    mcp_routes_with_sse(state, handler, mount, true)
}

/// Builds Rocket routes with runtime control over legacy SSE routes.
pub fn mcp_routes_with_sse(
    state: Arc<McpAppState>,
    handler: Arc<McpHttpHandler>,
    mount: &McpMountOptions,
    include_sse: bool,
) -> Vec<Route> {
    let mut routes = Vec::new();
    for method in ALL_METHODS {
        routes.push(route(
            method,
            &mount.streamable_http_endpoint,
            RouteKind::Mcp,
            &state,
            &handler,
            mount,
        ));
    }
    if let Some(health) = mount.health_endpoint.as_deref() {
        routes.push(route(
            RocketMethod::Get,
            health,
            RouteKind::Health,
            &state,
            &handler,
            mount,
        ));
    }

    #[cfg(any(feature = "auth", feature = "server-auth"))]
    if let Some(endpoints) = handler.oauth_endpoints() {
        for endpoint in endpoints {
            for method in ALL_METHODS {
                routes.push(route(
                    method,
                    endpoint,
                    RouteKind::Auth,
                    &state,
                    &handler,
                    mount,
                ));
            }
        }
    }

    #[cfg(any(feature = "sse", feature = "server-sse"))]
    if include_sse {
        routes.push(route(
            RocketMethod::Get,
            &mount.sse_endpoint,
            RouteKind::Sse,
            &state,
            &handler,
            mount,
        ));
        routes.push(route(
            RocketMethod::Post,
            &mount.sse_messages_endpoint,
            RouteKind::SseMessage,
            &state,
            &handler,
            mount,
        ));
    }
    #[cfg(not(any(feature = "sse", feature = "server-sse")))]
    let _ = include_sse;

    routes
}
