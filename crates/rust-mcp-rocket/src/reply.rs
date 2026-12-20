use futures::StreamExt;
use http_body_util::{BodyExt, BodyStream};
use rocket::http::Status;
use rocket::response::Response;
use rust_mcp_sdk::mcp_http::{GenericBody, McpHttpError};
use std::io::Cursor;

pub(crate) fn status_from_http(status: http::StatusCode) -> Status {
    Status::from_code(status.as_u16()).unwrap_or(Status::InternalServerError)
}

pub(crate) fn response_from_parts<'r>(
    status: http::StatusCode,
    headers: &http::HeaderMap,
    body: Vec<u8>,
) -> Response<'r> {
    let mut builder = Response::build();
    builder.status(status_from_http(status));
    for (name, value) in headers {
        if let Ok(value) = value.to_str() {
            builder.raw_header_adjoin(name.as_str().to_owned(), value.to_owned());
        }
    }
    builder.sized_body(body.len(), Cursor::new(body));
    builder.finalize()
}

pub(crate) fn plain_reply<'r>(status: http::StatusCode, message: &'static str) -> Response<'r> {
    response_from_parts(
        status,
        &http::HeaderMap::from_iter([(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("text/plain; charset=utf-8"),
        )]),
        message.as_bytes().to_vec(),
    )
}

pub(crate) fn error_reply<'r>(error: McpHttpError) -> Response<'r> {
    let status = match &error {
        McpHttpError::StreamIoError(_) | McpHttpError::HttpError(_) => {
            http::StatusCode::INTERNAL_SERVER_ERROR
        }
        McpHttpError::TransportError(_) => http::StatusCode::BAD_GATEWAY,
    };
    let body = serde_json::to_vec(&serde_json::json!({ "error": error.to_string() }))
        .unwrap_or_else(|_| b"{}".to_vec());
    response_from_parts(
        status,
        &http::HeaderMap::from_iter([(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/json"),
        )]),
        body,
    )
}

pub(crate) async fn to_rocket_response<'r>(response: http::Response<GenericBody>) -> Response<'r> {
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

        let mut builder = Response::build();
        builder.status(status_from_http(parts.status));
        for (name, value) in &parts.headers {
            if let Ok(value) = value.to_str() {
                builder.raw_header_adjoin(name.as_str().to_owned(), value.to_owned());
            }
        }
        builder.streamed_body(reader);
        return builder.finalize();
    }

    let bytes = match body.collect().await {
        Ok(collected) => collected.to_bytes().to_vec(),
        Err(error) => return error_reply(McpHttpError::HttpError(error.to_string())),
    };
    response_from_parts(parts.status, &parts.headers, bytes)
}
