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

/// One parsed `WWW-Authenticate` challenge.
#[derive(Debug)]
pub(crate) struct AuthChallenge<'a> {
    /// Auth scheme (e.g. `Bearer`), or `""` for a scheme-less parameter list.
    pub(crate) scheme: &'a str,
    /// Raw auth-param segments for this challenge, quoted values intact.
    pub(crate) params: Vec<&'a str>,
}

impl AuthChallenge<'_> {
    pub(crate) fn is_bearer(&self) -> bool {
        self.scheme.eq_ignore_ascii_case("bearer")
    }

    /// Returns the unquoted value of `name` in this challenge, if present.
    pub(crate) fn param(&self, name: &str) -> Option<String> {
        for part in &self.params {
            let part = part.trim();
            if let Some(rest) = part
                .strip_prefix(name)
                .and_then(|rest| rest.strip_prefix('='))
            {
                let value = unquote_header_value(rest);
                if !value.is_empty() {
                    return Some(value);
                }
            }
        }
        None
    }
}

/// Splits a `WWW-Authenticate` header into challenges.
///
/// Commas inside quoted strings are preserved. A comma-separated segment whose
/// first token is followed by `=` is an auth-param of the current challenge; a
/// segment whose first token is followed by whitespace (or the end of the
/// header) starts a new challenge. That is the standard heuristic for the
/// ambiguous `#challenge` / `#auth-param` grammar, since a scheme cannot
/// contain `=`.
pub(crate) fn parse_auth_challenges(header: &str) -> Vec<AuthChallenge<'_>> {
    let mut challenges: Vec<AuthChallenge<'_>> = Vec::new();

    for raw_part in split_header_params(header) {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }

        let (token, rest) = split_first_token(part);
        let rest = rest.trim_start();
        if rest.starts_with('=') {
            // Auth-param. Attach it to the current challenge, or start a
            // scheme-less challenge for headers that omit the scheme.
            match challenges.last_mut() {
                Some(current) => current.params.push(part),
                None => challenges.push(AuthChallenge {
                    scheme: "",
                    params: vec![part],
                }),
            }
        } else {
            challenges.push(AuthChallenge {
                scheme: token,
                params: if rest.is_empty() {
                    Vec::new()
                } else {
                    vec![rest]
                },
            });
        }
    }

    challenges
}

/// Returns the challenges to use for MCP auth.
///
/// When a `Bearer` challenge is present, only `Bearer` challenges are
/// yielded. Otherwise every challenge is yielded, preserving the previous
/// behavior for scheme-less headers and headers with a single non-Bearer
/// challenge.
pub(crate) fn select_challenges<'a, 'h>(
    challenges: &'a [AuthChallenge<'h>],
) -> impl Iterator<Item = &'a AuthChallenge<'h>> + 'a {
    let has_bearer = challenges.iter().any(AuthChallenge::is_bearer);
    challenges
        .iter()
        .filter(move |challenge| !has_bearer || challenge.is_bearer())
}

fn split_first_token(part: &str) -> (&str, &str) {
    let end = part
        .char_indices()
        .find(|(_, c)| !is_tchar(*c))
        .map_or(part.len(), |(index, _)| index);
    part.split_at(end)
}

/// RFC 9110 `tchar`.
fn is_tchar(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            '!' | '#'
                | '$'
                | '%'
                | '&'
                | '\''
                | '*'
                | '+'
                | '-'
                | '.'
                | '^'
                | '_'
                | '`'
                | '|'
                | '~'
        )
}

