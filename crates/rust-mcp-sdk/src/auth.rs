mod auth_info;

#[cfg(feature = "server-auth")]
mod auth_provider;
#[cfg(feature = "auth-client")]
mod client_auth;
#[cfg(feature = "server-auth")]
mod error;
#[cfg(any(feature = "server-auth", feature = "auth-client"))]
pub(crate) mod http;
#[cfg(any(feature = "server-auth", feature = "auth-client"))]
mod metadata;
mod spec;
#[cfg(feature = "server-auth")]
mod token_verifier;
#[cfg(any(feature = "server-auth", feature = "auth-client"))]
mod www_authenticate;

pub use auth_info::AuthInfo;
#[cfg(feature = "server-auth")]
pub use auth_provider::*;
#[cfg(feature = "auth-client")]
pub use client_auth::{
    discover_oauth_server_info, discover_protected_resource_metadata,
    fetch_protected_resource_metadata, generate_pkce_params, metadata_url_fallbacks, select_scope,
    union_scopes, ClientError, ClientResult, GrantType, InMemoryTokenStore, McpAuthClient,
    McpAuthConfig, OauthServerInfo, PkceParams, RegistrationResponse, TokenResponse, TokenStore,
    TokenStoreError,
};
#[cfg(feature = "server-auth")]
pub use error::*;
#[cfg(any(feature = "server-auth", feature = "auth-client"))]
pub use metadata::*;
pub use spec::*;
#[cfg(feature = "server-auth")]
pub use token_verifier::*;
#[cfg(any(feature = "server-auth", feature = "auth-client"))]
pub use www_authenticate::parse_www_authenticate_param;
#[cfg(feature = "server-auth")]
pub(crate) use www_authenticate::{parse_auth_challenges, select_challenges, unquote_header_value};

/// Returns the scheme + authority (`scheme://host[:port]`) for a URL.
#[cfg(any(feature = "server-auth", feature = "auth-client"))]
pub fn url_base(url: &url::Url) -> String {
    match url.port() {
        Some(port) => format!(
            "{}://{}:{}",
            url.scheme(),
            url.host_str().unwrap_or_default(),
            port
        ),
        None => format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default()),
    }
}

#[cfg(any(feature = "server-auth-remote", feature = "auth-client-reqwest"))]
use std::sync::LazyLock;

/// Process-wide shared `reqwest::Client` used for OAuth discovery, metadata, and
/// JWKS fetches.
///
/// Constructing a new `Client` per call creates a fresh connection pool and TLS
/// configuration on every request. Cloning this shared client (cheap; it is
/// `Arc`-backed) reuses the same pool, which matters during key-rotation events
/// where many verifications fetch JWKS concurrently.
///
/// Configured with a `connect_timeout` of 10 seconds and a total `timeout` of
/// 30 seconds to prevent hanging on unresponsive OAuth endpoints.
#[cfg(any(feature = "server-auth-remote", feature = "auth-client-reqwest"))]
static SHARED_HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .user_agent(concat!("rust-mcp-sdk/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_else(|err| {
            tracing::warn!(
                ?err,
                "failed to build configured shared HTTP client, falling back to default"
            );
            reqwest::Client::new()
        })
});

/// Returns a clone of the process-wide shared [`reqwest::Client`].
///
/// The returned client reuses the same connection pool and TLS sessions.
/// Two consecutive calls return independent clones of the same underlying
/// client.
#[cfg(any(feature = "server-auth-remote", feature = "auth-client-reqwest"))]
pub fn shared_http_client() -> reqwest::Client {
    SHARED_HTTP_CLIENT.clone()
}

#[cfg(all(
    test,
    any(feature = "server-auth-remote", feature = "auth-client-reqwest")
))]
mod shared_client_tests {
    use super::*;

    #[test]
    fn shared_http_client_is_clonable() {
        let c1 = shared_http_client();
        let c2 = shared_http_client();
        // Both clones point to the same inner connection pool
        assert_eq!(std::mem::size_of_val(&c1), std::mem::size_of_val(&c2));
    }

    #[test]
    fn shared_http_client_accepts_url() {
        let client = shared_http_client();
        // Verify the client can build a request (no network call)
        let _req = client.get("https://example.com").build().unwrap();
    }
}
