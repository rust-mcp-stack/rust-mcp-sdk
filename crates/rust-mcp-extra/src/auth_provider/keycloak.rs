use super::resolve_audience;
use crate::token_verifier::{
    GenericOauthTokenVerifier, TokenVerifierOptions, VerificationStrategies,
};
use async_trait::async_trait;
use bytes::Bytes;
use http::{header::CONTENT_TYPE, StatusCode};
use http_body_util::{BodyExt, Full};
use rust_mcp_sdk::{
    auth::{
        create_discovery_endpoints, Audience, AuthInfo, AuthMetadataBuilder, AuthProvider,
        AuthenticationError, AuthorizationServerMetadata, OauthEndpoint,
        OauthProtectedResourceMetadata, OauthTokenVerifier,
    },
    error::McpSdkError,
    mcp_http::{
        middleware::CorsMiddleware, GenericBody, GenericBodyExt, McpAppState, McpHttpError,
        McpHttpResult, Middleware,
    },
    mcp_server::join_url,
};
use std::{collections::HashMap, sync::Arc};

static SCOPES_SUPPORTED: &[&str] = &[
    "openid",
    "acr",
    "basic",
    "web-origins",
    "email",
    "mcp:tools",
    "address",
    "profile",
    "phone",
    "roles",
    "microprofile-jwt",
    "service_account",
    "offline_access",
    "organization",
];

/// Configuration options for the Keycloak OAuth provider.
pub struct KeycloakAuthOptions<'a> {
    /// Base URL of the Keycloak server (e.g. `https://keycloak.example.com`)
    pub keycloak_base_url: String,
    /// Public base URL of this MCP server (used for discovery endpoints)
    pub mcp_server_url: String,
    /// Scopes every access token must include.
    /// `None` or an empty list disables enforcement.
    pub required_scopes: Option<Vec<&'a str>>,
    /// Client ID for confidential client (required for token introspection)
    pub client_id: Option<String>,
    /// Client secret for confidential client (required for token introspection)
    pub client_secret: Option<String>,
    /// Optional custom token verifier
    pub token_verifier: Option<Box<dyn OauthTokenVerifier>>,
    /// Human-readable name of the protected resource (optional, shown in discovery)
    pub resource_name: Option<String>,
    /// Documentation URL for this resource (optional)
    pub resource_documentation: Option<String>,
    /// Audience to validate the token's `aud` claim against.
    /// When `None`, the audience defaults to `mcp_server_url` (the resource
    /// identifier), unless `disable_audience_validation` is set.
    pub validate_audience: Option<Audience>,
    /// Disables audience validation entirely. Strongly discouraged: without it a
    /// token issued for another resource can be replayed against this server.
    pub disable_audience_validation: bool,
}

/// Keycloak integration implementing `AuthProvider` for MCP servers.
///
/// This provider makes your MCP server compatible with clients that expect standard
/// OAuth2/OpenID Connect discovery endpoints (authorization server metadata and
/// protected resource metadata) when using Keycloak as the identity provider.
///
/// It supports multiple token verification strategies with the following precedence:
///
/// 1. JWKs-based verification (always enabled) – validates JWT signature, issuer, expiry, etc.
/// 2. Token Introspection (if client_id + client_secret provided) – active validation against Keycloak
/// 3. UserInfo endpoint validation (fallback when `openid` scope is required but no introspection credentials)
///
pub struct KeycloakAuthProvider {
    auth_server_meta: AuthorizationServerMetadata,
    protected_resource_meta: OauthProtectedResourceMetadata,
    endpoint_map: HashMap<String, OauthEndpoint>,
    protected_resource_metadata_url: String,
    token_verifier: Box<dyn OauthTokenVerifier>,
    required_scopes: Vec<String>,
}

