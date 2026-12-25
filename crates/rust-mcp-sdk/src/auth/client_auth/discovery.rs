//! OAuth discovery helpers — RFC 9728 (Protected Resource Metadata) +
//! RFC 8414 (Authorization Server Metadata) + OpenID Connect Discovery 1.0.
//!
//! These functions implement the auth-server resolution algorithm used by
//! [`McpAuthClient`](super::McpAuthClient) but are also exported so end users
//! can reproduce the same discovery chain in custom flows.

use crate::auth::{AuthorizationServerMetadata, OauthProtectedResourceMetadata};
use rust_mcp_transport::{HttpClient, HttpRequest};

/// Result of a full [`discover_oauth_server_info`] call.
///
/// Mirrors the TypeScript SDK's `discoverOAuthServerInfo` return shape and is
/// the recommended entry point for clients that have an MCP server URL and
/// want to find both the authorization server and its metadata in one step.
#[derive(Debug, Clone)]
pub struct OauthServerInfo {
    /// Authorization server base URL discovered from PRM, or the MCP server
    /// URL when RFC 9728 isn't supported.
    pub authorization_server_url: String,

    /// Parsed authorization server metadata (RFC 8414 / OIDC Discovery).
    pub authorization_server_metadata: AuthorizationServerMetadata,

    /// Parsed Protected Resource Metadata when RFC 9728 is supported.
    /// `None` when the server does not advertise PRM.
    pub resource_metadata: Option<OauthProtectedResourceMetadata>,
}

