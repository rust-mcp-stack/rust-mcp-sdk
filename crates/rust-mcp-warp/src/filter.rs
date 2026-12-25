use crate::reply::{error_reply, plain_reply, to_warp_reply};
use bytes::{Buf, Bytes, BytesMut};
use futures::{Stream, StreamExt};
use http::{Method, Uri};
use rust_mcp_sdk::mcp_http::{McpAppState, McpHttpHandler, McpMountOptions};
use std::sync::Arc;
use warp::{Filter, Rejection};

#[derive(Clone, Copy)]
enum Route {
    Mcp,
    Health,
    Auth,
    Sse,
    SseMessage,
}

#[derive(Clone)]
struct Matched {
    route: Route,
    method: Method,
    uri: Uri,
    headers: http::HeaderMap,
    too_large: bool,
}

enum BodyError {
    TooLarge,
    Read,
}

fn endpoint_path(raw: &str) -> &str {
    let path = raw.split(['?', '#']).next().unwrap_or(raw);
    if path.is_empty() {
        "/"
    } else {
        path
    }
}

async fn read_limited<S, B>(
    mut stream: S,
    limit: usize,
) -> Result<Result<Bytes, BodyError>, Rejection>
where
    S: Stream<Item = Result<B, warp::Error>> + Unpin,
    B: Buf,
{
    let mut body = BytesMut::new();
    while let Some(chunk) = stream.next().await {
        let mut chunk = match chunk {
            Ok(chunk) => chunk,
            Err(_) => return Ok(Err(BodyError::Read)),
        };
        while chunk.has_remaining() {
            let bytes = chunk.chunk();
            if body.len().saturating_add(bytes.len()) > limit {
                return Ok(Err(BodyError::TooLarge));
            }
            body.extend_from_slice(bytes);
            let len = bytes.len();
            chunk.advance(len);
        }
    }
    Ok(Ok(body.freeze()))
}

fn limited_body(
    limit: usize,
) -> impl Filter<Extract = (Result<Bytes, BodyError>,), Error = Rejection> + Clone {
    warp::body::stream().and_then(move |stream| read_limited(stream, limit))
}

fn request_uri(path: &str, query: &str) -> Uri {
    if query.is_empty() {
        path.parse::<Uri>()
            .unwrap_or_else(|_| Uri::from_static("/"))
    } else {
        format!("{path}?{query}")
            .parse::<Uri>()
            .unwrap_or_else(|_| Uri::from_static("/"))
    }
}

/// Creates a Warp filter that handles the MCP endpoint, optional health check,
/// configured auth endpoints, and legacy SSE endpoints when enabled.
///
/// Non-matching paths are rejected before the body is read, so the filter can be
/// composed before existing Warp routes.
pub fn mcp_filter(
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    mount_options: &McpMountOptions,
) -> impl Filter<Extract = (warp::reply::Response,), Error = Rejection> + Clone {
    build_mcp_filter(state, http_handler, mount_options, true)
}

/// Creates the MCP filter with runtime control over legacy SSE routes.
pub fn mcp_filter_with_sse(
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    mount_options: &McpMountOptions,
    enable_sse: bool,
) -> impl Filter<Extract = (warp::reply::Response,), Error = Rejection> + Clone {
    build_mcp_filter(state, http_handler, mount_options, enable_sse)
}

