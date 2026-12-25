use crate::auth::Audience;
#[cfg(feature = "server-auth")]
use crate::auth::{AuthClaims, AuthenticationError, IntrospectionResponse};
#[cfg(feature = "server-auth")]
use crate::utils::unix_timestamp_to_systemtime;
#[cfg(feature = "server-auth")]
use jsonwebtoken::TokenData;
use serde::{Deserialize, Serialize};
use serde_json::Map;
use std::time::SystemTime;

/// Information about a validated access token, provided to request handlers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthInfo {
    /// Contains a unique id for jwt
    /// use jti claim if available, otherwise use token or a reliable hash of token
    pub token_unique_id: String,

    /// The client ID associated with this token.
    #[serde(skip_serializing_if = "std::option::Option::is_none")]
    pub client_id: Option<String>,

    /// Optional user identifier for the token
    #[serde(skip_serializing_if = "std::option::Option::is_none")]
    pub user_id: Option<String>,

    /// Scopes associated with this token.
    ///
    /// `None` (no `scope` claim) and an empty list both grant no scopes.
    #[serde(skip_serializing_if = "std::option::Option::is_none")]
    pub scopes: Option<Vec<String>>,

    /// When the token expires (in seconds since epoch).
    /// This field is optional, as the token may not have an expiration time.
    #[serde(skip_serializing_if = "std::option::Option::is_none")]
    pub expires_at: Option<SystemTime>,

    /// The RFC 8707 resource server identifier for which this token is valid.
    /// If set, this MUST match the MCP server's resource identifier (minus hash fragment).
    #[serde(skip_serializing_if = "std::option::Option::is_none")]
    pub audience: Option<Audience>,

    /// Additional data associated with the token.
    /// This field can be used to attach any extra data to the auth info.
    #[serde(flatten, skip_serializing_if = "std::option::Option::is_none")]
    pub extra: Option<Map<String, serde_json::Value>>,
}

impl AuthInfo {
    /// Returns the granted scopes, or an empty slice when the token has no
    /// `scope` claim.
    pub fn granted_scopes(&self) -> &[String] {
        self.scopes.as_deref().unwrap_or_default()
    }

    /// Returns `true` if every scope in `required` is granted. An empty list is
    /// trivially satisfied.
    pub fn has_all_scopes<S: AsRef<str>>(&self, required: &[S]) -> bool {
        let granted = self.granted_scopes();
        required.iter().all(|scope| {
            granted
                .iter()
                .any(|granted_scope| granted_scope == scope.as_ref())
        })
    }
}

#[cfg(feature = "server-auth")]
fn parse_scopes(raw: Option<String>) -> Option<Vec<String>> {
    raw.map(|scopes| scopes.split_whitespace().map(str::to_owned).collect())
}

#[cfg(feature = "server-auth")]
impl AuthInfo {
    pub fn from_token_data(
        token: String,
        token_data: TokenData<AuthClaims>,
        extra: Option<Map<String, serde_json::Value>>,
    ) -> Result<Self, AuthenticationError> {
        let client_id = token_data.claims.authorized_party.or(token_data
            .claims
            .client_id
            .or(token_data.claims.application_id));

        let scopes = parse_scopes(token_data.claims.scope);

        let expires_at = token_data
            .claims
            .expiration
            .map(|v| unix_timestamp_to_systemtime(v as u64));

        let token_unique_id = token_data.claims.jwt_id.unwrap_or(token);

        Ok(AuthInfo {
            token_unique_id,
            client_id,
            scopes,
            user_id: token_data.claims.subject,
            expires_at,
            audience: token_data.claims.audience,
            extra,
        })
    }