/// Try to fetch RFC 8414 / OpenID Connect authorization server metadata from
/// a single URL. Returns `None` on network, HTTP, or JSON errors.
pub(crate) async fn try_fetch_metadata(
    http_client: &dyn HttpClient,
    url: &str,
) -> Option<AuthorizationServerMetadata> {
    let resp = http_client.send(HttpRequest::get(url)).await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.collect_bytes().await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Fetch RFC 9728 Protected Resource Metadata from a URL.
///
/// Returns `Some(metadata)` only when the URL returns a 2xx response that
/// parses successfully; otherwise `None` (network errors, 4xx/5xx, malformed
/// JSON, etc.).
pub async fn fetch_protected_resource_metadata(
    http_client: &dyn HttpClient,
    prm_url: &str,
) -> Option<OauthProtectedResourceMetadata> {
    let resp = http_client.send(HttpRequest::get(prm_url)).await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.collect_bytes().await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Resolve the Protected Resource Metadata for an MCP server using the
/// discovery algorithm from
/// [RFC 9728](https://datatracker.ietf.org/doc/html/rfc9728) and the
/// [MCP authorization spec](https://modelcontextprotocol.io/specification/2025-11-25/basic/authorization).
///
/// Probes the following URLs in order, returning the first PRM found:
/// 1. `explicit_prm_url` (typically the `resource_metadata` parameter from a
///    server's `WWW-Authenticate: Bearer …` challenge)
/// 2. Path-based well-known: `{scheme}://{host}/.well-known/oauth-protected-resource{path}`
/// 3. Root well-known: `{scheme}://{host}/.well-known/oauth-protected-resource`
///
/// Returns `None` if no PRM is discoverable. Use [`discover_oauth_server_info`]
/// for a higher-level call that also fetches the authorization server metadata.
pub async fn discover_protected_resource_metadata(
    http_client: &dyn HttpClient,
    mcp_server_url: &str,
    explicit_prm_url: Option<&str>,
) -> Option<OauthProtectedResourceMetadata> {
    for candidate in prm_url_candidates(mcp_server_url, explicit_prm_url) {
        if let Some(prm) = fetch_protected_resource_metadata(http_client, &candidate).await {
            return Some(prm);
        }
    }
    None
}

/// One-call discovery of the authorization server for an MCP resource.
///
/// Combines [`discover_protected_resource_metadata`] (RFC 9728) with the
/// authorization server metadata lookup (RFC 8414 / OIDC Discovery), trying
/// each `authorization_servers` entry from the PRM and each fallback URL
/// computed by [`metadata_url_fallbacks`]. Falls back to treating the MCP
/// server itself as the authorization server when RFC 9728 isn't supported.
///
/// This mirrors `discoverOAuthServerInfo` in the official TypeScript SDK.
pub async fn discover_oauth_server_info(
    http_client: &dyn HttpClient,
    mcp_server_url: &str,
    explicit_prm_url: Option<&str>,
) -> Option<OauthServerInfo> {
    // Phase 1: RFC 9728 PRM
    let resource_metadata =
        discover_protected_resource_metadata(http_client, mcp_server_url, explicit_prm_url).await;

    // RFC 9728 / RFC 8707: the PRM's `resource` MUST identify the server the
    // client connected to; reject the whole discovery on mismatch.
    let resource_metadata =
        resource_metadata.filter(|prm| prm_resource_matches(prm, mcp_server_url));

    if let Some(prm) = resource_metadata.as_ref() {
        for auth_server in &prm.authorization_servers {
            let auth_url = auth_server.as_str().trim_end_matches('/').to_string();
            for url in metadata_url_fallbacks(&auth_url) {
                if let Some(meta) = try_fetch_metadata(http_client, &url).await {
                    // SEP-2468 / RFC 8414 §3.3: discard metadata whose `issuer`
                    // does not match the authorization server URL.
                    if !metadata_issuer_matches(&meta, &auth_url) {
                        continue;
                    }
                    return Some(OauthServerInfo {
                        authorization_server_url: auth_url,
                        authorization_server_metadata: meta,
                        resource_metadata: resource_metadata.clone(),
                    });
                }
            }
        }
    }

    // Phase 2: fallback — treat the MCP server itself as the auth server
    for url in metadata_url_fallbacks(mcp_server_url) {
        if let Some(meta) = try_fetch_metadata(http_client, &url).await {
            if !metadata_issuer_matches(&meta, mcp_server_url) {
                continue;
            }
            return Some(OauthServerInfo {
                authorization_server_url: mcp_server_url.trim_end_matches('/').to_string(),
                authorization_server_metadata: meta,
                resource_metadata,
            });
        }
    }

    None
}

/// Build the list of candidate PRM URLs to probe for an MCP server.
///
/// Order:
/// 1. `explicit_prm_url` when present (e.g. from `WWW-Authenticate`'s
///    `resource_metadata` parameter)
/// 2. Path-based well-known location: `/.well-known/oauth-protected-resource{path}`
/// 3. Root well-known location: `/.well-known/oauth-protected-resource`
fn prm_url_candidates(mcp_server_url: &str, explicit_prm_url: Option<&str>) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(url) = explicit_prm_url {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            urls.push(trimmed.to_string());
        }
    }
    if let Ok(parsed) = url::Url::parse(mcp_server_url) {
        let origin = format!("{}://{}", parsed.scheme(), parsed.authority());
        let path = parsed.path().trim_end_matches('/');
        if !path.is_empty() && path != "/" {
            urls.push(format!(
                "{}/.well-known/oauth-protected-resource{}",
                origin, path
            ));
        }
        urls.push(format!("{}/.well-known/oauth-protected-resource", origin));
    }
    urls
}

/// Generate fallback metadata URLs for an authorization server URL following
/// the MCP discovery patterns (RFC 8414 + OpenID Connect Discovery 1.0).
///
/// For a URL with a non-root path (e.g. `https://example.com/tenant1`):
/// 1. `https://example.com/.well-known/oauth-authorization-server/tenant1` (RFC 8414, prepend)
/// 2. `https://example.com/.well-known/openid-configuration/tenant1` (OIDC, prepend)
/// 3. `https://example.com/tenant1/.well-known/openid-configuration` (OIDC Discovery 1.0, append)
///
/// For a URL with root path (e.g. `https://example.com`):
/// 1. `https://example.com/.well-known/oauth-authorization-server`/// 2. `https://example.com/.well-known/openid-configuration`
pub fn metadata_url_fallbacks(server_url: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let Ok(parsed) = url::Url::parse(server_url) else {
        // Fallback: append well-known
        let trimmed = server_url.trim_end_matches('/');
        urls.push(format!(
            "{}/.well-known/oauth-authorization-server",
            trimmed
        ));
        return urls;
    };

    let origin = format!("{}://{}", parsed.scheme(), parsed.authority());
    let path = parsed.path().trim_end_matches('/');
    let has_path = !path.is_empty() && path != "/";

    if has_path {
        // Prepend-style: /.well-known/{type}{path}
        urls.push(format!(
            "{}/.well-known/oauth-authorization-server{}",
            origin, path
        ));
        urls.push(format!(
            "{}/.well-known/openid-configuration{}",
            origin, path
        ));
        // Append-style (OIDC Discovery 1.0): {path}/.well-known/openid-configuration
        urls.push(format!(
            "{}{}/.well-known/openid-configuration",
            origin, path
        ));
        // Root well-known paths (auth server may serve metadata at root
        // regardless of the discovery-trigger URL's path component).
        urls.push(format!("{}/.well-known/oauth-authorization-server", origin));
        urls.push(format!("{}/.well-known/openid-configuration", origin));
    } else {
        // Root path
        urls.push(format!("{}/.well-known/oauth-authorization-server", origin));
        urls.push(format!("{}/.well-known/openid-configuration", origin));
    }

    urls
}

