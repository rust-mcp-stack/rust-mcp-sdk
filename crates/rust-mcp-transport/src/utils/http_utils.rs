use crate::error::{TransportError, TransportResult};
use crate::http_client::{HttpClient, HttpRequest, HttpResponse};
use crate::{SessionId, MCP_SESSION_ID_HEADER};

use bytes::Bytes;
use http::header::{HeaderMap, HeaderValue, ACCEPT, CONTENT_TYPE};
use http::Method;

#[cfg(feature = "streamable-http-client")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseType {
    EventStream,
    Json,
}

/// Determines the response type based on the `Content-Type` header.
#[cfg(feature = "streamable-http-client")]
pub fn validate_response_type(response: &HttpResponse) -> TransportResult<ResponseType> {
    match response.headers().get(CONTENT_TYPE) {
        Some(content_type) => {
            let content_type_str = content_type.to_str().map_err(|_| {
                TransportError::UnexpectedContentType("<invalid UTF-8>".to_string())
            })?;

            // Normalize to lowercase for case-insensitive comparison
            let content_type_normalized = content_type_str.to_ascii_lowercase();
            // Content-Type may carry parameters (e.g. `application/json; charset=utf-8`).
            let media_type = content_type_normalized
                .split(';')
                .next()
                .unwrap_or("")
                .trim();

            match media_type {
                "text/event-stream" => Ok(ResponseType::EventStream),
                "application/json" => Ok(ResponseType::Json),
                other => Err(TransportError::UnexpectedContentType(other.to_string())),
            }
        }
        None => Err(TransportError::UnexpectedContentType("<empty>".to_string())),
    }
}

fn insert_session_header(
    headers: &mut HeaderMap,
    session_id: Option<&SessionId>,
) -> TransportResult<()> {
    if let Some(session_id) = session_id {
        let value =
            HeaderValue::from_str(session_id).map_err(|err| TransportError::Configuration {
                message: format!("Invalid session id header value: {err}"),
            })?;
        headers.insert(MCP_SESSION_ID_HEADER, value);
    }
    Ok(())
}

/// Sends an HTTP POST request with the given body and headers.
pub async fn http_post(
    client: &dyn HttpClient,
    post_url: &str,
    body: String,
    session_id: Option<&SessionId>,
    headers: Option<&HeaderMap>,
) -> TransportResult<HttpResponse> {
    let mut req_headers = HeaderMap::new();
    req_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    req_headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/event-stream"),
    );
    if let Some(map) = headers {
        req_headers.extend(map.clone());
    }
    insert_session_header(&mut req_headers, session_id)?;

    let request = HttpRequest {
        method: Method::POST,
        url: post_url.to_owned(),
        headers: req_headers,
        body: Some(Bytes::from(body)),
        timeout: None,
    };
    let response = client.send(request).await?;
    if !response.status().is_success() {
        let status = response.status();
        // On the stateless wire (2026-07-28), protocol errors (e.g. version
        // negotiation via `UNSUPPORTED_PROTOCOL_VERSION` -32022) are returned
        // as a JSON-RPC error body with a non-2xx HTTP status. Surface the
        // JSON-RPC error (code + data) so callers can react — e.g. retry with
        // one of the server's advertised `supported` versions.
        if let Ok(body) = response.collect_bytes().await {
            if let Ok(error_response) =
                serde_json::from_slice::<crate::schema::JsonrpcErrorResponse>(&body)
            {
                return Err(TransportError::JsonrpcError(error_response.error));
            }
        }
        return Err(TransportError::Http(status));
    }
    Ok(response)
}

#[cfg(feature = "streamable-http-client")]
pub async fn http_get(
    client: &dyn HttpClient,
    url: &str,
    session_id: Option<&SessionId>,
    headers: Option<&HeaderMap>,
) -> TransportResult<HttpResponse> {
    let mut req_headers = HeaderMap::new();
    req_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    req_headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/event-stream"),
    );
    if let Some(map) = headers {
        req_headers.extend(map.clone());
    }
    insert_session_header(&mut req_headers, session_id)?;

    let request = HttpRequest {
        method: Method::GET,
        url: url.to_owned(),
        headers: req_headers,
        body: None,
        timeout: None,
    };
    let response = client.send(request).await?;
    if !response.status().is_success() {
        return Err(TransportError::Http(response.status()));
    }
    Ok(response)
}

#[cfg(feature = "sse-client")]
pub fn extract_origin(url: &str) -> Option<String> {
    // Remove the fragment first (everything after '#')
    let url = url.split('#').next()?; // Keep only part before `#`

    // Split scheme and the rest
    let (scheme, rest) = url.split_once("://")?;

    // Get host and optionally the port (before the first '/', '?' or '#')
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let host_port = &rest[..end];

    // Reconstruct origin
    Some(format!("{scheme}://{host_port}"))
}

#[cfg(all(test, feature = "sse-client-reqwest"))]
mod tests {
    use super::*;
    use http::header::{HeaderMap, HeaderName, HeaderValue};
    use reqwest::Client;
    use wiremock::{
        matchers::{body_json_string, header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    /// Helper function to create custom headers for testing
    fn create_test_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-custom-header"),
            HeaderValue::from_static("test-value"),
        );
        headers
    }