impl KeycloakAuthProvider {
    /// Creates a new KeycloakAuthProvider instance.
    ///
    /// This method configures OAuth2/OpenID Connect discovery metadata and selects
    /// the best available token verification strategy:
    ///
    /// ### Verification Strategy Priority & Security Considerations
    ///
    /// | Strategy         | When Used                                      | Security Level | Notes |
    /// |------------------|---------------------------------------------------|----------------|-------|
    /// | JWKs (local)     | Always                                            | High           | Validates signature, `iss`, `exp`, `nbf`, etc. No network call. |
    /// | Introspection    | When `client_id` + `client_secret` are provided   | Highest        | Active validation with Keycloak. Detects revoked/expired tokens immediately. Recommended for production. |
    /// | UserInfo         | Fallback when `openid` scope is required but no introspection credentials | Medium         | Validates token by calling `/userinfo`. Less secure than introspection (some IdPs accept invalid tokens). |
    ///
    /// Warning: If neither introspection nor `openid` scope is configured, only local JWT validation occurs.
    /// This means revoked tokens may still be accepted until they expire.
    ///
    /// Recommendation: Always provide `client_id` and `client_secret` in production for full revocation support.
    ///
    pub fn new(mut options: KeycloakAuthOptions) -> Result<Self, McpSdkError> {
        let (endpoint_map, protected_resource_metadata_url) =
            create_discovery_endpoints(&options.mcp_server_url)?;

        let required_scopes: Vec<String> = options
            .required_scopes
            .take()
            .unwrap_or_default()
            .into_iter()
            .map(str::to_owned)
            .collect();
        let scopes_supported: Vec<String> = if required_scopes.is_empty() {
            SCOPES_SUPPORTED.iter().map(|s| (*s).to_string()).collect()
        } else {
            required_scopes.clone()
        };

        let mut builder = AuthMetadataBuilder::new(&options.mcp_server_url)
            .issuer(&options.keycloak_base_url)
            .authorization_servers(vec![&options.keycloak_base_url])
            .authorization_endpoint("/protocol/openid-connect/auth")
            .introspection_endpoint("/protocol/openid-connect/token/introspect")
            .registration_endpoint("/clients-registrations/openid-connect")
            .token_endpoint("/protocol/openid-connect/token")
            .revocation_endpoint("/protocol/openid-connect/revoke")
            .jwks_uri("/protocol/openid-connect/certs")
            .scopes_supported(scopes_supported);

        let has_openid_scope = required_scopes.iter().any(|scope| scope == "openid");

        if !required_scopes.is_empty() {
            builder = builder.required_scopes(required_scopes.clone())
        }
        if let Some(resource_name) = options.resource_name.as_ref() {
            builder = builder.resource_name(resource_name)
        }
        if let Some(resource_documentation) = options.resource_documentation.as_ref() {
            builder = builder.service_documentation(resource_documentation)
        }

        let (auth_server_meta, protected_resource_meta) = builder.build()?;

        let Some(jwks_uri) = auth_server_meta.jwks_uri.as_ref().map(|s| s.to_string()) else {
            return Err(McpSdkError::Internal {
                description: "jwks_uri is not defined!".to_string(),
            });
        };

        let mut strategies = Vec::with_capacity(2);
        strategies.push(VerificationStrategies::JWKs { jwks_uri });

        if let (Some(client_id), Some(client_secret), Some(introspection_uri)) = (
            options.client_id.take(),
            options.client_secret.take(),
            auth_server_meta.introspection_endpoint.as_ref(),
        ) {
            strategies.push(VerificationStrategies::Introspection {
                introspection_uri: introspection_uri.to_string(),
                client_id,
                client_secret,
                use_basic_auth: true,
                extra_params: Some(vec![("token_type_hint", "access_token")]),
            });
        } else if has_openid_scope {
            let issuer_url =
                auth_server_meta
                    .issuer_url()
                    .map_err(|err| McpSdkError::Internal {
                        description: format!("invalid issuer url :{err}"),
                    })?;
            let userinfo_uri = join_url(&issuer_url, "/protocol/openid-connect/userinfo")
                .map_err(|err| McpSdkError::Internal {
                    description: format!("invalid userinfo url :{err}"),
                })?
                .to_string();

            strategies.push(VerificationStrategies::UserInfo { userinfo_uri })
        } else {
            tracing::warn!("Keycloak token verification is missing both Introspection and UserInfo strategies. Please provide client_id and client_secret, or ensure openid is included as a required scope.")
        };

        let validate_audience = resolve_audience(
            options.disable_audience_validation,
            options.validate_audience.take(),
            &options.mcp_server_url,
        );

        let token_verifier: Box<dyn OauthTokenVerifier> = match options.token_verifier {
            Some(verifier) => verifier,
            None => Box::new(GenericOauthTokenVerifier::new(TokenVerifierOptions {
                strategies,
                validate_audience,
                validate_issuer: Some(options.keycloak_base_url.clone()),
                cache_capacity: None,
            })?),
        };

        Ok(Self {
            endpoint_map,
            protected_resource_metadata_url,
            token_verifier,
            auth_server_meta,
            protected_resource_meta,
            required_scopes,
        })
    }

    /// Helper to build JSON response for authorization server metadata with CORS.
    fn handle_authorization_server_metadata(
        response_str: String,
    ) -> McpHttpResult<http::Response<GenericBody>> {
        let body = Full::new(Bytes::from(response_str))
            .map_err(|err| -> McpHttpError { match err {} })
            .boxed();
        http::Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, "application/json")
            .body(body)
            .map_err(|err| McpHttpError::HttpError(err.to_string()))
    }

    /// Helper to build JSON response for protected resource metadata with permissive CORS.
    fn handle_protected_resource_metadata(
        response_str: String,
    ) -> McpHttpResult<http::Response<GenericBody>> {
        use http_body_util::BodyExt;

        let body = Full::new(Bytes::from(response_str))
            .map_err(|err| -> McpHttpError { match err {} })
            .boxed();
        http::Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, "application/json")
            .body(body)
            .map_err(|err| McpHttpError::HttpError(err.to_string()))
    }
}