/// Derive the issuer value that a metadata document fetched from a well-known
/// URL is expected to declare (RFC 8414 §3.3 / OpenID Connect Discovery 1.0
/// §4.3): the issuer is the authorization server URL the well-known path was
/// constructed from — origin plus path, with any trailing slash removed.
///
/// MCP clients MUST discard metadata whose `issuer` does not match this value
/// (SEP-2468, `metadata-issuer-mismatch`): a mismatch indicates the document
/// was not served by the authorization server it claims to describe.
pub fn expected_issuer_for_base_url(server_url: &str) -> Option<String> {
    let parsed = url::Url::parse(server_url).ok()?;
    let origin = format!("{}://{}", parsed.scheme(), parsed.authority());
    let path = parsed.path().trim_end_matches('/');
    if path.is_empty() || path == "/" {
        Some(origin)
    } else {
        Some(format!("{origin}{path}"))
    }
}

/// Validate a fetched metadata document against the authorization server URL
/// whose well-known endpoint produced it. Returns `true` when the document's
/// `issuer` matches the expected issuer exactly (simple string comparison).
pub fn metadata_issuer_matches(metadata: &AuthorizationServerMetadata, server_url: &str) -> bool {
    match expected_issuer_for_base_url(server_url) {
        Some(expected) => metadata.issuer == expected,
        None => false,
    }
}

