use crate::error::{TransportError, TransportResult};
use crate::http_client::{HttpClient, HttpRequest, HttpResponse, HttpResponseBody};
use async_trait::async_trait;
use futures::StreamExt;

/// Default [`HttpClient`] implementation backed by `reqwest`.
#[derive(Clone, Default)]
pub struct ReqwestHttpClient {
    client: reqwest::Client,
}

impl ReqwestHttpClient {
    /// Creates a client using reqwest's default configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Wraps an existing `reqwest::Client` (for example one with custom timeouts/TLS).
    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl HttpClient for ReqwestHttpClient {
    async fn send(&self, request: HttpRequest) -> TransportResult<HttpResponse> {
        let mut builder = self
            .client
            .request(request.method, &request.url)
            .headers(request.headers);
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        if let Some(timeout) = request.timeout {
            builder = builder.timeout(timeout);
        }

        let response = builder.send().await?;
        let status = response.status();
        let headers = response.headers().clone();
        let stream = response
            .bytes_stream()
            .map(|chunk| chunk.map_err(TransportError::from));

        Ok(HttpResponse::new(
            status,
            headers,
            HttpResponseBody::stream(stream),
        ))
    }
}

#[async_trait]
impl HttpClient for reqwest::Client {
    async fn send(&self, request: HttpRequest) -> TransportResult<HttpResponse> {
        ReqwestHttpClient::with_client(self.clone())
            .send(request)
            .await
    }
}