#[async_trait]
impl AuthProvider for KeycloakAuthProvider {
    /// Returns the map of supported OAuth discovery endpoints.
    fn auth_endpoints(&self) -> Option<&HashMap<String, OauthEndpoint>> {
        Some(&self.endpoint_map)
    }

    /// Handles incoming requests to OAuth metadata endpoints.
    async fn handle_request(
        &self,
        request: http::Request<&str>,
        state: Arc<McpAppState>,
    ) -> Result<http::Response<GenericBody>, McpHttpError> {
        let Some(endpoint) = self.endpoint_type(&request) else {
            return http::Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(GenericBody::empty())
                .map_err(|err| McpHttpError::HttpError(err.to_string()));
        };

        // return early if method is not allowed
        if let Some(response) = self.validate_allowed_methods(endpoint, request.method()) {
            return Ok(response);
        }

        match endpoint {
            OauthEndpoint::AuthorizationServerMetadata => {
                let json_payload = serde_json::to_string(&self.auth_server_meta)
                    .map_err(|err| McpHttpError::HttpError(err.to_string()))?;
                let cors = &CorsMiddleware::default();
                cors.handle(
                    request,
                    state,
                    Box::new(move |_req, _state| {
                        Box::pin(
                            async move { Self::handle_authorization_server_metadata(json_payload) },
                        )
                    }),
                )
                .await
            }
            OauthEndpoint::ProtectedResourceMetadata => {
                let json_payload = serde_json::to_string(&self.protected_resource_meta)
                    .map_err(|err| McpHttpError::HttpError(err.to_string()))?;

                let cors = &CorsMiddleware::default();
                cors.handle(
                    request,
                    state,
                    Box::new(move |_req, _state| {
                        Box::pin(
                            async move { Self::handle_protected_resource_metadata(json_payload) },
                        )
                    }),
                )
                .await
            }
            _ => Ok(GenericBody::create_404_response()),
        }
    }

    /// Verifies an access token using JWKs and optional UserInfo validation.
    ///
    /// Returns authenticated `AuthInfo` on success.
    async fn verify_token(&self, access_token: String) -> Result<AuthInfo, AuthenticationError> {
        self.token_verifier.verify_token(access_token).await
    }

    /// Returns the full URL to the protected resource metadata document.
    fn protected_resource_metadata_url(&self) -> Option<&str> {
        Some(self.protected_resource_metadata_url.as_str())
    }

    fn required_scopes(&self) -> Option<&Vec<String>> {
        if self.required_scopes.is_empty() {
            None
        } else {
            Some(&self.required_scopes)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(required_scopes: Option<Vec<&str>>) -> KeycloakAuthProvider {
        KeycloakAuthProvider::new(KeycloakAuthOptions {
            keycloak_base_url: "http://localhost:8080/realms/master".to_string(),
            mcp_server_url: "http://127.0.0.1:3000/mcp".to_string(),
            required_scopes,
            client_id: None,
            client_secret: None,
            token_verifier: None,
            resource_name: None,
            resource_documentation: None,
            validate_audience: None,
            disable_audience_validation: false,
        })
        .unwrap()
    }

    fn default_scopes_supported() -> Vec<String> {
        SCOPES_SUPPORTED
            .iter()
            .map(|scope| (*scope).to_string())
            .collect()
    }

    #[test]
    fn enforces_configured_required_scopes() {
        let provider = provider(Some(vec!["mcp:tools", "openid"]));
        let expected = vec!["mcp:tools".to_string(), "openid".to_string()];

        assert_eq!(provider.required_scopes(), Some(&expected));
        assert_eq!(
            provider.protected_resource_meta.scopes_supported,
            Some(expected)
        );
    }

    #[test]
    fn no_required_scopes_when_unset() {
        let provider = provider(None);

        assert!(provider.required_scopes().is_none());
        assert_eq!(
            provider.auth_server_meta.scopes_supported,
            Some(default_scopes_supported())
        );
    }

    #[test]
    fn empty_required_scopes_are_treated_as_unset() {
        let provider = provider(Some(vec![]));

        assert!(provider.required_scopes().is_none());
        assert_eq!(
            provider.auth_server_meta.scopes_supported,
            Some(default_scopes_supported())
        );
    }
}