/// Validate that a Protected Resource Metadata document's `resource` matches
/// the MCP server URL the client is accessing (RFC 9728 / RFC 8707).
///
/// MCP clients MUST reject authorization when the PRM `resource` does not
/// identify the server they connected to — a mismatch indicates a confused-
/// deputy attempt (`auth/resource-mismatch`).
///
/// The resource identifies the protected resource as a whole, so it may be
/// the server URL itself or an ancestor of it at a path-segment boundary
/// (e.g. `https://host` covers `https://host/mcp`). Anything else — a
/// different origin, scheme, or an unrelated path — is rejected.
pub fn prm_resource_matches(
    resource_metadata: &OauthProtectedResourceMetadata,
    mcp_server_url: &str,
) -> bool {
    let Ok(server) = url::Url::parse(mcp_server_url) else {
        return false;
    };
    let resource = &resource_metadata.resource;

    if resource.scheme() != server.scheme()
        || resource.host_str() != server.host_str()
        || resource.port_or_known_default() != server.port_or_known_default()
    {
        return false;
    }

    // If the resource has a query, the server URL must have the same one.
    if resource.query().is_some() && resource.query() != server.query() {
        return false;
    }

    let resource_path = resource.path().trim_end_matches('/');
    let server_path = server.path().trim_end_matches('/');
    server_path == resource_path
        || (server_path.len() > resource_path.len()
            && server_path.starts_with(resource_path)
            && server_path.as_bytes().get(resource_path.len()) == Some(&b'/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_path_based_prepend_style() {
        // RFC 8414 prepend-style for path-based authorization server URLs.
        // The root well-known paths are appended after the path-specific ones.
        let urls = metadata_url_fallbacks("https://example.com/tenant1");
        assert_eq!(
            urls[0],
            "https://example.com/.well-known/oauth-authorization-server/tenant1"
        );
        assert_eq!(
            urls[1],
            "https://example.com/.well-known/openid-configuration/tenant1"
        );
        assert_eq!(
            urls[2],
            "https://example.com/tenant1/.well-known/openid-configuration"
        );
        assert_eq!(
            urls[3],
            "https://example.com/.well-known/oauth-authorization-server"
        );
        assert_eq!(
            urls[4],
            "https://example.com/.well-known/openid-configuration"
        );
        assert_eq!(urls.len(), 5);
    }

    #[test]
    fn fallback_path_based_trailing_slash() {
        let urls = metadata_url_fallbacks("https://example.com/tenant1/");
        assert_eq!(
            urls[0],
            "https://example.com/.well-known/oauth-authorization-server/tenant1"
        );
        assert_eq!(urls.len(), 5);
    }

    #[test]
    fn fallback_root_path() {
        let urls = metadata_url_fallbacks("https://example.com");
        assert_eq!(
            urls[0],
            "https://example.com/.well-known/oauth-authorization-server"
        );
        assert_eq!(
            urls[1],
            "https://example.com/.well-known/openid-configuration"
        );
        assert_eq!(urls.len(), 2);
    }

    #[test]
    fn fallback_root_path_with_slash() {
        let urls = metadata_url_fallbacks("https://example.com/");
        assert_eq!(
            urls[0],
            "https://example.com/.well-known/oauth-authorization-server"
        );
    }

    #[test]
    fn prm_candidates_explicit_first() {
        let cands = prm_url_candidates("https://x.example/mcp", Some("https://a.b/c"));
        assert_eq!(cands[0], "https://a.b/c");
        assert_eq!(
            cands[1],
            "https://x.example/.well-known/oauth-protected-resource/mcp"
        );
        assert_eq!(
            cands[2],
            "https://x.example/.well-known/oauth-protected-resource"
        );
    }

    #[test]
    fn prm_candidates_skips_empty_explicit() {
        let cands = prm_url_candidates("https://x.example/mcp", Some(""));
        assert_eq!(
            cands[0],
            "https://x.example/.well-known/oauth-protected-resource/mcp"
        );
        assert_eq!(
            cands[1],
            "https://x.example/.well-known/oauth-protected-resource"
        );
    }

    #[test]
    fn prm_candidates_root_url() {
        let cands = prm_url_candidates("https://x.example", None);
        assert_eq!(cands.len(), 1);
        assert_eq!(
            cands[0],
            "https://x.example/.well-known/oauth-protected-resource"
        );
    }

    fn prm(resource: &str) -> OauthProtectedResourceMetadata {
        OauthProtectedResourceMetadata::new(resource, vec!["https://auth.example.com"], None)
            .unwrap()
    }

    #[test]
    fn prm_resource_matches_exact_and_ancestor_paths() {
        assert!(prm_resource_matches(
            &prm("https://example.com/mcp"),
            "https://example.com/mcp"
        ));
        assert!(prm_resource_matches(
            &prm("https://example.com/mcp"),
            "https://example.com/mcp/child"
        ));
        assert!(prm_resource_matches(
            &prm("https://example.com"),
            "https://example.com/mcp"
        ));
        assert!(!prm_resource_matches(
            &prm("https://example.com/mcp"),
            "https://example.com/mcp2"
        ));
    }

    #[test]
    fn prm_resource_matches_normalizes_url_components() {
        assert!(prm_resource_matches(
            &prm("https://EXAMPLE.com/mcp/"),
            "https://example.com:443/mcp"
        ));
        assert!(!prm_resource_matches(
            &prm("https://example.com/mcp"),
            "http://example.com/mcp"
        ));
        assert!(!prm_resource_matches(
            &prm("https://example.com/mcp"),
            "https://example.com/other"
        ));
    }

    #[test]
    fn prm_resource_matches_with_query() {
        assert!(prm_resource_matches(
            &prm("https://example.com/mcp"),
            "https://example.com/mcp?tenant=1"
        ));
        assert!(prm_resource_matches(
            &prm("https://example.com"),
            "https://example.com?tenant=1"
        ));
        assert!(prm_resource_matches(
            &prm("https://example.com/mcp?tenant=1"),
            "https://example.com/mcp?tenant=1"
        ));
        assert!(!prm_resource_matches(
            &prm("https://example.com/mcp?tenant=1"),
            "https://example.com/mcp?tenant=2"
        ));
        assert!(!prm_resource_matches(
            &prm("https://example.com/mcp?tenant=1"),
            "https://example.com/mcp"
        ));
    }
}
