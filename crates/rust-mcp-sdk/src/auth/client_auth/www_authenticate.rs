//! Helpers for parsing the `WWW-Authenticate` HTTP response header
//! (RFC 9110 §11.6.1 / RFC 6750).
//!
//! MCP servers that require OAuth return a `401 Unauthorized` (or
//! `403 Forbidden`) response with a `Bearer` challenge that may carry
//! several parameters:
//!
//! ```text
//! WWW-Authenticate: Bearer scope="mcp:read",
//!                          resource_metadata="https://example.com/.well-known/oauth-protected-resource",
//!                          error="insufficient_scope"
//! ```
//!
//! These utilities extract individual parameters from such a header.

/// Split the parameter list of a `WWW-Authenticate` header at the commas that
/// are not inside a quoted string. A backslash inside a quoted string escapes
/// the next character (RFC 9110 `quoted-pair`), so `\"` does not end the string.
pub(crate) fn split_header_params(params: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, c) in params.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                parts.push(&params[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&params[start..]);
    parts
}

/// Remove the surrounding quotes from a parameter value and resolve
/// `\x` escapes inside it. Unquoted values are returned as they are.
pub(crate) fn unquote_header_value(value: &str) -> String {
    let value = value.trim();
    let Some(inner) = value.strip_prefix('"') else {
        return value.to_string();
    };
    let inner = inner.strip_suffix('"').unwrap_or(inner);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Parse a single parameter value from a `WWW-Authenticate` header.
///
/// The auth scheme prefix (e.g. `Bearer`, `Basic`) is automatically
/// stripped. Parameter values are unquoted.
///
/// Returns `None` if the parameter is not present or its value is empty.
///
/// # Examples
///
/// ```
/// use rust_mcp_sdk::auth::parse_www_authenticate_param;
///
/// let h = r#"Bearer scope="mcp:read", resource_metadata="https://x/.well-known/oauth-protected-resource", error="invalid_token""#;
/// assert_eq!(parse_www_authenticate_param(h, "scope"), Some("mcp:read".into()));
/// assert_eq!(parse_www_authenticate_param(h, "error"), Some("invalid_token".into()));
/// assert_eq!(
///     parse_www_authenticate_param(h, "resource_metadata"),
///     Some("https://x/.well-known/oauth-protected-resource".into())
/// );
/// assert_eq!(parse_www_authenticate_param(h, "missing"), None);
/// ```
pub fn parse_www_authenticate_param(www_auth: &str, param_name: &str) -> Option<String> {
    let body = www_auth.trim_start();
    let body = body
        .strip_prefix("Bearer")
        .or_else(|| body.strip_prefix("bearer"))
        .or_else(|| body.strip_prefix("Basic"))
        .or_else(|| body.strip_prefix("basic"))
        .unwrap_or(body);
    let prefix = format!("{}=", param_name);
    for part in split_header_params(body) {
        let trimmed = part.trim();
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            let value = unquote_header_value(rest);
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bearer_scope() {
        let h = r#"Bearer scope="mcp:read""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
    }

    #[test]
    fn parses_multiple_params() {
        let h = r#"Bearer scope="mcp:read mcp:write", error="insufficient_scope""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read mcp:write".into())
        );
        assert_eq!(
            parse_www_authenticate_param(h, "error"),
            Some("insufficient_scope".into())
        );
    }

    #[test]
    fn parses_resource_metadata_url() {
        let h = r#"Bearer resource_metadata="https://example.com/.well-known/oauth-protected-resource""#;
        assert_eq!(
            parse_www_authenticate_param(h, "resource_metadata"),
            Some("https://example.com/.well-known/oauth-protected-resource".into())
        );
    }

    #[test]
    fn missing_param_returns_none() {
        let h = r#"Bearer scope="mcp:read""#;
        assert_eq!(parse_www_authenticate_param(h, "error"), None);
    }

    #[test]
    fn empty_value_returns_none() {
        let h = r#"Bearer scope="""#;
        assert_eq!(parse_www_authenticate_param(h, "scope"), None);
    }

    #[test]
    fn handles_no_scheme_prefix() {
        // Some servers omit the scheme; we still parse.
        let h = r#"scope="mcp:read""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
    }

    #[test]
    fn handles_lowercase_scheme() {
        let h = r#"bearer scope="mcp:read""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
    }

    #[test]
    fn keeps_commas_inside_quoted_values() {
        let h = r#"Bearer error="invalid_token", error_description="The token expired, sign in again", scope="a b""#;
        assert_eq!(
            parse_www_authenticate_param(h, "error_description"),
            Some("The token expired, sign in again".into())
        );
        assert_eq!(
            parse_www_authenticate_param(h, "error"),
            Some("invalid_token".into())
        );
        assert_eq!(parse_www_authenticate_param(h, "scope"), Some("a b".into()));
    }

    #[test]
    fn comma_text_does_not_create_fake_params() {
        let h = r#"Bearer error_description="bad, scope=admin", scope="mcp:read""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
    }

    #[test]
    fn handles_escaped_quotes() {
        let h = r#"Bearer error_description="say \"hi, there\" now", error="x""#;
        assert_eq!(
            parse_www_authenticate_param(h, "error_description"),
            Some(r#"say "hi, there" now"#.into())
        );
        assert_eq!(parse_www_authenticate_param(h, "error"), Some("x".into()));
    }

    #[test]
    fn handles_unquoted_value() {
        let h = r#"Bearer error=invalid_token"#;
        assert_eq!(
            parse_www_authenticate_param(h, "error"),
            Some("invalid_token".into())
        );
    }
}
