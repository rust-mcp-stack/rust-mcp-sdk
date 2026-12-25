#[cfg(feature = "auth-client")]
use http::header::{HeaderMap, HeaderValue, ACCEPT, CONTENT_TYPE};
#[cfg(feature = "auth-client")]
use http::Method;
use rust_mcp_transport::error::TransportError;
use rust_mcp_transport::{HttpClient, HttpRequest};
use serde::de::DeserializeOwned;

#[cfg(feature = "auth-client")]
pub(crate) fn json_payload(value: &impl serde::Serialize) -> Result<bytes::Bytes, TransportError> {
    serde_json::to_vec(value)
        .map(bytes::Bytes::from)
        .map_err(|err| TransportError::Internal(format!("failed to serialize JSON body: {err}")))
}

#[cfg(feature = "auth-client")]
pub(crate) fn json_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/event-stream"),
    );
    headers
}

pub(crate) async fn get_json<T: DeserializeOwned>(
    client: &dyn HttpClient,
    url: &str,
) -> Result<T, TransportError> {
    let response = client.send(HttpRequest::get(url)).await?;
    if !response.status().is_success() {
        return Err(TransportError::Http(response.status()));
    }
    let bytes = response.collect_bytes().await?;
    serde_json::from_slice(&bytes)
        .map_err(|err| TransportError::Internal(format!("failed to parse JSON from {url}: {err}")))
}

#[cfg(feature = "auth-client")]
pub(crate) fn post_json_request(url: &str, body: bytes::Bytes) -> HttpRequest {
    HttpRequest {
        method: Method::POST,
        url: url.to_owned(),
        headers: json_headers(),
        body: Some(body),
        timeout: None,
    }
}

#[cfg(feature = "auth-client")]
pub(crate) fn post_form_request(url: &str, form: &[(&str, &str)]) -> HttpRequest {
    let body: String = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form.iter().copied())
        .finish();
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/x-www-form-urlencoded"),
    );
    HttpRequest {
        method: Method::POST,
        url: url.to_owned(),
        headers,
        body: Some(bytes::Bytes::from(body)),
        timeout: None,
    }
}
