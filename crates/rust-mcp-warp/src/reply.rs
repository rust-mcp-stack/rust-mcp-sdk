use bytes::Bytes;
use futures::StreamExt;
use http_body_util::{BodyExt, BodyStream};
use rust_mcp_sdk::mcp_http::{GenericBody, McpHttpError};
use warp::Reply;

pub(crate) fn plain_reply(
    status: http::StatusCode,
    message: &'static str,
) -> warp::reply::Response {
    http::Response::builder()
        .status(status)
        .header(http::header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Bytes::from_static(message.as_bytes()))
        .expect("static response is valid")
        .into_response()
}

pub(crate) fn error_reply(error: McpHttpError) -> warp::reply::Response {
    let status = match &error {
        McpHttpError::StreamIoError(_) | McpHttpError::HttpError(_) => {
            http::StatusCode::INTERNAL_SERVER_ERROR
        }
        McpHttpError::TransportError(_) => http::StatusCode::BAD_GATEWAY,
    };
    let body = serde_json::to_vec(&serde_json::json!({ "error": error.to_string() }))
        .unwrap_or_else(|_| b"{}".to_vec());

    http::Response::builder()
        .status(status)
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(body))
        .expect("error response is valid")
        .into_response()
}

pub(crate) async fn to_warp_reply(response: http::Response<GenericBody>) -> warp::reply::Response {
    let (parts, body) = response.into_parts();
    let is_sse = parts
        .headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"));

    if is_sse {
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(16);
        tokio::spawn(async move {
            let mut stream = BodyStream::new(body);
            while let Some(frame) = stream.next().await {
                match frame {
                    Ok(frame) => {
                        if let Ok(data) = frame.into_data() {
                            if tx.send(Ok(data)).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(error) => {
                        let _ = tx.send(Err(std::io::Error::other(error.to_string()))).await;
                        break;
                    }
                }
            }
        });

        let stream = tokio_stream::wrappers::ReceiverStream::new(rx);
        let mut reply = warp::reply::stream(stream).into_response();
        *reply.status_mut() = parts.status;
        *reply.headers_mut() = parts.headers;
        return reply;
    }

    let bytes = match body.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(error) => return error_reply(McpHttpError::HttpError(error.to_string())),
    };
    http::Response::from_parts(parts, bytes).into_response()
}
