use crate::error::TransportResult;
use async_trait::async_trait;
use bytes::Bytes;
use futures::{Stream, TryStreamExt};
use http::{HeaderMap, Method, StatusCode};
use std::pin::Pin;
use std::time::Duration;

pub type HttpResponseStream = Pin<Box<dyn Stream<Item = TransportResult<Bytes>> + Send + 'static>>;

/// Transport-neutral outgoing HTTP request used by client transports and OAuth helpers.
#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: HeaderMap,
    pub body: Option<Bytes>,
    pub timeout: Option<Duration>,
}

impl HttpRequest {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: HeaderMap::new(),
            body: None,
            timeout: None,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::GET, url)
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::POST, url)
    }
}

/// Transport-neutral HTTP response. Bodies are consumed lazily so streaming
/// responses (SSE) and one-shot responses (JSON) share one representation.
pub struct HttpResponse {
    status: StatusCode,
    headers: HeaderMap,
    body: HttpResponseBody,
}

pub enum HttpResponseBody {
    Full(Bytes),
    Stream(HttpResponseStream),
}

impl HttpResponse {
    pub fn new(status: StatusCode, headers: HeaderMap, body: HttpResponseBody) -> Self {
        Self {
            status,
            headers,
            body,
        }
    }

    pub fn from_bytes(status: StatusCode, headers: HeaderMap, body: Bytes) -> Self {
        Self {
            status,
            headers,
            body: HttpResponseBody::Full(body),
        }
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    pub fn into_body(self) -> HttpResponseBody {
        self.body
    }

    pub async fn collect_bytes(self) -> TransportResult<Bytes> {
        self.body.collect().await
    }

    pub async fn text(self) -> TransportResult<String> {
        let bytes = self.collect_bytes().await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

impl HttpResponseBody {
    pub fn stream(stream: impl Stream<Item = TransportResult<Bytes>> + Send + 'static) -> Self {
        Self::Stream(Box::pin(stream))
    }

    pub async fn collect(self) -> TransportResult<Bytes> {
        match self {
            HttpResponseBody::Full(bytes) => Ok(bytes),
            HttpResponseBody::Stream(stream) => {
                let bytes = stream
                    .try_fold(Vec::new(), |mut buf, chunk| async move {
                        buf.extend_from_slice(&chunk);
                        Ok(buf)
                    })
                    .await?;
                Ok(Bytes::from(bytes))
            }
        }
    }

    pub fn into_stream(self) -> HttpResponseStream {
        match self {
            HttpResponseBody::Full(bytes) => {
                Box::pin(futures::stream::once(async move { Ok(bytes) }))
            }
            HttpResponseBody::Stream(stream) => stream,
        }
    }
}

/// Minimal async HTTP client abstraction used by MCP client transports and auth helpers.
///
/// Implement this trait to plug a custom HTTP client (for example an
/// edge/runtime-native fetch API) into the SDK.
#[async_trait]
pub trait HttpClient: Send + Sync {
    async fn send(&self, request: HttpRequest) -> TransportResult<HttpResponse>;
}
