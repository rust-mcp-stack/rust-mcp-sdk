//! CORS policy and preflight handling for [`crate::McpWorker`].

use bytes::Bytes;
use http::header::{self, HeaderMap, HeaderValue};
use http::{Response, StatusCode};

use crate::{build_response, plain_text, WorkerResponse};

/// Allowed origins for browser requests to the Worker endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CorsOrigins {
    /// Allow any origin with `Access-Control-Allow-Origin: *`.
    Any,
    /// Allow only exact origin strings and echo matching origins back.
    List(Vec<String>),
}

impl CorsOrigins {
    /// Creates an explicit origin allowlist.
    pub fn list<I, S>(origins: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::List(origins.into_iter().map(Into::into).collect())
    }

    /// Returns `true` when `origin` is permitted by this policy.
    pub fn allows(&self, origin: &str) -> bool {
        match self {
            Self::Any => true,
            Self::List(origins) => origins.iter().any(|allowed| allowed == origin),
        }
    }
}

/// CORS configuration for the Worker endpoint.
#[derive(Debug, Clone)]
pub struct CorsConfig {
    /// Origins allowed to call the endpoint.
    ///
    /// Defaults to an empty [`CorsOrigins::List`] so the endpoint fails closed
    /// until allowed origins are configured explicitly.
    pub allow_origins: CorsOrigins,
    /// Comma-separated methods allowed in preflight responses.
    pub allow_methods: String,
    /// Comma-separated request headers allowed in preflight.
    ///
    /// Entries ending in `*` match any requested header with that prefix.
    pub allow_headers: String,
    /// Optional `Access-Control-Max-Age` value in seconds.
    pub max_age: Option<u32>,
}

impl Default for CorsConfig {
    fn default() -> Self {
        Self {
            allow_origins: CorsOrigins::List(Vec::new()),
            allow_methods: "POST, OPTIONS".to_string(),
            allow_headers: "content-type, accept, authorization, mcp-method, mcp-name, \
                            mcp-protocol-version, mcp-param-*"
                .to_string(),
            max_age: Some(600),
        }
    }
}

pub(crate) fn request_origin(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
}

pub(crate) fn preflight_response(headers: &HeaderMap, cors: &CorsConfig) -> WorkerResponse {
    let origin = request_origin(headers);
    let requested = requested_headers(headers);
    let mut response =
        if let Err((status, message)) = validate_preflight(origin, headers, &requested, cors) {
            plain_text(status, message)
        } else {
            let mut response = build_response(StatusCode::NO_CONTENT, Bytes::new(), None);
            let headers = response.headers_mut();
            if !cors.allow_methods.trim().is_empty() {
                if let Ok(value) = HeaderValue::from_str(&cors.allow_methods) {
                    headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, value);
                }
            }
            let allow_headers = allow_headers_header_value(cors, &requested);
            if !allow_headers.is_empty() {
                if let Ok(value) = HeaderValue::from_str(&allow_headers) {
                    headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, value);
                }
            }
            if let Some(max_age) = cors.max_age {
                if let Ok(value) = HeaderValue::from_str(&max_age.to_string()) {
                    headers.insert(header::ACCESS_CONTROL_MAX_AGE, value);
                }
            }
            response
        };

    let allow_origin = match &cors.allow_origins {
        CorsOrigins::Any => Some("*"),
        CorsOrigins::List(origins) => origin.filter(|origin| origins.iter().any(|o| o == origin)),
    };
    if let Some(value) = allow_origin.and_then(|origin| HeaderValue::from_str(origin).ok()) {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }

    let response_headers = response.headers_mut();
    if matches!(cors.allow_origins, CorsOrigins::List(_)) {
        append_vary(response_headers, "Origin");
    }
    append_vary(response_headers, "Access-Control-Request-Method");
    append_vary(response_headers, "Access-Control-Request-Headers");
    response
}

pub(crate) fn apply_cors<B>(
    response: &mut Response<B>,
    cors: Option<&CorsConfig>,
    origin: Option<&str>,
) {
    if let Some(cors) = cors {
        add_cors_headers(response, cors, origin);
    }
}

fn requested_headers(headers: &HeaderMap) -> Vec<&str> {
    let mut requested = Vec::new();
    for value in headers
        .get_all(header::ACCESS_CONTROL_REQUEST_HEADERS)
        .iter()
    {
        let Ok(value) = value.to_str() else {
            continue;
        };
        requested.extend(
            value
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty()),
        );
    }
    requested
}

