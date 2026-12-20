use crate::reply::{error_reply, plain_reply, to_warp_reply};
use bytes::Bytes;
use http::{Method, Uri};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler, McpMountOptions};
use std::sync::Arc;
use warp::{Filter, Rejection};

#[derive(Clone, Copy)]
enum Route {
    Mcp,
    Health,
}

#[derive(Clone)]
struct Matched {
    route: Route,
    method: Method,
    uri: Uri,
    headers: http::HeaderMap,
    too_large: bool,
}

fn endpoint_path(raw: &str) -> &str {
    let path = raw.split(['?', '#']).next().unwrap_or(raw);
    if path.is_empty() {
        "/"
    } else {
        path
    }
}

/// Creates a Warp filter that handles the MCP endpoint and optional health check.
///
/// Non-matching paths are rejected before the body is read, so the filter can be
/// composed before existing Warp routes.
pub fn mcp_filter(
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    mount_options: &McpMountOptions,
) -> impl Filter<Extract = (warp::reply::Response,), Error = Rejection> + Clone {
    let mcp_path = endpoint_path(&mount_options.streamable_http_endpoint).to_owned();
    let health_path = mount_options
        .health_endpoint
        .as_deref()
        .map(|path| endpoint_path(path).to_owned());
    let max_body_size = mount_options.max_request_body_size;

    let matched = warp::path::full()
        .and(warp::method())
        .and(warp::header::headers_cloned())
        .and_then(
            move |full: warp::path::FullPath, method: Method, headers: http::HeaderMap| {
                let mcp_path = mcp_path.clone();
                let health_path = health_path.clone();
                async move {
                    let path = full.as_str();
                    let route = if path == mcp_path {
                        Some(Route::Mcp)
                    } else if method == Method::GET && health_path.as_deref() == Some(path) {
                        Some(Route::Health)
                    } else {
                        None
                    };
                    let Some(route) = route else {
                        return Err(warp::reject::not_found());
                    };

                    let too_large = headers
                        .get(http::header::CONTENT_LENGTH)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.parse::<usize>().ok())
                        .is_some_and(|length| length > max_body_size);
                    let uri = path
                        .parse::<Uri>()
                        .unwrap_or_else(|_| Uri::from_static("/"));
                    Ok(Matched {
                        route,
                        method,
                        uri,
                        headers,
                        too_large,
                    })
                }
            },
        );

    let too_large = matched.clone().and_then(|matched: Matched| async move {
        if matched.too_large {
            Ok::<_, Rejection>(plain_reply(
                http::StatusCode::PAYLOAD_TOO_LARGE,
                "Request body too large",
            ))
        } else {
            Err(warp::reject::not_found())
        }
    });

    let handler_clone = http_handler.clone();
    let state_clone = state.clone();
    let normal = matched
        .and_then(|matched: Matched| async move {
            if matched.too_large {
                Err(warp::reject::not_found())
            } else {
                Ok::<_, Rejection>(matched)
            }
        })
        .and(warp::body::bytes())
        .and_then(move |matched: Matched, payload: Bytes| {
            let http_handler = handler_clone.clone();
            let state = state_clone.clone();
            async move {
                if payload.len() > max_body_size {
                    return Ok::<_, Rejection>(plain_reply(
                        http::StatusCode::PAYLOAD_TOO_LARGE,
                        "Request body too large",
                    ));
                }

                let response = match matched.route {
                    Route::Health => {
                        let request = McpHttpHandler::create_request(
                            Method::GET,
                            matched.uri,
                            matched.headers,
                            None,
                        );
                        http_handler.handle_health(request).await
                    }
                    Route::Mcp => {
                        let body = if matched.method == Method::POST {
                            match std::str::from_utf8(&payload) {
                                Ok(body) => Some(body),
                                Err(_) => {
                                    return Ok::<_, Rejection>(plain_reply(
                                        http::StatusCode::BAD_REQUEST,
                                        "Request body must be valid UTF-8",
                                    ));
                                }
                            }
                        } else {
                            None
                        };
                        let request = McpHttpHandler::create_request(
                            matched.method,
                            matched.uri,
                            matched.headers,
                            body,
                        );
                        http_handler.handle_streamable_http(request, state).await
                    }
                };

                Ok::<_, Rejection>(match response {
                    Ok(response) => to_warp_reply(response).await,
                    Err(error) => error_reply(error),
                })
            }
        });

    too_large.or(normal).unify()
}
