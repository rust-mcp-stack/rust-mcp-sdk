//! Opt-in Host/Origin validation for DNS rebinding protection.

use http::header::{self, HeaderMap};
use http::Uri;
use rust_mcp_sdk::schema::schema_utils::SdkError;

/// Opt-in Host/Origin validation for local or fixed-host deployments.
///
/// Production Workers should configure their public host(s)/origin(s) explicitly;
/// localhost values are never applied by default. When enabled, these checks
/// run before the health path, mount-path lookup, CORS preflight, and auth hook.
#[derive(Debug, Clone)]
pub struct DnsRebindingConfig {
    /// Allowed `Host` values: exact `host[:port]` (or `[ipv6]:port`), or a host without a
    /// port to allow any port on that host.
    pub allowed_hosts: Vec<String>,
    /// Allowed `Origin` values: exact `scheme://host[:port]`, or `scheme://host` to allow
    /// any port on that origin host.
    pub allowed_origins: Vec<String>,
}

pub(crate) fn validate_host_and_origin(
    headers: &HeaderMap,
    uri: &Uri,
    config: &DnsRebindingConfig,
) -> Result<(), SdkError> {
    if !config.allowed_hosts.is_empty() {
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| uri.authority().map(|authority| authority.as_str()));
        let allowed = host.is_some_and(|host| {
            config
                .allowed_hosts
                .iter()
                .any(|allowed| host_matches(allowed, host))
        });
        if !allowed {
            return Err(SdkError::bad_request().with_message("Forbidden: Host is not allowed"));
        }
    }

    if !config.allowed_origins.is_empty() {
        if let Some(origin) = headers
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let allowed = config
                .allowed_origins
                .iter()
                .any(|allowed| origin_matches(allowed, origin));
            if !allowed {
                return Err(
                    SdkError::bad_request().with_message("Forbidden: Origin is not allowed")
                );
            }
        }
    }

    Ok(())
}

fn host_matches(allowed: &str, host: &str) -> bool {
    let allowed = allowed.trim();
    let host = host.trim();
    if allowed.eq_ignore_ascii_case(host) {
        return true;
    }
    if authority_has_port(allowed) {
        return false;
    }
    authority_host(allowed).eq_ignore_ascii_case(authority_host(host))
}

fn authority_has_port(value: &str) -> bool {
    if value.starts_with('[') {
        value
            .find(']')
            .is_some_and(|end| value[end + 1..].starts_with(':'))
    } else {
        value.contains(':')
    }
}

fn authority_host(value: &str) -> &str {
    if value.starts_with('[') {
        value.find(']').map_or(value, |end| &value[..=end])
    } else {
        value.split(':').next().unwrap_or(value)
    }
}

fn origin_matches(allowed: &str, origin: &str) -> bool {
    let allowed = allowed.trim();
    let origin = origin.trim();
    if allowed.eq_ignore_ascii_case(origin) {
        return true;
    }
    let (Ok(allowed_uri), Ok(origin_uri)) = (allowed.parse::<Uri>(), origin.parse::<Uri>()) else {
        return false;
    };
    allowed_uri.port_u16().is_none()
        && allowed_uri
            .scheme_str()
            .zip(origin_uri.scheme_str())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        && allowed_uri
            .host()
            .zip(origin_uri.host())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_origin_validation_accepts_configured_values() {
        let config = DnsRebindingConfig {
            allowed_hosts: vec!["127.0.0.1".to_string(), "[::1]".to_string()],
            allowed_origins: vec!["http://127.0.0.1".to_string()],
        };
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "127.0.0.1:9123".parse().unwrap());
        headers.insert(header::ORIGIN, "http://127.0.0.1:9123".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:9123/mcp"),
            &config
        )
        .is_ok());

        headers.insert(header::HOST, "[::1]:9123".parse().unwrap());
        headers.remove(header::ORIGIN);
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://[::1]:9123/mcp"),
            &config
        )
        .is_ok());

        headers.insert(header::HOST, "evil.example.com".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:9123/mcp"),
            &config
        )
        .is_err());

        headers.insert(header::HOST, "127.0.0.1:9123".parse().unwrap());
        headers.insert(header::ORIGIN, "http://evil.example.com".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:9123/mcp"),
            &config
        )
        .is_err());
    }

    #[test]
    fn explicit_host_and_origin_ports_stay_exact() {
        let config = DnsRebindingConfig {
            allowed_hosts: vec!["127.0.0.1:8787".to_string()],
            allowed_origins: vec!["http://127.0.0.1:8787".to_string()],
        };
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "127.0.0.1:8787".parse().unwrap());
        headers.insert(header::ORIGIN, "http://127.0.0.1:8787".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:8787/mcp"),
            &config
        )
        .is_ok());

        headers.insert(header::HOST, "127.0.0.1:9123".parse().unwrap());
        headers.insert(header::ORIGIN, "http://127.0.0.1:9123".parse().unwrap());
        assert!(validate_host_and_origin(
            &headers,
            &Uri::from_static("http://127.0.0.1:9123/mcp"),
            &config
        )
        .is_err());
    }
}