fn validate_preflight(
    origin: Option<&str>,
    headers: &HeaderMap,
    requested: &[&str],
    cors: &CorsConfig,
) -> Result<(), (StatusCode, &'static str)> {
    match &cors.allow_origins {
        CorsOrigins::Any => {}
        CorsOrigins::List(origins) => match origin {
            None => {
                return Err((StatusCode::BAD_REQUEST, "CORS origin missing in preflight"));
            }
            Some(origin) if !origins.iter().any(|allowed| allowed == origin) => {
                return Err((StatusCode::FORBIDDEN, "CORS origin not allowed"));
            }
            Some(_) => {}
        },
    }

    if let Some(method) = headers
        .get(header::ACCESS_CONTROL_REQUEST_METHOD)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|method| !method.is_empty())
    {
        let allowed = cors
            .allow_methods
            .split(',')
            .map(str::trim)
            .filter(|allowed| !allowed.is_empty())
            .any(|allowed| allowed.eq_ignore_ascii_case(method));
        if !allowed {
            return Err((StatusCode::METHOD_NOT_ALLOWED, "CORS method not allowed"));
        }
    }

    for requested_header in requested {
        let allowed = cors
            .allow_headers
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .any(|allowed| match allowed.strip_suffix('*') {
                Some(prefix) => starts_with_ignore_ascii_case(requested_header, prefix),
                None => allowed.eq_ignore_ascii_case(requested_header),
            });
        if !allowed {
            return Err((StatusCode::BAD_REQUEST, "CORS header not allowed"));
        }
    }

    Ok(())
}

fn starts_with_ignore_ascii_case(value: &str, prefix: &str) -> bool {
    value
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn allow_headers_header_value(cors: &CorsConfig, requested: &[&str]) -> String {
    let configured: Vec<&str> = cors
        .allow_headers
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.ends_with('*'))
        .collect();
    let mut value = configured.join(", ");
    for (index, header) in requested.iter().enumerate() {
        let duplicate = configured
            .iter()
            .any(|name| name.eq_ignore_ascii_case(header))
            || requested[..index]
                .iter()
                .any(|name| name.eq_ignore_ascii_case(header));
        if duplicate {
            continue;
        }
        if !value.is_empty() {
            value.push_str(", ");
        }
        value.push_str(header);
    }
    value
}

fn append_vary(headers: &mut HeaderMap, value: &str) {
    let mut combined: Option<String> = None;
    for existing in headers.get_all(header::VARY).iter() {
        let Ok(existing) = existing.to_str() else {
            continue;
        };
        if existing
            .split(',')
            .any(|part| part.trim().eq_ignore_ascii_case(value))
        {
            return;
        }
        match &mut combined {
            Some(combined) => {
                combined.push_str(", ");
                combined.push_str(existing);
            }
            None => combined = Some(existing.to_owned()),
        }
    }
    match combined {
        Some(mut combined) => {
            combined.push_str(", ");
            combined.push_str(value);
            if let Ok(header_value) = HeaderValue::from_str(&combined) {
                headers.insert(header::VARY, header_value);
            }
        }
        None => {
            if let Ok(header_value) = HeaderValue::from_str(value) {
                headers.insert(header::VARY, header_value);
            }
        }
    }
}