/// Parse a single parameter value from a `WWW-Authenticate` header.
///
/// A `Bearer` challenge is preferred when present; otherwise every challenge
/// is searched, so single-challenge and scheme-less headers keep working.
/// Parameter values are unquoted and quoted-pair escapes are resolved.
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
    let challenges = parse_auth_challenges(www_auth);
    let value = select_challenges(&challenges).find_map(|challenge| challenge.param(param_name));
    value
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

    #[test]
    fn parses_bearer_challenge_after_basic() {
        let h = r#"Basic realm="legacy", Bearer resource_metadata="https://mcp.example/prm""#;
        assert_eq!(
            parse_www_authenticate_param(h, "resource_metadata"),
            Some("https://mcp.example/prm".into())
        );
    }

    #[test]
    fn does_not_read_params_from_other_challenges() {
        let h = r#"Bearer realm="mcp", Basic realm="legacy", error="invalid_token""#;
        assert_eq!(parse_www_authenticate_param(h, "realm"), Some("mcp".into()));
        // The Basic challenge's `error` must not leak into the Bearer result.
        assert_eq!(parse_www_authenticate_param(h, "error"), None);
    }

    #[test]
    fn parses_uppercase_bearer_scheme() {
        let h = r#"BEARER scope="mcp:read""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
    }

    #[test]
    fn handles_token68_challenge_before_bearer() {
        let h = r#"Basic dXNlcjpwYXNz==, Bearer scope="mcp:read""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
    }

    #[test]
    fn scheme_less_header_still_parses_multiple_params() {
        let h = r#"scope="mcp:read", error="x""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
        assert_eq!(parse_www_authenticate_param(h, "error"), Some("x".into()));
    }

    #[test]
    fn param_value_named_like_a_scheme_is_not_a_new_challenge() {
        let h = r#"Bearer error=Bearer, Basic realm="x""#;
        assert_eq!(
            parse_www_authenticate_param(h, "error"),
            Some("Bearer".into())
        );
        assert_eq!(parse_www_authenticate_param(h, "realm"), None);
    }

    #[test]
    fn first_bearer_challenge_with_the_param_wins() {
        let h = r#"Bearer scope="first", Bearer scope="second""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("first".into())
        );
    }

    #[test]
    fn basic_only_header_falls_back_to_its_params() {
        let h = r#"Basic realm="mcp", charset="UTF-8""#;
        assert_eq!(parse_www_authenticate_param(h, "realm"), Some("mcp".into()));
        assert_eq!(
            parse_www_authenticate_param(h, "charset"),
            Some("UTF-8".into())
        );
    }

    #[test]
    fn mixed_case_bearer_scheme_matches() {
        let h = r#"BeArEr scope="mcp:read""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
    }

    #[test]
    fn escaped_backslash_is_unescaped() {
        let h = r#"Bearer scope="a\\b""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("a\\b".into())
        );
    }

    #[test]
    fn duplicate_param_returns_the_first_value() {
        let h = r#"Bearer scope="first", scope="second""#;
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("first".into())
        );
    }

    #[test]
    fn quoted_value_does_not_create_a_challenge() {
        let h = r#"Bearer error="a, Bearer b", scope="x""#;
        assert_eq!(
            parse_www_authenticate_param(h, "error"),
            Some("a, Bearer b".into())
        );
        assert_eq!(parse_www_authenticate_param(h, "scope"), Some("x".into()));
    }

    #[test]
    fn empty_or_scheme_only_header_returns_none() {
        assert_eq!(parse_www_authenticate_param("", "scope"), None);
        assert_eq!(parse_www_authenticate_param("Bearer", "scope"), None);
        assert_eq!(parse_www_authenticate_param(", ,", "scope"), None);
    }

    #[test]
    fn parses_challenges_and_groups_params() {
        let h = r#"Basic realm="legacy", charset="UTF-8", Bearer scope="a b", error="x""#;
        let challenges = parse_auth_challenges(h);

        assert_eq!(challenges.len(), 2);
        assert_eq!(challenges[0].scheme, "Basic");
        assert_eq!(
            challenges[0].params,
            vec![r#"realm="legacy""#, r#"charset="UTF-8""#]
        );
        assert_eq!(challenges[1].scheme, "Bearer");
        assert_eq!(challenges[1].params, vec![r#"scope="a b""#, r#"error="x""#]);
    }

    #[test]
    fn scheme_less_list_is_one_challenge() {
        let challenges = parse_auth_challenges(r#"scope="a", error="b""#);
        assert_eq!(challenges.len(), 1);
        assert_eq!(challenges[0].scheme, "");
        assert_eq!(challenges[0].params, vec![r#"scope="a""#, r#"error="b""#]);
    }

    #[test]
    fn token68_stays_in_its_challenge() {
        let challenges = parse_auth_challenges(r#"Basic dXNlcjpwYXNz==, Bearer scope="x""#);
        assert_eq!(challenges.len(), 2);
        assert_eq!(challenges[0].scheme, "Basic");
        assert_eq!(challenges[0].params, vec!["dXNlcjpwYXNz=="]);
        assert_eq!(challenges[1].scheme, "Bearer");
        assert_eq!(challenges[1].params, vec![r#"scope="x""#]);
    }

    #[test]
    fn quoted_equals_and_comma_are_preserved() {
        let h = r#"Bearer resource_metadata="https://x/?a=b,c=d", scope="mcp:read""#;
        assert_eq!(
            parse_www_authenticate_param(h, "resource_metadata"),
            Some("https://x/?a=b,c=d".into())
        );
        assert_eq!(
            parse_www_authenticate_param(h, "scope"),
            Some("mcp:read".into())
        );
    }

    #[test]
    fn escaped_comma_is_unescaped() {
        let h = r#"Bearer scope="a\,b""#;
        assert_eq!(parse_www_authenticate_param(h, "scope"), Some("a,b".into()));
    }

    #[test]
    fn basic_then_bearer_keeps_quoted_commas() {
        let h =
            r#"Basic realm="legacy", Bearer error_description="The token expired, sign in again""#;
        assert_eq!(
            parse_www_authenticate_param(h, "error_description"),
            Some("The token expired, sign in again".into())
        );
    }

    #[test]
    fn surrounding_whitespace_is_ignored() {
        let h = r#"  Basic realm="x" ,  Bearer scope="y"  "#;
        assert_eq!(parse_www_authenticate_param(h, "scope"), Some("y".into()));
        // The Bearer challenge exists, so Basic's realm must not be returned.
        assert_eq!(parse_www_authenticate_param(h, "realm"), None);
    }
}
