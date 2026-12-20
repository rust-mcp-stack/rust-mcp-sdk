use bytes::Bytes;
use futures::StreamExt;
use http_body_util::{BodyExt, BodyStream};
use poem::http::StatusCode;
use poem::{Body, Response};
use rust_mcp_sdk::mcp_http::{GenericBody, McpHttpError};

pub(crate) fn response_from_parts(
    status: StatusCode,
    headers: &http::HeaderMap,
    body: Vec<u8>,
) -> Response {
    let mut response = Response::builder()
        .status(status)
        .body(Body::from_bytes(Bytes::from(body)));
    *response.headers_mut() = headers.clone();
    response
}

pub(crate) fn plain_reply(status: StatusCode, message: &'static str) -> Response {
    Response::builder()
        .status(status)
        .content_type("text/plain; charset=utf-8")
        .body(Body::from_bytes(Bytes::from_static(message.as_bytes())))
}

pub(crate) fn error_reply(error: McpHttpError) -> Response {
    let status = match &error {
        McpHttpError::StreamIoError(_) | McpHttpError::HttpError(_) => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
        McpHttpError::TransportError(_) => StatusCode::BAD_GATEWAY,
    };
    let body = serde_json::to_vec(&serde_json::json!({ "error": error.to_string() }))
        .unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(status)
        .content_type("application/json")
        .body(Body::from_bytes(Bytes::from(body)))
}

pub(crate) async fn to_poem_response(response: http::Response<GenericBody>) -> Response {
    let (parts, body) = response.into_parts();
    let is_sse = parts
        .headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"));

    if is_sse {
        let (reader, mut writer) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let mut stream = BodyStream::new(body);
            while let Some(frame) = stream.next().await {
                match frame {
                    Ok(frame) => {
                        if let Ok(data) = frame.into_data() {
                            if writer.write_all(&data).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = writer.shutdown().await;
        });
        let mut response = Response::builder()
            .status(parts.status)
            .body(Body::from_async_read(reader));
        *response.headers_mut() = parts.headers;
        return response;
    }

    match body.collect().await {
        Ok(collected) => {
            response_from_parts(parts.status, &parts.headers, collected.to_bytes().to_vec())
        }
        Err(error) => error_reply(McpHttpError::HttpError(error.to_string())),
    }
}