fn add_cors_headers<B>(response: &mut Response<B>, cors: &CorsConfig, origin: Option<&str>) {
    if matches!(cors.allow_origins, CorsOrigins::List(_)) {
        append_vary(response.headers_mut(), "Origin");
    }
    let Some(origin) = origin else {
        return;
    };
    let allow_origin = match &cors.allow_origins {
        CorsOrigins::Any => Some("*"),
        CorsOrigins::List(origins) if origins.iter().any(|allowed| allowed == origin) => {
            Some(origin)
        }
        CorsOrigins::List(_) => None,
    };
    if let Some(value) = allow_origin.and_then(|origin| HeaderValue::from_str(origin).ok()) {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
}

#[cfg(test)]
pub(crate) fn list_cors() -> CorsConfig {
    CorsConfig {
        allow_origins: CorsOrigins::list(["https://app.example.com"]),
        ..CorsConfig::default()
    }
}

#[cfg(test)]
pub(crate) fn header_str<B>(response: &Response<B>, name: header::HeaderName) -> Option<&str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preflight_headers(
        origin: Option<&str>,
        method: Option<&str>,
        requested_headers: Option<&str>,
    ) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, HeaderValue::from_str(origin).unwrap());
        }
        if let Some(method) = method {
            headers.insert(
                header::ACCESS_CONTROL_REQUEST_METHOD,
                HeaderValue::from_str(method).unwrap(),
            );
        }
        if let Some(requested_headers) = requested_headers {
            headers.insert(
                header::ACCESS_CONTROL_REQUEST_HEADERS,
                HeaderValue::from_str(requested_headers).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn cors_defaults_fail_closed_and_allow_authorization() {
        let cors = CorsConfig::default();
        assert_eq!(cors.allow_origins, CorsOrigins::List(Vec::new()));
        assert!(!cors.allow_origins.allows("https://app.example.com"));
        assert!(cors.allow_headers.contains("authorization"));
        assert!(cors.allow_headers.contains("mcp-param-*"));

        let allowed = CorsOrigins::list(["https://app.example.com"]);
        assert!(allowed.allows("https://app.example.com"));
        assert!(!allowed.allows("https://app.example.com/"));
        assert!(CorsOrigins::Any.allows("https://anything.example.com"));
    }

    #[test]
    fn cors_preflight_validates_origin_method_and_headers() {
        let cors = list_cors();

        let missing_origin =
            preflight_response(&preflight_headers(None, Some("POST"), None), &cors);
        assert_eq!(missing_origin.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            header_str(&missing_origin, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );

        let disallowed = preflight_response(
            &preflight_headers(Some("https://evil.example.com"), Some("POST"), None),
            &cors,
        );
        assert_eq!(disallowed.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            header_str(&disallowed, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );
        assert!(header_str(&disallowed, header::VARY).is_some_and(|vary| vary.contains("Origin")));

        let valid = preflight_response(
            &preflight_headers(
                Some("https://app.example.com"),
                Some("POST"),
                Some("Content-Type, authorization, MCP-Param-City"),
            ),
            &cors,
        );
        assert_eq!(valid.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header_str(&valid, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("https://app.example.com")
        );
        assert_eq!(
            header_str(&valid, header::ACCESS_CONTROL_ALLOW_METHODS),
            Some("POST, OPTIONS")
        );
        assert_eq!(
            header_str(&valid, header::ACCESS_CONTROL_MAX_AGE),
            Some("600")
        );
        let allow_headers =
            header_str(&valid, header::ACCESS_CONTROL_ALLOW_HEADERS).expect("allow headers");
        assert!(allow_headers.contains("authorization"));
        assert!(allow_headers.contains("MCP-Param-City"));
        assert!(!allow_headers.contains("mcp-param-*"));
        assert!(header_str(&valid, header::VARY).is_some_and(|vary| {
            vary.contains("Origin")
                && vary.contains("Access-Control-Request-Method")
                && vary.contains("Access-Control-Request-Headers")
        }));

        let disallowed_method = preflight_response(
            &preflight_headers(Some("https://app.example.com"), Some("DELETE"), None),
            &cors,
        );
        assert_eq!(disallowed_method.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            header_str(&disallowed_method, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("https://app.example.com")
        );

        let disallowed_header = preflight_response(
            &preflight_headers(
                Some("https://app.example.com"),
                Some("POST"),
                Some("x-not-allowed, xmcp-param-city"),
            ),
            &cors,
        );
        assert_eq!(disallowed_header.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn cors_any_origin_preflight_allows_wildcard_and_missing_origin() {
        let cors = CorsConfig {
            allow_origins: CorsOrigins::Any,
            ..CorsConfig::default()
        };

        let missing_origin =
            preflight_response(&preflight_headers(None, Some("POST"), None), &cors);
        assert_eq!(missing_origin.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header_str(&missing_origin, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("*")
        );

        let arbitrary = preflight_response(
            &preflight_headers(
                Some("https://anything.example.com"),
                Some("POST"),
                Some("mcp-param-query"),
            ),
            &cors,
        );
        assert_eq!(arbitrary.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header_str(&arbitrary, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("*")
        );
        assert!(!header_str(&arbitrary, header::VARY)
            .unwrap_or_default()
            .contains("Origin"));
    }

    #[test]
    fn cors_normal_response_headers_follow_origin_policy() {
        let list = list_cors();
        let mut matching = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(&mut matching, Some(&list), Some("https://app.example.com"));
        assert_eq!(
            header_str(&matching, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("https://app.example.com")
        );
        assert_eq!(header_str(&matching, header::VARY), Some("Origin"));

        let mut disallowed = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(
            &mut disallowed,
            Some(&list),
            Some("https://evil.example.com"),
        );
        assert_eq!(
            header_str(&disallowed, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );
        assert_eq!(header_str(&disallowed, header::VARY), Some("Origin"));

        let mut missing = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(&mut missing, Some(&list), None);
        assert_eq!(
            header_str(&missing, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );
        assert_eq!(header_str(&missing, header::VARY), Some("Origin"));

        let any = CorsConfig {
            allow_origins: CorsOrigins::Any,
            ..CorsConfig::default()
        };
        let mut wildcard = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(
            &mut wildcard,
            Some(&any),
            Some("https://anything.example.com"),
        );
        assert_eq!(
            header_str(&wildcard, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("*")
        );
        assert_eq!(header_str(&wildcard, header::VARY), None);

        let mut wildcard_missing = build_response(StatusCode::OK, Bytes::new(), None);
        apply_cors(&mut wildcard_missing, Some(&any), None);
        assert_eq!(
            header_str(&wildcard_missing, header::ACCESS_CONTROL_ALLOW_ORIGIN),
            None
        );
    }

    #[test]
    fn cors_vary_preserves_existing_values_and_deduplicates() {
        let mut response = build_response(StatusCode::OK, Bytes::new(), None);
        response
            .headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
        apply_cors(
            &mut response,
            Some(&list_cors()),
            Some("https://app.example.com"),
        );
        apply_cors(
            &mut response,
            Some(&list_cors()),
            Some("https://app.example.com"),
        );
        assert_eq!(
            header_str(&response, header::VARY),
            Some("Accept-Encoding, Origin")
        );
    }
}