    #[tokio::test]
    async fn test_http_post_success() {
        // Start a mock server
        let mock_server = MockServer::start().await;

        // Mock a successful POST response
        Mock::given(method("POST"))
            .and(path("/test"))
            .and(header("Content-Type", "application/json"))
            .and(body_json_string(r#"{"key":"value"}"#))
            .respond_with(ResponseTemplate::new(200))
            .mount(&mock_server)
            .await;

        let client = Client::new();
        let url = format!("{}/test", mock_server.uri());
        let body = r#"{"key":"value"}"#.to_string();
        let headers = None;

        // Perform the POST request
        let result = http_post(&client, &url, body, None, headers.as_ref()).await;

        // Assert the result is Ok
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_http_post_non_success_status() {
        // Start a mock server
        let mock_server = MockServer::start().await;

        // Mock a 400 Bad Request response
        Mock::given(method("POST"))
            .and(path("/test"))
            .and(header("Content-Type", "application/json"))
            .respond_with(ResponseTemplate::new(400))
            .mount(&mock_server)
            .await;

        let client = Client::new();
        let url = format!("{}/test", mock_server.uri());
        let body = r#"{"key":"value"}"#.to_string();
        let headers = None;

        // Perform the POST request
        let result = http_post(&client, &url, body, None, headers.as_ref()).await;

        // Assert the result is an HttpError with status 400
        match result {
            Err(TransportError::Http(status)) => assert_eq!(status, 400),
            _ => panic!("Expected HttpError with status 400"),
        }
    }

    #[tokio::test]
    async fn test_http_post_with_custom_headers() {
        // Start a mock server
        let mock_server = MockServer::start().await;

        // Mock a successful POST response with custom header
        Mock::given(method("POST"))
            .and(path("/test"))
            .and(header("Content-Type", "application/json"))
            .and(header("x-custom-header", "test-value"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&mock_server)
            .await;

        let client = Client::new();
        let url = format!("{}/test", mock_server.uri());
        let body = r#"{"key":"value"}"#.to_string();
        let headers = Some(create_test_headers());

        // Perform the POST request
        let result = http_post(&client, &url, body, None, headers.as_ref()).await;

        // Assert the result is Ok
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_http_post_network_error() {
        // Use an invalid URL to simulate a network error
        let client = Client::new();
        let url = "http://localhost:9999/test"; // Assuming no server is running on this port
        let body = r#"{"key":"value"}"#.to_string();
        let headers = None;

        // Perform the POST request
        let result = http_post(&client, url, body, None, headers.as_ref()).await;

        // Assert the result is an error (likely a connection error)
        assert!(result.is_err());
    }

    #[test]
    fn test_extract_origin_with_path() {
        let url = "https://example.com:8080/some/path";
        assert_eq!(
            extract_origin(url),
            Some("https://example.com:8080".to_string())
        );
    }

    #[test]
    fn test_extract_origin_without_path() {
        let url = "https://example.com";
        assert_eq!(extract_origin(url), Some("https://example.com".to_string()));
    }

    #[test]
    fn test_extract_origin_with_fragment() {
        let url = "https://example.com:8080/path#section";
        assert_eq!(
            extract_origin(url),
            Some("https://example.com:8080".to_string())
        );
    }

    #[test]
    fn test_extract_origin_with_query_and_no_path() {
        assert_eq!(
            extract_origin("http://localhost:8080?sessionId=abc"),
            Some("http://localhost:8080".to_string())
        );
        assert_eq!(
            extract_origin("http://example.com?next=/a/b"),
            Some("http://example.com".to_string())
        );
        assert_eq!(
            extract_origin("http://example.com#section"),
            Some("http://example.com".to_string())
        );
    }

    #[test]
    fn test_extract_origin_invalid_url() {
        let url = "example.com/path";
        assert_eq!(extract_origin(url), None);
    }

    #[test]
    fn test_extract_origin_empty_string() {
        assert_eq!(extract_origin(""), None);
    }
}

#[cfg(test)]
mod custom_client_tests {
    use super::*;
    use crate::error::TransportResult;
    use crate::http_client::{HttpClient, HttpRequest, HttpResponse};
    use bytes::Bytes;
    use http::{HeaderMap, StatusCode};
    use std::sync::{Arc, Mutex};

    struct CaptureClient {
        last_request: Arc<Mutex<Option<HttpRequest>>>,
    }

    #[async_trait::async_trait]
    impl HttpClient for CaptureClient {
        async fn send(&self, request: HttpRequest) -> TransportResult<HttpResponse> {
            *self.last_request.lock().unwrap() = Some(request);
            Ok(HttpResponse::from_bytes(
                StatusCode::OK,
                HeaderMap::new(),
                Bytes::from_static(br#"{"ok":true}"#),
            ))
        }
    }

    #[tokio::test]
    async fn http_post_uses_injected_client() {
        let last_request = Arc::new(Mutex::new(None));
        let client = CaptureClient {
            last_request: last_request.clone(),
        };
        let response = http_post(
            &client,
            "https://example.test/mcp",
            "{}".to_string(),
            Some(&"session-1".to_string()),
            None,
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.collect_bytes().await.unwrap();
        assert_eq!(bytes, Bytes::from_static(br#"{"ok":true}"#));

        let captured = last_request.lock().unwrap().take().unwrap();
        assert_eq!(captured.url, "https://example.test/mcp");
        assert_eq!(captured.method, Method::POST);
        assert_eq!(
            captured.headers.get(MCP_SESSION_ID_HEADER).unwrap(),
            "session-1"
        );
        assert_eq!(captured.body.as_deref(), Some(b"{}".as_slice()));
    }
}
