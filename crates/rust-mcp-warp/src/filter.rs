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
        .and(limited_body(max_body_size))
        .and_then(move |matched: Matched, payload: Result<Bytes, BodyError>| {
            let http_handler = handler_clone.clone();
            let state = state_clone.clone();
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