    pub fn from_introspection_response(
        token: String,
        data: IntrospectionResponse,
        extra: Option<Map<String, serde_json::Value>>,
    ) -> Result<Self, AuthenticationError> {
        let scopes = parse_scopes(data.scope);

        let expires_at = data
            .expiration
            .map(|v| unix_timestamp_to_systemtime(v as u64));

        let token_unique_id = data.jwt_id.unwrap_or(token);

        Ok(AuthInfo {
            token_unique_id,
            client_id: data.client_id,
            user_id: data.subject,
            scopes,
            expires_at,
            audience: data.audience,
            extra,
        })
    }
}

#[cfg(all(test, feature = "server-auth"))]
mod tests {
    use super::*;
    use jsonwebtoken::TokenData;
    use serde_json::json;

    fn token_data(claims: serde_json::Value) -> TokenData<AuthClaims> {
        TokenData {
            header: jsonwebtoken::Header::default(),
            claims: serde_json::from_value(claims).unwrap(),
        }
    }

    fn token_info(claims: serde_json::Value) -> AuthInfo {
        AuthInfo::from_token_data("token".to_string(), token_data(claims), None).unwrap()
    }

    #[test]
    fn missing_scope_claim_grants_no_scopes() {
        let info = token_info(json!({}));
        assert_eq!(info.scopes, None);
        assert!(info.granted_scopes().is_empty());
        assert!(!info.has_all_scopes(&["read".to_string()]));
    }

    #[test]
    fn scope_claim_is_split_on_arbitrary_whitespace() {
        let info = token_info(json!({ "scope": "  read   write\tadmin " }));
        assert_eq!(
            info.scopes,
            Some(vec![
                "read".to_string(),
                "write".to_string(),
                "admin".to_string()
            ])
        );
    }

    #[test]
    fn empty_scope_claim_grants_no_scopes() {
        for scope in ["", "   "] {
            let info = token_info(json!({ "scope": scope }));
            assert_eq!(info.scopes, Some(vec![]));
            assert!(info.granted_scopes().is_empty());
        }
    }

    #[test]
    fn introspection_without_scope_grants_no_scopes() {
        let data: IntrospectionResponse =
            serde_json::from_value(json!({ "active": true })).unwrap();
        let info = AuthInfo::from_introspection_response("token".to_string(), data, None).unwrap();
        assert_eq!(info.scopes, None);
        assert!(info.granted_scopes().is_empty());
        assert!(!info.has_all_scopes(&["read".to_string()]));
    }

    #[test]
    fn introspection_scope_is_normalized() {
        let data: IntrospectionResponse =
            serde_json::from_value(json!({ "active": true, "scope": " read  write " })).unwrap();
        let info = AuthInfo::from_introspection_response("token".to_string(), data, None).unwrap();
        assert_eq!(
            info.scopes,
            Some(vec!["read".to_string(), "write".to_string()])
        );
    }

    #[test]
    fn has_all_scopes_requires_every_scope() {
        let info = token_info(json!({ "scope": "read write" }));
        assert!(info.has_all_scopes(&["read".to_string()]));
        assert!(info.has_all_scopes(&["read".to_string(), "write".to_string()]));
        assert!(!info.has_all_scopes(&["read".to_string(), "admin".to_string()]));
    }

    #[test]
    fn has_all_scopes_is_order_independent() {
        let info = token_info(json!({ "scope": "read write" }));
        assert!(info.has_all_scopes(&["write".to_string(), "read".to_string()]));
    }

    #[test]
    fn has_all_scopes_ignores_duplicate_requirements() {
        let info = token_info(json!({ "scope": "read" }));
        assert!(info.has_all_scopes(&["read".to_string(), "read".to_string()]));
    }

    #[test]
    fn has_all_scopes_satisfies_empty_requirement() {
        let info = token_info(json!({}));
        assert!(info.has_all_scopes::<String>(&[]));
    }

    #[test]
    fn array_scope_claim_is_rejected() {
        let claims: Result<AuthClaims, _> = serde_json::from_value(json!({ "scope": ["read"] }));
        assert!(claims.is_err());
    }
}