pub(crate) fn build_mcp_filter(
    state: Arc<McpAppState>,
    http_handler: Arc<McpHttpHandler>,
    mount_options: &McpMountOptions,
    include_sse: bool,
) -> impl Filter<Extract = (warp::reply::Response,), Error = Rejection> + Clone {
    let mcp_path = endpoint_path(&mount_options.streamable_http_endpoint).to_owned();
    let health_path = mount_options
        .health_endpoint
        .as_deref()
        .map(|path| endpoint_path(path).to_owned());
    let sse_path = endpoint_path(&mount_options.sse_endpoint).to_owned();
    let sse_message_path = endpoint_path(&mount_options.sse_messages_endpoint).to_owned();
    #[cfg(any(feature = "sse", feature = "server-sse"))]
    let sse_message_endpoint = mount_options.sse_messages_endpoint.clone();
    let max_body_size = mount_options.max_request_body_size;
    let auth_endpoints: Vec<String> = {
        #[cfg(any(feature = "auth", feature = "server-auth"))]
        {
            http_handler
                .oauth_endpoints()
                .unwrap_or_default()
                .into_iter()
                .map(|endpoint| endpoint_path(endpoint).to_owned())
                .collect()
        }
        #[cfg(not(any(feature = "auth", feature = "server-auth")))]
        {
            Vec::new()
        }
    };

    let matched = warp::path::full()
        .and(warp::method())
        .and(warp::header::headers_cloned())
        .and(warp::query::raw().or(warp::any().map(String::new)).unify())
        .and_then(
            move |full: warp::path::FullPath,
                  method: Method,
                  headers: http::HeaderMap,
                  query: String| {
                let mcp_path = mcp_path.clone();
                let health_path = health_path.clone();
                let sse_path = sse_path.clone();
                let sse_message_path = sse_message_path.clone();
                let auth_endpoints = auth_endpoints.clone();
                async move {
                    let path = full.as_str();
                    let is_auth = {
                        #[cfg(any(feature = "auth", feature = "server-auth"))]
                        {
                            auth_endpoints.iter().any(|endpoint| endpoint == path)
                        }
                        #[cfg(not(any(feature = "auth", feature = "server-auth")))]
                        {
                            let _ = &auth_endpoints;
                            false
                        }
                    };
                    let (is_sse, is_sse_message) = {
                        #[cfg(any(feature = "sse", feature = "server-sse"))]
                        {
                            (
                                include_sse && method == Method::GET && path == sse_path,
                                include_sse && method == Method::POST && path == sse_message_path,
                            )
                        }
                        #[cfg(not(any(feature = "sse", feature = "server-sse")))]
                        {
                            let _ = (&sse_path, &sse_message_path, include_sse);
                            (false, false)
                        }
                    };
                    let route = if path == mcp_path {
                        Some(Route::Mcp)
                    } else if is_auth {
                        Some(Route::Auth)
                    } else if method == Method::GET && health_path.as_deref() == Some(path) {
                        Some(Route::Health)
                    } else if is_sse {
                        Some(Route::Sse)
                    } else if is_sse_message {
                        Some(Route::SseMessage)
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
                    Ok(Matched {
                        route,
                        method,
                        uri: request_uri(path, &query),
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
        .and(limited_body(max_body_size))
        .and_then(move |matched: Matched, payload: Result<Bytes, BodyError>| {
            let http_handler = handler_clone.clone();
            let state = state_clone.clone();
            #[cfg(any(feature = "sse", feature = "server-sse"))]
            let sse_message_endpoint = sse_message_endpoint.clone();
            async move {
                let payload = match payload {
                    Ok(payload) => payload,
                    Err(BodyError::TooLarge) => {
                        return Ok::<_, Rejection>(plain_reply(
                            http::StatusCode::PAYLOAD_TOO_LARGE,
                            "Request body too large",
                        ));
                    }
                    Err(BodyError::Read) => {
                        return Ok::<_, Rejection>(plain_reply(
                            http::StatusCode::BAD_REQUEST,
                            "Failed to read request body",
                        ));
                    }
                };

                #[allow(unused_mut)]
                let mut requires_utf8 =
                    matches!(matched.route, Route::Mcp) && matched.method == Method::POST;
                #[cfg(any(feature = "auth", feature = "server-auth"))]
                {
                    requires_utf8 |= matches!(matched.route, Route::Auth);
                }
                #[cfg(any(feature = "sse", feature = "server-sse"))]
                {
                    requires_utf8 |= matches!(matched.route, Route::SseMessage);
                }
                let body = if requires_utf8 {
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
                    matched.method.clone(),
                    matched.uri,
                    matched.headers,
                    body,
                );

                let response = match matched.route {
                    Route::Health => http_handler.handle_health(request).await,
                    Route::Mcp => http_handler.handle_streamable_http(request, state).await,
                    Route::Auth => {
                        #[cfg(any(feature = "auth", feature = "server-auth"))]
                        {
                            http_handler.handle_auth_requests(request, state).await
                        }
                        #[cfg(not(any(feature = "auth", feature = "server-auth")))]
                        {
                            return Ok::<_, Rejection>(plain_reply(
                                http::StatusCode::NOT_FOUND,
                                "Not found",
                            ));
                        }
                    }
                    Route::Sse => {
                        #[cfg(any(feature = "sse", feature = "server-sse"))]
                        {
                            http_handler
                                .handle_sse_connection(request, state, Some(&sse_message_endpoint))
                                .await
                        }
                        #[cfg(not(any(feature = "sse", feature = "server-sse")))]
                        {
                            return Ok::<_, Rejection>(plain_reply(
                                http::StatusCode::NOT_FOUND,
                                "Not found",
                            ));
                        }
                    }
                    Route::SseMessage => {
                        #[cfg(any(feature = "sse", feature = "server-sse"))]
                        {
                            http_handler.handle_sse_message(request, state).await
                        }
                        #[cfg(not(any(feature = "sse", feature = "server-sse")))]
                        {
                            return Ok::<_, Rejection>(plain_reply(
                                http::StatusCode::NOT_FOUND,
                                "Not found",
                            ));
                        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn read_limited_stops_after_crossing_limit() {
        let polled = Arc::new(AtomicUsize::new(0));
        let counter = polled.clone();
        let chunks = vec![
            Ok::<Bytes, warp::Error>(Bytes::from(vec![b'a'; 20])),
            Ok(Bytes::from(vec![b'b'; 20])),
            Ok(Bytes::from(vec![b'c'; 20])),
        ];
        let stream = futures::stream::iter(chunks).inspect(move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        });

        let result = read_limited(stream, 32).await.unwrap();
        assert!(matches!(result, Err(BodyError::TooLarge)));
        assert_eq!(polled.load(Ordering::Relaxed), 2);
    }
}
