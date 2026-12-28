//! Optional JWT/JWKS bearer-token verification for Workers using Web Crypto.
//!
//! Enable the `jwt` feature to verify asymmetric JWTs against a JWKS endpoint
//! without pulling native crypto or HTTP crates into the wasm graph. The
//! verifier fetches and caches the JWKS with `worker::Fetch`, pins verification
//! to an explicit asymmetric-algorithm allowlist, requires `kid`-based key
//! selection, validates claims, and builds [`AuthInfo`] for
//! `McpWorker::handle*_with_auth_hook`.
//!
//! ```ignore
//! use rust_mcp_cloudflare::jwt::{JwtVerifier, JwtVerifierConfig};
//! use rust_mcp_sdk::schema::schema_utils::SdkError;
//!
//! let verifier = JwtVerifier::new(JwtVerifierConfig::new(
//!     "https://auth.example.com/.well-known/jwks.json",
//!     "https://auth.example.com",
//!     ["https://mcp.example.com/mcp"],
//! ))?;
//!
//! let response = worker
//!     .handle_streaming_with_auth_hook(req, &env, handler, async |headers, _env| {
//!         verifier
//!             .authenticate(headers)
//!             .await
//!             .map(Some)
//!             .map_err(SdkError::from)
//!     })
//!     .await;
//! ```

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use http::header::{HeaderMap, AUTHORIZATION};
use rust_mcp_sdk::auth::{Audience, AuthInfo};
use rust_mcp_sdk::schema::schema_utils::SdkError;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
#[cfg(target_arch = "wasm32")]
use std::cell::RefCell;
#[cfg(target_arch = "wasm32")]
use std::collections::HashMap;
#[cfg(any(target_arch = "wasm32", test))]
use std::collections::HashSet;
use std::fmt;
#[cfg(target_arch = "wasm32")]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use web_time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_TOKEN_LEN: usize = 8 * 1024;
const DEFAULT_LEEWAY_SECS: u64 = 60;
const DEFAULT_JWKS_MAX_AGE_SECS: u64 = 300;
const DEFAULT_JWKS_MIN_REFRESH_INTERVAL_SECS: u64 = 15;
#[cfg(any(target_arch = "wasm32", test))]
const MAX_JWKS_BODY_SIZE: usize = 256 * 1024;

#[cfg(target_arch = "wasm32")]
static NEXT_CACHE_ID: AtomicU64 = AtomicU64::new(1);

#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
struct KeyCacheCtx<'a> {
    cache: &'a Arc<Mutex<JwksCache>>,
    id: u64,
    generation: u64,
}

#[cfg(target_arch = "wasm32")]
struct ImportedKeyBucket {
    generation: u64,
    keys: Vec<(String, JwtAlgorithm, web_sys::CryptoKey)>,
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    // Store imported CryptoKey handles off-struct so JwtVerifier remains Send + Sync
    // for OnceLock statics without unsafe impls.
    static IMPORTED_KEYS: RefCell<HashMap<u64, ImportedKeyBucket>> =
        RefCell::new(HashMap::new());
}

/// Asymmetric JWT signature algorithms supported by [`JwtVerifier`].
///
/// Symmetric (`HS*`) and unsecured (`none`) algorithms are intentionally absent:
/// accepting `HS*` against a public JWKS enables algorithm-confusion attacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JwtAlgorithm {
    Rs256,
    Rs384,
    Rs512,
    Ps256,
    Ps384,
    Ps512,
    Es256,
    Es384,
    EdDsa,
}

impl JwtAlgorithm {
    /// Default algorithm allowlist for [`JwtVerifierConfig::new`].
    pub const DEFAULT_ALLOWED: [JwtAlgorithm; 9] = [
        JwtAlgorithm::Rs256,
        JwtAlgorithm::Rs384,
        JwtAlgorithm::Rs512,
        JwtAlgorithm::Ps256,
        JwtAlgorithm::Ps384,
        JwtAlgorithm::Ps512,
        JwtAlgorithm::Es256,
        JwtAlgorithm::Es384,
        JwtAlgorithm::EdDsa,
    ];

    /// Returns the JOSE `alg` value for this algorithm.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rs256 => "RS256",
            Self::Rs384 => "RS384",
            Self::Rs512 => "RS512",
            Self::Ps256 => "PS256",
            Self::Ps384 => "PS384",
            Self::Ps512 => "PS512",
            Self::Es256 => "ES256",
            Self::Es384 => "ES384",
            Self::EdDsa => "EdDSA",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "RS256" => Some(Self::Rs256),
            "RS384" => Some(Self::Rs384),
            "RS512" => Some(Self::Rs512),
            "PS256" => Some(Self::Ps256),
            "PS384" => Some(Self::Ps384),
            "PS512" => Some(Self::Ps512),
            "ES256" => Some(Self::Es256),
            "ES384" => Some(Self::Es384),
            "EdDSA" => Some(Self::EdDsa),
            _ => None,
        }
    }
}

/// Configuration for [`JwtVerifier`].
#[derive(Debug, Clone)]
pub struct JwtVerifierConfig {
    /// HTTPS URL of the JWKS document.
    pub jwks_url: String,
    /// Exact `iss` claim value accepted from tokens.
    pub issuer: String,
    /// Accepted `aud` values; a token must contain at least one of them.
    pub audiences: Vec<String>,
    /// Allowed JOSE `alg` values. Defaults to [`JwtAlgorithm::DEFAULT_ALLOWED`].
    pub allowed_algorithms: Vec<JwtAlgorithm>,
    /// Clock-skew leeway in seconds for `exp` and `nbf`. Defaults to 60.
    pub leeway_secs: u64,
    /// Maximum age of a cached JWKS in seconds. Defaults to 300.
    pub jwks_max_age_secs: u64,
    /// Minimum seconds between JWKS refresh attempts to throttle unknown-`kid`
    /// bursts and flapping IdPs. Set to `0` to disable cooldown. Defaults to 15.
    pub jwks_min_refresh_interval_secs: u64,
}

impl JwtVerifierConfig {
    /// Creates a config with an HTTPS JWKS URL, exact issuer, accepted audiences,
    /// the default asymmetric algorithm allowlist, 60 seconds of leeway, a
    /// 5 minute JWKS cache, and a 15 second refresh cooldown.
    pub fn new(
        jwks_url: impl Into<String>,
        issuer: impl Into<String>,
        audiences: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            jwks_url: jwks_url.into(),
            issuer: issuer.into(),
            audiences: audiences.into_iter().map(Into::into).collect(),
            allowed_algorithms: JwtAlgorithm::DEFAULT_ALLOWED.to_vec(),
            leeway_secs: DEFAULT_LEEWAY_SECS,
            jwks_max_age_secs: DEFAULT_JWKS_MAX_AGE_SECS,
            jwks_min_refresh_interval_secs: DEFAULT_JWKS_MIN_REFRESH_INTERVAL_SECS,
        }
    }
}

/// JWT verification failures.
///
/// `Display` messages are safe to log; the conversion to [`SdkError`] uses a
/// short generic message so token or configuration details are not reflected to
/// clients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JwtError {
    /// Invalid verifier configuration.
    InvalidConfig(String),
    /// No `Authorization: Bearer <token>` header was present.
    MissingBearerToken,
    /// The `Authorization` header was malformed or duplicated.
    InvalidAuthorizationHeader,
    /// The token structure or encoding was malformed.
    InvalidToken(&'static str),
    /// The token's `alg` is not a supported asymmetric algorithm.
    UnsupportedAlgorithm,
    /// The token's `alg` is not in the configured allowlist.
    AlgorithmNotAllowed,
    /// The token uses a critical or unsupported extension header.
    UnsupportedCriticalHeader,
    /// The token header has no `kid`.
    MissingKeyId,
    /// No compatible key with a matching `kid` was found in the JWKS.
    KeyNotFound,
    /// A required or optional claim had an invalid type or value.
    InvalidClaims(&'static str),
    /// The token is expired.
    TokenExpired,
    /// The token is not valid before its `nbf` claim.
    TokenNotYetValid,
    /// The token's `iss` claim did not match the configured issuer.
    IssuerMismatch,
    /// The token's `aud` claim did not include a configured audience.
    AudienceMismatch,
    /// Fetching the JWKS failed.
    JwksFetchFailed,
    /// The JWKS document or key was invalid.
    JwksInvalid,
    /// Web Crypto reported an invalid signature.
    InvalidSignature,
    /// Web Crypto is not available in this runtime.
    WebCryptoUnavailable,
    /// Web Crypto rejected the import or verification operation.
    WebCryptoError,
    /// Signature verification was attempted outside a wasm32 runtime.
    UnsupportedRuntime,
}

impl JwtError {
    fn client_message(&self) -> &'static str {
        match self {
            Self::MissingBearerToken | Self::InvalidAuthorizationHeader => {
                "missing or invalid bearer token"
            }
            Self::TokenExpired => "token expired",
            Self::InvalidConfig(_) => "authentication is misconfigured",
            Self::JwksFetchFailed
            | Self::WebCryptoUnavailable
            | Self::WebCryptoError
            | Self::UnsupportedRuntime => "unable to verify token",
            _ => "invalid token",
        }
    }
}

impl fmt::Display for JwtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(reason) => {
                write!(f, "invalid JWT verifier configuration: {reason}")
            }
            Self::MissingBearerToken => write!(f, "missing bearer token"),
            Self::InvalidAuthorizationHeader => write!(f, "invalid Authorization header"),
            Self::InvalidToken(reason) => write!(f, "invalid token: {reason}"),
            Self::UnsupportedAlgorithm => write!(f, "unsupported JWT algorithm"),
            Self::AlgorithmNotAllowed => write!(f, "JWT algorithm is not allowed"),
            Self::UnsupportedCriticalHeader => write!(f, "unsupported critical JWT header"),
            Self::MissingKeyId => write!(f, "missing kid in JWT header"),
            Self::KeyNotFound => write!(f, "no matching signing key in JWKS"),
            Self::InvalidClaims(claim) => write!(f, "invalid {claim} claim"),
            Self::TokenExpired => write!(f, "token expired"),
            Self::TokenNotYetValid => write!(f, "token is not valid yet"),
            Self::IssuerMismatch => write!(f, "issuer mismatch"),
            Self::AudienceMismatch => write!(f, "audience mismatch"),
            Self::JwksFetchFailed => write!(f, "failed to fetch JWKS"),
            Self::JwksInvalid => write!(f, "invalid JWKS"),
            Self::InvalidSignature => write!(f, "invalid token signature"),
            Self::WebCryptoUnavailable => write!(f, "Web Crypto is not available"),
            Self::WebCryptoError => write!(f, "Web Crypto verification failed"),
            Self::UnsupportedRuntime => {
                write!(f, "JWT signature verification requires wasm32 Web Crypto")
            }
        }
    }
}

impl std::error::Error for JwtError {}

impl From<JwtError> for SdkError {
    fn from(error: JwtError) -> Self {
        SdkError::invalid_request()
            .with_message(&format!("Unauthorized: {}", error.client_message()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct JwkKey {
    kid: String,
    kty: String,
    alg: Option<String>,
    key_use: Option<String>,
    key_ops: Option<Vec<String>>,
    crv: Option<String>,
    n: Option<String>,
    e: Option<String>,
    x: Option<String>,
    y: Option<String>,
}

impl JwkKey {
    fn supports_algorithm(&self, alg: JwtAlgorithm) -> bool {
        if self.key_use.as_deref().is_some_and(|usage| usage != "sig") {
            return false;
        }
        if self
            .key_ops
            .as_ref()
            .is_some_and(|ops| !ops.iter().any(|operation| operation == "verify"))
        {
            return false;
        }
        if self
            .alg
            .as_deref()
            .is_some_and(|key_alg| key_alg != alg.as_str())
        {
            return false;
        }
        let has = |value: &Option<String>| value.as_deref().is_some_and(|v| !v.is_empty());
        match alg {
            JwtAlgorithm::Rs256
            | JwtAlgorithm::Rs384
            | JwtAlgorithm::Rs512
            | JwtAlgorithm::Ps256
            | JwtAlgorithm::Ps384
            | JwtAlgorithm::Ps512 => self.kty == "RSA" && has(&self.n) && has(&self.e),
            JwtAlgorithm::Es256 => {
                self.kty == "EC"
                    && self.crv.as_deref() == Some("P-256")
                    && has(&self.x)
                    && has(&self.y)
            }
            JwtAlgorithm::Es384 => {
                self.kty == "EC"
                    && self.crv.as_deref() == Some("P-384")
                    && has(&self.x)
                    && has(&self.y)
            }
            JwtAlgorithm::EdDsa => {
                self.kty == "OKP" && self.crv.as_deref() == Some("Ed25519") && has(&self.x)
            }
        }
    }
}

#[derive(Debug)]
#[cfg_attr(not(target_arch = "wasm32"), derive(Default))]
struct JwksCache {
    fetched_at: Option<Instant>,
    last_refresh_attempt: Option<Instant>,
    keys: Vec<Arc<JwkKey>>,
    #[cfg(target_arch = "wasm32")]
    id: u64,
    #[cfg(target_arch = "wasm32")]
    generation: u64,
}

#[cfg(target_arch = "wasm32")]
impl Default for JwksCache {
    fn default() -> Self {
        Self {
            fetched_at: None,
            last_refresh_attempt: None,
            keys: Vec::new(),
            id: NEXT_CACHE_ID.fetch_add(1, Ordering::Relaxed),
            generation: 0,
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for JwksCache {
    fn drop(&mut self) {
        let id = self.id;
        IMPORTED_KEYS.with(|keys| {
            keys.borrow_mut().remove(&id);
        });
    }
}

impl JwksCache {
    fn is_fresh(&self, now: Instant, max_age_secs: u64) -> bool {
        self.fetched_at.is_some_and(|fetched_at| {
            now.checked_duration_since(fetched_at)
                .is_some_and(|age| age < Duration::from_secs(max_age_secs))
        })
    }

    fn can_attempt_refresh(&self, now: Instant, min_interval_secs: u64) -> bool {
        if min_interval_secs == 0 {
            return true;
        }
        self.last_refresh_attempt.is_none_or(|last| {
            now.checked_duration_since(last)
                .is_some_and(|elapsed| elapsed >= Duration::from_secs(min_interval_secs))
        })
    }

    fn find_key(&self, kid: &str, alg: JwtAlgorithm) -> Option<Arc<JwkKey>> {
        self.keys
            .iter()
            .find(|key| key.kid == kid && key.supports_algorithm(alg))
            .cloned()
    }

    fn replace_keys(&mut self, keys: Vec<Arc<JwkKey>>, fetched_at: Instant) {
        self.fetched_at = Some(fetched_at);
        self.keys = keys;
        #[cfg(target_arch = "wasm32")]
        {
            self.generation = self.generation.wrapping_add(1);
            let id = self.id;
            IMPORTED_KEYS.with(|imported| {
                imported.borrow_mut().remove(&id);
            });
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn cache_scope(&self) -> (u64, u64) {
        (self.id, self.generation)
    }
}

#[derive(Debug)]
struct ResolvedKey {
    key: Arc<JwkKey>,
    #[cfg(target_arch = "wasm32")]
    cache_scope: (u64, u64),
}

/// JWT/JWKS verifier backed by Cloudflare Workers `fetch` and Web Crypto.
///
/// A verifier is cheap to clone; clones share the same JWKS cache. Reuse one
/// instance per isolate (for example in a `OnceLock`).
#[derive(Debug, Clone)]
pub struct JwtVerifier {
    config: JwtVerifierConfig,
    cache: Arc<Mutex<JwksCache>>,
}

impl JwtVerifier {
    /// Validates and creates a verifier.
    pub fn new(config: JwtVerifierConfig) -> Result<Self, JwtError> {
        validate_config(&config)?;
        Ok(Self {
            config,
            cache: Arc::new(Mutex::new(JwksCache::default())),
        })
    }

    /// Returns the verifier configuration.
    pub fn config(&self) -> &JwtVerifierConfig {
        &self.config
    }

    /// Extracts the bearer token from `Authorization` and verifies it.
    pub async fn authenticate(&self, headers: &HeaderMap) -> Result<AuthInfo, JwtError> {
        let token = extract_bearer_token(headers)?;
        self.verify_token(token).await
    }

    /// Verifies a raw JWT string and returns its [`AuthInfo`].
    pub async fn verify_token(&self, token: &str) -> Result<AuthInfo, JwtError> {
        let parsed = parse_token(token)?;
        if !self.config.allowed_algorithms.contains(&parsed.alg) {
            return Err(JwtError::AlgorithmNotAllowed);
        }
        let resolved = self.resolve_key(&parsed.kid, parsed.alg).await?;
        verify_signature(
            parsed.alg,
            &resolved.key,
            parsed.signing_input.as_bytes(),
            &parsed.signature,
            #[cfg(target_arch = "wasm32")]
            Some(KeyCacheCtx {
                cache: &self.cache,
                id: resolved.cache_scope.0,
                generation: resolved.cache_scope.1,
            }),
        )
        .await?;
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        validate_claims(&parsed.claims, &self.config, now_secs, token)
    }

    async fn resolve_key(&self, kid: &str, alg: JwtAlgorithm) -> Result<ResolvedKey, JwtError> {
        let now = Instant::now();
        {
            let mut cache = lock_cache(&self.cache);
            let is_fresh = cache.is_fresh(now, self.config.jwks_max_age_secs);
            if is_fresh {
                if let Some(key) = cache.find_key(kid, alg) {
                    return Ok(ResolvedKey {
                        key,
                        #[cfg(target_arch = "wasm32")]
                        cache_scope: cache.cache_scope(),
                    });
                }
            }
            if !cache.can_attempt_refresh(now, self.config.jwks_min_refresh_interval_secs) {
                return Err(if is_fresh {
                    JwtError::KeyNotFound
                } else {
                    JwtError::JwksFetchFailed
                });
            }
            // Stamp before awaiting so concurrent or repeated unknown-kid
            // requests respect the refresh cooldown.
            cache.last_refresh_attempt = Some(now);
        }

        // Refresh on expiry or a missing kid (key rotation). Fetch failures fail
        // closed instead of falling back to stale keys.
        let keys: Vec<Arc<JwkKey>> = fetch_jwks(&self.config.jwks_url)
            .await?
            .into_iter()
            .map(Arc::new)
            .collect();
        let key = keys
            .iter()
            .find(|key| key.kid == kid && key.supports_algorithm(alg))
            .cloned();
        #[cfg(target_arch = "wasm32")]
        let cache_scope;
        {
            let mut cache = lock_cache(&self.cache);
            cache.replace_keys(keys, Instant::now());
            #[cfg(target_arch = "wasm32")]
            {
                cache_scope = cache.cache_scope();
            }
        }
        key.map(|key| ResolvedKey {
            key,
            #[cfg(target_arch = "wasm32")]
            cache_scope,
        })
        .ok_or(JwtError::KeyNotFound)
    }
}

fn lock_cache(cache: &Arc<Mutex<JwksCache>>) -> MutexGuard<'_, JwksCache> {
    cache.lock().unwrap_or_else(PoisonError::into_inner)
}

fn validate_config(config: &JwtVerifierConfig) -> Result<(), JwtError> {
    let url = worker::Url::parse(&config.jwks_url)
        .map_err(|_| JwtError::InvalidConfig("jwks_url must be a valid URL".to_string()))?;
    if url.scheme() != "https" {
        return Err(JwtError::InvalidConfig(
            "jwks_url must use https".to_string(),
        ));
    }
    if url.host_str().is_none() {
        return Err(JwtError::InvalidConfig(
            "jwks_url must include a host".to_string(),
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(JwtError::InvalidConfig(
            "jwks_url must not include credentials".to_string(),
        ));
    }
    if config.issuer.trim().is_empty() {
        return Err(JwtError::InvalidConfig(
            "issuer must not be empty".to_string(),
        ));
    }
    if config.audiences.is_empty()
        || config
            .audiences
            .iter()
            .any(|audience| audience.trim().is_empty())
    {
        return Err(JwtError::InvalidConfig(
            "audiences must not be empty".to_string(),
        ));
    }
    if config.allowed_algorithms.is_empty() {
        return Err(JwtError::InvalidConfig(
            "allowed_algorithms must not be empty".to_string(),
        ));
    }
    if config.jwks_max_age_secs == 0 {
        return Err(JwtError::InvalidConfig(
            "jwks_max_age_secs must be at least 1".to_string(),
        ));
    }
    Ok(())
}

fn extract_bearer_token(headers: &HeaderMap) -> Result<&str, JwtError> {
    let mut values = headers.get_all(AUTHORIZATION).iter();
    let Some(value) = values.next() else {
        return Err(JwtError::MissingBearerToken);
    };
    if values.next().is_some() {
        return Err(JwtError::InvalidAuthorizationHeader);
    }
    let value = value
        .to_str()
        .map_err(|_| JwtError::InvalidAuthorizationHeader)?;
    let mut parts = value.split_whitespace();
    let scheme = parts.next().ok_or(JwtError::InvalidAuthorizationHeader)?;
    if !scheme.eq_ignore_ascii_case("Bearer") {
        return Err(JwtError::InvalidAuthorizationHeader);
    }
    let token = parts.next().ok_or(JwtError::InvalidAuthorizationHeader)?;
    if parts.next().is_some() {
        return Err(JwtError::InvalidAuthorizationHeader);
    }
    if token.len() > MAX_TOKEN_LEN {
        return Err(JwtError::InvalidToken("token too long"));
    }
    Ok(token)
}

struct ParsedToken<'a> {
    alg: JwtAlgorithm,
    kid: String,
    claims: Map<String, Value>,
    signing_input: &'a str,
    signature: Vec<u8>,
}

fn parse_token(token: &str) -> Result<ParsedToken<'_>, JwtError> {
    if token.len() > MAX_TOKEN_LEN {
        return Err(JwtError::InvalidToken("token too long"));
    }
    let mut segments = token.split('.');
    let header_segment = segments
        .next()
        .filter(|segment| !segment.is_empty())
        .ok_or(JwtError::InvalidToken("missing header"))?;
    let payload_segment = segments
        .next()
        .filter(|segment| !segment.is_empty())
        .ok_or(JwtError::InvalidToken("missing payload"))?;
    let signature_segment = segments
        .next()
        .filter(|segment| !segment.is_empty())
        .ok_or(JwtError::InvalidToken("missing signature"))?;
    if segments.next().is_some() {
        return Err(JwtError::InvalidToken("expected three segments"));
    }

    let header_bytes = decode_segment(header_segment)?;
    let payload_bytes = decode_segment(payload_segment)?;
    let signature = decode_segment(signature_segment)?;

    let mut header: Value = serde_json::from_slice(&header_bytes)
        .map_err(|_| JwtError::InvalidToken("invalid header JSON"))?;
    let header = header
        .as_object_mut()
        .ok_or(JwtError::InvalidToken("header is not an object"))?;
    let alg = match header.get("alg").and_then(Value::as_str) {
        Some(value) => JwtAlgorithm::parse(value).ok_or(JwtError::UnsupportedAlgorithm)?,
        None => return Err(JwtError::InvalidToken("missing alg")),
    };
    if header.contains_key("crit") {
        return Err(JwtError::UnsupportedCriticalHeader);
    }
    match header.get("b64") {
        None | Some(Value::Bool(true)) => {}
        Some(_) => return Err(JwtError::UnsupportedCriticalHeader),
    }
    let kid = match header.remove("kid") {
        Some(Value::String(kid)) if !kid.is_empty() => kid,
        Some(_) => return Err(JwtError::InvalidToken("invalid kid")),
        None => return Err(JwtError::MissingKeyId),
    };

    let payload: Value = serde_json::from_slice(&payload_bytes)
        .map_err(|_| JwtError::InvalidToken("invalid payload JSON"))?;
    let claims = match payload {
        Value::Object(claims) => claims,
        _ => return Err(JwtError::InvalidToken("payload is not an object")),
    };

    let signing_len = header_segment.len() + 1 + payload_segment.len();
    let signing_input = token
        .get(..signing_len)
        .ok_or(JwtError::InvalidToken("invalid token encoding"))?;

    Ok(ParsedToken {
        alg,
        kid,
        claims,
        signing_input,
        signature,
    })
}

fn decode_segment(segment: &str) -> Result<Vec<u8>, JwtError> {
    URL_SAFE_NO_PAD
        .decode(segment)
        .map_err(|_| JwtError::InvalidToken("invalid base64url"))
}

fn validate_claims(
    claims: &Map<String, Value>,
    config: &JwtVerifierConfig,
    now_secs: u64,
    token: &str,
) -> Result<AuthInfo, JwtError> {
    match claims.get("iss") {
        Some(Value::String(issuer)) if issuer == &config.issuer => {}
        Some(Value::String(_)) | None => return Err(JwtError::IssuerMismatch),
        Some(_) => return Err(JwtError::InvalidClaims("iss")),
    }

    let audience = validate_audience(claims, config)?;

    let exp = required_timestamp(claims, "exp")?;
    if now_secs as i128 >= exp as i128 + config.leeway_secs as i128 {
        return Err(JwtError::TokenExpired);
    }
    if let Some(nbf) = optional_timestamp(claims, "nbf")? {
        if now_secs as i128 + (config.leeway_secs as i128) < nbf as i128 {
            return Err(JwtError::TokenNotYetValid);
        }
    }
    let _ = optional_timestamp(claims, "iat")?;

    let exp_secs = u64::try_from(exp).map_err(|_| JwtError::TokenExpired)?;
    let expires_at = std::time::UNIX_EPOCH
        .checked_add(std::time::Duration::from_secs(exp_secs))
        .ok_or(JwtError::InvalidClaims("exp"))?;

    let user_id = optional_string_claim(claims, "sub")?;
    let client_id = match optional_string_claim(claims, "azp")? {
        Some(value) => Some(value),
        None => match optional_string_claim(claims, "client_id")? {
            Some(value) => Some(value),
            None => optional_string_claim(claims, "application_id")?,
        },
    };
    let scopes = optional_string_claim(claims, "scope")?
        .map(|scope| scope.split_whitespace().map(str::to_owned).collect());
    let token_unique_id = optional_string_claim(claims, "jti")?
        .filter(|jti| !jti.is_empty())
        .unwrap_or_else(|| token_fingerprint(token));

    Ok(AuthInfo {
        token_unique_id,
        client_id,
        user_id,
        scopes,
        expires_at: Some(expires_at),
        audience: Some(audience),
        extra: None,
    })
}

fn token_fingerprint(token: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(token.as_bytes());
    let mut out = String::with_capacity(7 + digest.len() * 2);
    out.push_str("sha256:");
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn validate_audience(
    claims: &Map<String, Value>,
    config: &JwtVerifierConfig,
) -> Result<Audience, JwtError> {
    let value = claims.get("aud").ok_or(JwtError::AudienceMismatch)?;
    let (audience, matched) = match value {
        Value::String(aud) if !aud.is_empty() => {
            let matched = config.audiences.iter().any(|allowed| allowed == aud);
            (Audience::Single(aud.clone()), matched)
        }
        Value::Array(items) => {
            if items.is_empty() {
                return Err(JwtError::InvalidClaims("aud"));
            }
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                let aud = item
                    .as_str()
                    .filter(|aud| !aud.is_empty())
                    .ok_or(JwtError::InvalidClaims("aud"))?;
                values.push(aud.to_string());
            }
            let matched = values
                .iter()
                .any(|aud| config.audiences.iter().any(|allowed| allowed == aud));
            (Audience::Multiple(values), matched)
        }
        _ => return Err(JwtError::InvalidClaims("aud")),
    };
    if !matched {
        return Err(JwtError::AudienceMismatch);
    }
    Ok(audience)
}

fn required_timestamp(claims: &Map<String, Value>, name: &'static str) -> Result<i64, JwtError> {
    optional_timestamp(claims, name)?.ok_or(JwtError::InvalidClaims(name))
}

fn optional_timestamp(
    claims: &Map<String, Value>,
    name: &'static str,
) -> Result<Option<i64>, JwtError> {
    let Some(value) = claims.get(name) else {
        return Ok(None);
    };
    let timestamp = value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|value| i64::try_from(value).ok()))
        .ok_or(JwtError::InvalidClaims(name))?;
    Ok(Some(timestamp))
}

fn optional_string_claim(
    claims: &Map<String, Value>,
    name: &'static str,
) -> Result<Option<String>, JwtError> {
    match claims.get(name) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(JwtError::InvalidClaims(name)),
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn parse_jwks(body: &str) -> Result<Vec<JwkKey>, JwtError> {
    let value: Value = serde_json::from_str(body).map_err(|_| JwtError::JwksInvalid)?;
    let entries = value
        .get("keys")
        .and_then(Value::as_array)
        .ok_or(JwtError::JwksInvalid)?;
    if entries.is_empty() {
        return Err(JwtError::JwksInvalid);
    }
    let mut keys = Vec::with_capacity(entries.len());
    let mut kids = HashSet::new();
    for entry in entries {
        let Some(key) = parse_jwk(entry)? else {
            continue;
        };
        if !kids.insert(key.kid.clone()) {
            return Err(JwtError::JwksInvalid);
        }
        keys.push(key);
    }
    if keys.is_empty() {
        return Err(JwtError::JwksInvalid);
    }
    Ok(keys)
}

#[cfg(any(target_arch = "wasm32", test))]
fn parse_jwk(value: &Value) -> Result<Option<JwkKey>, JwtError> {
    let object = value.as_object().ok_or(JwtError::JwksInvalid)?;
    let kty = required_jwk_string(object, "kty")?;
    let Some(kid) = object.get("kid") else {
        return Ok(None);
    };
    let kid = match kid {
        Value::String(kid) if !kid.is_empty() => kid.clone(),
        _ => return Err(JwtError::JwksInvalid),
    };
    let key_ops = match object.get("key_ops") {
        None => None,
        Some(Value::Array(ops)) => {
            let mut values = Vec::with_capacity(ops.len());
            for op in ops {
                let Some(op) = op.as_str() else {
                    return Err(JwtError::JwksInvalid);
                };
                values.push(op.to_string());
            }
            Some(values)
        }
        Some(_) => return Err(JwtError::JwksInvalid),
    };
    Ok(Some(JwkKey {
        kid,
        kty,
        alg: optional_jwk_string(object, "alg")?,
        key_use: optional_jwk_string(object, "use")?,
        key_ops,
        crv: optional_jwk_string(object, "crv")?,
        n: optional_jwk_string(object, "n")?,
        e: optional_jwk_string(object, "e")?,
        x: optional_jwk_string(object, "x")?,
        y: optional_jwk_string(object, "y")?,
    }))
}

#[cfg(any(target_arch = "wasm32", test))]
fn required_jwk_string(
    object: &Map<String, Value>,
    name: &'static str,
) -> Result<String, JwtError> {
    match object.get(name) {
        Some(Value::String(value)) if !value.is_empty() => Ok(value.clone()),
        _ => Err(JwtError::JwksInvalid),
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn optional_jwk_string(
    object: &Map<String, Value>,
    name: &'static str,
) -> Result<Option<String>, JwtError> {
    match object.get(name) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(JwtError::JwksInvalid),
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn check_jwks_content_length(header_value: Option<&str>) -> Result<Option<usize>, JwtError> {
    let Some(raw) = header_value else {
        return Ok(None);
    };
    let Ok(len) = raw.trim().parse::<u64>() else {
        // Ignore unparseable headers and rely on append_bounded_jwks.
        return Ok(None);
    };
    if len > MAX_JWKS_BODY_SIZE as u64 {
        return Err(JwtError::JwksFetchFailed);
    }
    Ok(Some(len as usize))
}

#[cfg(any(target_arch = "wasm32", test))]
fn append_bounded_jwks(buf: &mut Vec<u8>, chunk: &[u8]) -> Result<(), JwtError> {
    if buf.len().saturating_add(chunk.len()) > MAX_JWKS_BODY_SIZE {
        return Err(JwtError::JwksFetchFailed);
    }
    buf.extend_from_slice(chunk);
    Ok(())
}

#[cfg(target_arch = "wasm32")]
async fn fetch_jwks(url: &str) -> Result<Vec<JwkKey>, JwtError> {
    use futures::StreamExt as _;
    use worker::ResponseBody;

    let url = worker::Url::parse(url).map_err(|_| JwtError::JwksFetchFailed)?;
    let mut response = worker::Fetch::Url(url)
        .send()
        .await
        .map_err(|_| JwtError::JwksFetchFailed)?;
    if !(200..300).contains(&response.status_code()) {
        return Err(JwtError::JwksFetchFailed);
    }
    let content_length = response
        .headers()
        .get("content-length")
        .map_err(|_| JwtError::JwksFetchFailed)?;
    let hinted_len = check_jwks_content_length(content_length.as_deref())?;

    let body = match response.body() {
        ResponseBody::Empty => return Err(JwtError::JwksInvalid),
        ResponseBody::Body(bytes) => {
            if bytes.len() > MAX_JWKS_BODY_SIZE {
                return Err(JwtError::JwksFetchFailed);
            }
            let text = std::str::from_utf8(bytes).map_err(|_| JwtError::JwksFetchFailed)?;
            return parse_jwks(text);
        }
        ResponseBody::Stream(_) => {
            let mut stream = response.stream().map_err(|_| JwtError::JwksFetchFailed)?;
            let mut bytes = Vec::with_capacity(hinted_len.unwrap_or(0).min(16 * 1024));
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|_| JwtError::JwksFetchFailed)?;
                append_bounded_jwks(&mut bytes, &chunk)?;
            }
            String::from_utf8(bytes).map_err(|_| JwtError::JwksFetchFailed)?
        }
    };
    parse_jwks(&body)
}

#[cfg(not(target_arch = "wasm32"))]
async fn fetch_jwks(_url: &str) -> Result<Vec<JwkKey>, JwtError> {
    Err(JwtError::UnsupportedRuntime)
}

#[cfg(target_arch = "wasm32")]
async fn verify_signature(
    alg: JwtAlgorithm,
    key: &JwkKey,
    signing_input: &[u8],
    signature: &[u8],
    cache_ctx: Option<KeyCacheCtx<'_>>,
) -> Result<(), JwtError> {
    use worker::js_sys;
    use worker::wasm_bindgen::{JsCast, JsValue};
    use worker::wasm_bindgen_futures::JsFuture;

    if let Some(expected_len) = match alg {
        JwtAlgorithm::Es256 => Some(64),
        JwtAlgorithm::Es384 => Some(96),
        _ => None,
    } {
        if signature.len() != expected_len {
            return Err(JwtError::InvalidSignature);
        }
    }

    let global = js_sys::global();
    let crypto = js_sys::Reflect::get(&global, &JsValue::from_str("crypto"))
        .map_err(|_| JwtError::WebCryptoUnavailable)?;
    let crypto: web_sys::Crypto = crypto
        .dyn_into()
        .map_err(|_| JwtError::WebCryptoUnavailable)?;
    let subtle = crypto.subtle();

    let cached_key = cache_ctx.as_ref().and_then(|ctx| {
        IMPORTED_KEYS.with(|keys| {
            keys.borrow()
                .get(&ctx.id)
                .filter(|bucket| bucket.generation == ctx.generation)
                .and_then(|bucket| {
                    bucket
                        .keys
                        .iter()
                        .find(|(kid, cached_alg, _)| *cached_alg == alg && kid == &key.kid)
                        .map(|(_, _, crypto_key)| crypto_key.clone())
                })
        })
    });

    let crypto_key = match cached_key {
        Some(crypto_key) => crypto_key,
        None => {
            let key_data = jwk_object(alg, key)?;
            let import_algorithm = import_algorithm(alg)?;
            let usages: JsValue = js_sys::Array::of1(&JsValue::from_str("verify")).into();
            let promise = subtle
                .import_key_with_object("jwk", &key_data, &import_algorithm, false, &usages)
                .map_err(|_| JwtError::JwksInvalid)?;
            let key_value = JsFuture::from(promise)
                .await
                .map_err(|_| JwtError::JwksInvalid)?;
            let crypto_key: web_sys::CryptoKey =
                key_value.dyn_into().map_err(|_| JwtError::JwksInvalid)?;
            if let Some(ctx) = cache_ctx {
                // Re-check generation after awaiting so a concurrent refresh or
                // drop cannot leave a stale key cached.
                if lock_cache(ctx.cache).generation == ctx.generation {
                    IMPORTED_KEYS.with(|keys| {
                        let mut map = keys.borrow_mut();
                        let bucket = map.entry(ctx.id).or_insert_with(|| ImportedKeyBucket {
                            generation: ctx.generation,
                            keys: Vec::new(),
                        });
                        if bucket.generation != ctx.generation {
                            bucket.generation = ctx.generation;
                            bucket.keys.clear();
                        }
                        if !bucket
                            .keys
                            .iter()
                            .any(|(kid, cached_alg, _)| *cached_alg == alg && kid == &key.kid)
                        {
                            bucket.keys.push((key.kid.clone(), alg, crypto_key.clone()));
                        }
                    });
                }
            }
            crypto_key
        }
    };

    let verify_algorithm = verify_algorithm(alg)?;
    let promise = subtle
        .verify_with_object_and_u8_array_and_u8_array(
            &verify_algorithm,
            &crypto_key,
            signature,
            signing_input,
        )
        .map_err(|_| JwtError::WebCryptoError)?;
    let verified = JsFuture::from(promise)
        .await
        .map_err(|_| JwtError::WebCryptoError)?;
    match verified.as_bool() {
        Some(true) => Ok(()),
        Some(false) => Err(JwtError::InvalidSignature),
        None => Err(JwtError::WebCryptoError),
    }
}

#[cfg(target_arch = "wasm32")]
fn set_property(
    object: &worker::js_sys::Object,
    name: &str,
    value: &worker::wasm_bindgen::JsValue,
) -> Result<(), JwtError> {
    match worker::js_sys::Reflect::set(
        object,
        &worker::wasm_bindgen::JsValue::from_str(name),
        value,
    ) {
        Ok(true) => Ok(()),
        _ => Err(JwtError::WebCryptoError),
    }
}

#[cfg(target_arch = "wasm32")]
fn string_property_object(entries: &[(&str, &str)]) -> Result<worker::js_sys::Object, JwtError> {
    let object = worker::js_sys::Object::new();
    for (name, value) in entries {
        set_property(
            &object,
            name,
            &worker::wasm_bindgen::JsValue::from_str(value),
        )?;
    }
    Ok(object)
}

#[cfg(target_arch = "wasm32")]
fn hash_name(alg: JwtAlgorithm) -> Option<&'static str> {
    match alg {
        JwtAlgorithm::Rs256 | JwtAlgorithm::Ps256 | JwtAlgorithm::Es256 => Some("SHA-256"),
        JwtAlgorithm::Rs384 | JwtAlgorithm::Ps384 | JwtAlgorithm::Es384 => Some("SHA-384"),
        JwtAlgorithm::Rs512 | JwtAlgorithm::Ps512 => Some("SHA-512"),
        JwtAlgorithm::EdDsa => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn import_algorithm(alg: JwtAlgorithm) -> Result<worker::js_sys::Object, JwtError> {
    use worker::js_sys;
    use worker::wasm_bindgen::JsValue;

    let object = js_sys::Object::new();
    match alg {
        JwtAlgorithm::Rs256 | JwtAlgorithm::Rs384 | JwtAlgorithm::Rs512 => {
            set_property(&object, "name", &JsValue::from_str("RSASSA-PKCS1-v1_5"))?;
            let hash = string_property_object(&[(
                "name",
                hash_name(alg).ok_or(JwtError::WebCryptoError)?,
            )])?;
            set_property(&object, "hash", &hash.into())?;
        }
        JwtAlgorithm::Ps256 | JwtAlgorithm::Ps384 | JwtAlgorithm::Ps512 => {
            set_property(&object, "name", &JsValue::from_str("RSA-PSS"))?;
            let hash = string_property_object(&[(
                "name",
                hash_name(alg).ok_or(JwtError::WebCryptoError)?,
            )])?;
            set_property(&object, "hash", &hash.into())?;
        }
        JwtAlgorithm::Es256 => {
            set_property(&object, "name", &JsValue::from_str("ECDSA"))?;
            set_property(&object, "namedCurve", &JsValue::from_str("P-256"))?;
        }
        JwtAlgorithm::Es384 => {
            set_property(&object, "name", &JsValue::from_str("ECDSA"))?;
            set_property(&object, "namedCurve", &JsValue::from_str("P-384"))?;
        }
        JwtAlgorithm::EdDsa => {
            set_property(&object, "name", &JsValue::from_str("Ed25519"))?;
        }
    }
    Ok(object)
}

#[cfg(target_arch = "wasm32")]
fn verify_algorithm(alg: JwtAlgorithm) -> Result<worker::js_sys::Object, JwtError> {
    use worker::js_sys;
    use worker::wasm_bindgen::JsValue;

    let object = js_sys::Object::new();
    match alg {
        JwtAlgorithm::Rs256 | JwtAlgorithm::Rs384 | JwtAlgorithm::Rs512 => {
            set_property(&object, "name", &JsValue::from_str("RSASSA-PKCS1-v1_5"))?;
        }
        JwtAlgorithm::Ps256 | JwtAlgorithm::Ps384 | JwtAlgorithm::Ps512 => {
            set_property(&object, "name", &JsValue::from_str("RSA-PSS"))?;
            let salt_length = match alg {
                JwtAlgorithm::Ps256 => 32.0,
                JwtAlgorithm::Ps384 => 48.0,
                JwtAlgorithm::Ps512 => 64.0,
                _ => 0.0,
            };
            set_property(&object, "saltLength", &JsValue::from_f64(salt_length))?;
        }
        JwtAlgorithm::Es256 | JwtAlgorithm::Es384 => {
            set_property(&object, "name", &JsValue::from_str("ECDSA"))?;
            let hash = string_property_object(&[(
                "name",
                hash_name(alg).ok_or(JwtError::WebCryptoError)?,
            )])?;
            set_property(&object, "hash", &hash.into())?;
        }
        JwtAlgorithm::EdDsa => {
            set_property(&object, "name", &JsValue::from_str("Ed25519"))?;
        }
    }
    Ok(object)
}

#[cfg(target_arch = "wasm32")]
fn jwk_object(alg: JwtAlgorithm, key: &JwkKey) -> Result<worker::js_sys::Object, JwtError> {
    use worker::wasm_bindgen::JsValue;

    let object = worker::js_sys::Object::new();
    match alg {
        JwtAlgorithm::Rs256
        | JwtAlgorithm::Rs384
        | JwtAlgorithm::Rs512
        | JwtAlgorithm::Ps256
        | JwtAlgorithm::Ps384
        | JwtAlgorithm::Ps512 => {
            set_property(&object, "kty", &JsValue::from_str("RSA"))?;
            set_property(
                &object,
                "n",
                &JsValue::from_str(key.n.as_deref().ok_or(JwtError::JwksInvalid)?),
            )?;
            set_property(
                &object,
                "e",
                &JsValue::from_str(key.e.as_deref().ok_or(JwtError::JwksInvalid)?),
            )?;
        }
        JwtAlgorithm::Es256 | JwtAlgorithm::Es384 => {
            set_property(&object, "kty", &JsValue::from_str("EC"))?;
            set_property(
                &object,
                "crv",
                &JsValue::from_str(key.crv.as_deref().ok_or(JwtError::JwksInvalid)?),
            )?;
            set_property(
                &object,
                "x",
                &JsValue::from_str(key.x.as_deref().ok_or(JwtError::JwksInvalid)?),
            )?;
            set_property(
                &object,
                "y",
                &JsValue::from_str(key.y.as_deref().ok_or(JwtError::JwksInvalid)?),
            )?;
        }
        JwtAlgorithm::EdDsa => {
            set_property(&object, "kty", &JsValue::from_str("OKP"))?;
            set_property(&object, "crv", &JsValue::from_str("Ed25519"))?;
            set_property(
                &object,
                "x",
                &JsValue::from_str(key.x.as_deref().ok_or(JwtError::JwksInvalid)?),
            )?;
        }
    }
    Ok(object)
}

#[cfg(not(target_arch = "wasm32"))]
async fn verify_signature(
    _alg: JwtAlgorithm,
    _key: &JwkKey,
    _signing_input: &[u8],
    _signature: &[u8],
) -> Result<(), JwtError> {
    Err(JwtError::UnsupportedRuntime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;
    use serde_json::json;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    fn config() -> JwtVerifierConfig {
        JwtVerifierConfig {
            leeway_secs: 5,
            ..JwtVerifierConfig::new(
                "https://auth.example.com/.well-known/jwks.json",
                "https://auth.example.com",
                ["https://mcp.example.com/mcp"],
            )
        }
    }

    fn encode(value: &Value) -> String {
        URL_SAFE_NO_PAD.encode(value.to_string())
    }

    fn encode_raw(value: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(value)
    }

    fn token(header: &Value, claims: &Value) -> String {
        format!(
            "{}.{}.{}",
            encode(header),
            encode(claims),
            encode_raw(b"signature")
        )
    }

    fn valid_claims() -> Value {
        json!({
            "iss": "https://auth.example.com",
            "aud": "https://mcp.example.com/mcp",
            "exp": 2_000_000_000u64,
            "sub": "user-1",
            "client_id": "client-1",
            "scope": "read write",
            "jti": "token-1"
        })
    }

    fn claims_map(value: &Value) -> Map<String, Value> {
        value.as_object().cloned().expect("claims object")
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut cx = Context::from_waker(std::task::Waker::noop());
        let mut future = Pin::from(Box::new(future));
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(output) => return output,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn rsa_jwk(kid: &str) -> Value {
        json!({
            "kty": "RSA",
            "kid": kid,
            "use": "sig",
            "alg": "RS256",
            "n": "sXchDaQebHnPiGvyDOAT4saGEUetSyo9MKLOoWFsuaKTUwMi2T4nYxwU",
            "e": "AQAB"
        })
    }

    #[test]
    fn config_rejects_zero_jwks_cache_ttl() {
        let mut base = config();
        base.jwks_max_age_secs = 0;
        assert!(matches!(
            JwtVerifier::new(base),
            Err(JwtError::InvalidConfig(_))
        ));
    }

    #[test]
    fn config_requires_https_issuer_audience_and_algorithms() {
        let base = config();
        assert!(JwtVerifier::new(base.clone()).is_ok());

        let mut bad_url = base.clone();
        bad_url.jwks_url = "http://auth.example.com/jwks.json".to_string();
        assert!(matches!(
            JwtVerifier::new(bad_url),
            Err(JwtError::InvalidConfig(_))
        ));

        let mut credentials = base.clone();
        credentials.jwks_url = "https://user:pass@auth.example.com/jwks.json".to_string();
        assert!(matches!(
            JwtVerifier::new(credentials),
            Err(JwtError::InvalidConfig(_))
        ));

        let mut empty_issuer = base.clone();
        empty_issuer.issuer = "   ".to_string();
        assert!(matches!(
            JwtVerifier::new(empty_issuer),
            Err(JwtError::InvalidConfig(_))
        ));

        let mut empty_audience = base.clone();
        empty_audience.audiences.clear();
        assert!(matches!(
            JwtVerifier::new(empty_audience),
            Err(JwtError::InvalidConfig(_))
        ));

        let mut empty_algorithms = base;
        empty_algorithms.allowed_algorithms.clear();
        assert!(matches!(
            JwtVerifier::new(empty_algorithms),
            Err(JwtError::InvalidConfig(_))
        ));
    }

    #[test]
    fn default_algorithms_exclude_symmetric_and_unsecured_algorithms() {
        assert_eq!(JwtAlgorithm::DEFAULT_ALLOWED.len(), 9);
        assert_eq!(JwtAlgorithm::parse("HS256"), None);
        assert_eq!(JwtAlgorithm::parse("HS512"), None);
        assert_eq!(JwtAlgorithm::parse("none"), None);
        assert_eq!(JwtAlgorithm::parse("RS256"), Some(JwtAlgorithm::Rs256));
        assert_eq!(JwtAlgorithm::parse("EdDSA"), Some(JwtAlgorithm::EdDsa));
    }

    #[test]
    fn bearer_token_requires_a_single_valid_authorization_header() {
        let mut headers = HeaderMap::new();
        assert_eq!(
            extract_bearer_token(&headers),
            Err(JwtError::MissingBearerToken)
        );

        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer token-1"));
        assert_eq!(extract_bearer_token(&headers), Ok("token-1"));

        headers.insert(AUTHORIZATION, HeaderValue::from_static("bearer   token-2"));
        assert_eq!(extract_bearer_token(&headers), Ok("token-2"));

        headers.insert(AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(
            extract_bearer_token(&headers),
            Err(JwtError::InvalidAuthorizationHeader)
        );

        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer"));
        assert_eq!(
            extract_bearer_token(&headers),
            Err(JwtError::InvalidAuthorizationHeader)
        );

        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer a b"));
        assert_eq!(
            extract_bearer_token(&headers),
            Err(JwtError::InvalidAuthorizationHeader)
        );

        headers.append(AUTHORIZATION, HeaderValue::from_static("Bearer token-3"));
        assert_eq!(
            extract_bearer_token(&headers),
            Err(JwtError::InvalidAuthorizationHeader)
        );
    }

    #[test]
    fn bearer_token_rejects_oversized_tokens() {
        let mut headers = HeaderMap::new();
        let oversized = format!("Bearer {}", "a".repeat(MAX_TOKEN_LEN + 1));
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&oversized).expect("header value"),
        );
        assert_eq!(
            extract_bearer_token(&headers),
            Err(JwtError::InvalidToken("token too long"))
        );
    }

    #[test]
    fn parse_token_validates_structure_and_headers() {
        let header = json!({ "alg": "RS256", "kid": "key-1" });
        let payload = json!({ "iss": "issuer", "sub": "user" });
        let token = token(&header, &payload);
        let parsed = parse_token(&token).expect("valid token");
        assert_eq!(parsed.alg, JwtAlgorithm::Rs256);
        assert_eq!(parsed.kid, "key-1");
        assert_eq!(parsed.claims.get("sub"), Some(&json!("user")));
        assert_eq!(parsed.signature, b"signature");
        assert!(parsed
            .signing_input
            .starts_with(&token[..token.rfind('.').unwrap()]));

        let malformed_cases = [
            "only-one-segment",
            "two.segments",
            "a.b.c.d",
            ".b.c",
            "a..c",
            "a.b.",
            "!!!.b.c",
        ];
        for malformed in malformed_cases {
            assert!(
                matches!(parse_token(malformed), Err(JwtError::InvalidToken(_))),
                "expected malformed token rejection for {malformed}"
            );
        }

        let valid_header = json!({ "alg": "RS256", "kid": "key-1" });
        let non_json = format!(
            "{}.{}.{}",
            encode_raw(b"not-json"),
            encode(&valid_header),
            encode_raw(b"sig")
        );
        assert!(matches!(
            parse_token(&non_json),
            Err(JwtError::InvalidToken(_))
        ));

        let array_payload = format!(
            "{}.{}.{}",
            encode(&valid_header),
            encode(&json!([1, 2])),
            encode_raw(b"sig")
        );
        assert!(matches!(
            parse_token(&array_payload),
            Err(JwtError::InvalidToken(_))
        ));

        let non_object_header = format!(
            "{}.{}.{}",
            encode(&json!(["RS256"])),
            encode(&valid_claims()),
            encode_raw(b"sig")
        );
        assert!(matches!(
            parse_token(&non_object_header),
            Err(JwtError::InvalidToken(_))
        ));
    }

    #[test]
    fn parse_token_rejects_unsupported_algorithms_kid_and_extensions() {
        let payload = valid_claims();
        for alg in ["HS256", "HS384", "HS512", "none", "ES512"] {
            let token = token(&json!({ "alg": alg, "kid": "key-1" }), &payload);
            assert_eq!(
                parse_token(&token).err(),
                Some(JwtError::UnsupportedAlgorithm)
            );
        }

        let missing_kid = token(&json!({ "alg": "RS256" }), &payload);
        assert_eq!(
            parse_token(&missing_kid).err(),
            Some(JwtError::MissingKeyId)
        );

        let empty_kid = token(&json!({ "alg": "RS256", "kid": "" }), &payload);
        assert!(matches!(
            parse_token(&empty_kid),
            Err(JwtError::InvalidToken(_))
        ));

        let critical = token(
            &json!({ "alg": "RS256", "kid": "key-1", "crit": ["b64"] }),
            &payload,
        );
        assert_eq!(
            parse_token(&critical).err(),
            Some(JwtError::UnsupportedCriticalHeader)
        );

        let unencoded = token(
            &json!({ "alg": "RS256", "kid": "key-1", "b64": false }),
            &payload,
        );
        assert_eq!(
            parse_token(&unencoded).err(),
            Some(JwtError::UnsupportedCriticalHeader)
        );

        let encoded = token(
            &json!({ "alg": "RS256", "kid": "key-1", "b64": true }),
            &payload,
        );
        assert!(parse_token(&encoded).is_ok());
    }

    #[test]
    fn verify_token_checks_allowed_algorithms_before_key_lookup() {
        let verifier = JwtVerifier::new(JwtVerifierConfig {
            allowed_algorithms: vec![JwtAlgorithm::Rs256],
            ..config()
        })
        .expect("verifier");
        let token = token(&json!({ "alg": "PS256", "kid": "key-1" }), &valid_claims());
        assert_eq!(
            block_on(verifier.verify_token(&token)).err(),
            Some(JwtError::AlgorithmNotAllowed)
        );
    }

    #[test]
    fn parse_jwks_skips_keys_without_kid_and_rejects_invalid_sets() {
        let jwks = json!({
            "keys": [
                { "kty": "RSA", "n": "abc", "e": "AQAB" },
                rsa_jwk("key-1")
            ]
        });
        let keys = parse_jwks(&jwks.to_string()).expect("keys");
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].kid, "key-1");

        let cases = [
            json!({}),
            json!({ "keys": [] }),
            json!({ "keys": [{ "kty": "RSA", "n": "abc", "e": "AQAB" }] }),
            json!({ "keys": [{ "kid": "key-1" }] }),
            json!({ "keys": [rsa_jwk("key-1"), rsa_jwk("key-1")] }),
            json!({ "keys": [{ "kty": "RSA", "kid": "key-1", "key_ops": ["verify", 1] }] }),
            json!({ "keys": [{ "kty": "RSA", "kid": "key-1", "use": 1 }] }),
        ];
        for case in cases {
            assert_eq!(
                parse_jwks(&case.to_string()),
                Err(JwtError::JwksInvalid),
                "expected invalid JWKS for {case}"
            );
        }
        assert_eq!(parse_jwks("not json"), Err(JwtError::JwksInvalid));
    }

    #[test]
    fn jwk_key_selection_enforces_key_type_usage_operations_and_algorithm() {
        let rsa = parse_jwks(
            &json!({ "keys": [{
            "kty": "RSA", "kid": "rsa", "use": "sig", "key_ops": ["verify"],
            "n": "abc", "e": "AQAB"
        }] })
            .to_string(),
        )
        .expect("rsa")[0]
            .clone();
        assert!(rsa.supports_algorithm(JwtAlgorithm::Rs256));
        assert!(rsa.supports_algorithm(JwtAlgorithm::Ps512));
        assert!(!rsa.supports_algorithm(JwtAlgorithm::Es256));
        assert!(!rsa.supports_algorithm(JwtAlgorithm::EdDsa));

        let mut enc = rsa.clone();
        enc.key_use = Some("enc".to_string());
        assert!(!enc.supports_algorithm(JwtAlgorithm::Rs256));

        let mut bad_ops = rsa.clone();
        bad_ops.key_ops = Some(vec!["encrypt".to_string()]);
        assert!(!bad_ops.supports_algorithm(JwtAlgorithm::Rs256));

        let mut pinned = rsa.clone();
        pinned.alg = Some("PS256".to_string());
        assert!(!pinned.supports_algorithm(JwtAlgorithm::Rs256));
        assert!(pinned.supports_algorithm(JwtAlgorithm::Ps256));

        let mut missing_component = rsa;
        missing_component.n = None;
        assert!(!missing_component.supports_algorithm(JwtAlgorithm::Rs256));

        let ec256 = parse_jwks(
            &json!({ "keys": [{
            "kty": "EC", "kid": "ec256", "crv": "P-256", "x": "x", "y": "y"
        }] })
            .to_string(),
        )
        .expect("ec256")[0]
            .clone();
        assert!(ec256.supports_algorithm(JwtAlgorithm::Es256));
        assert!(!ec256.supports_algorithm(JwtAlgorithm::Es384));

        let ec384 = parse_jwks(
            &json!({ "keys": [{
            "kty": "EC", "kid": "ec384", "crv": "P-384", "x": "x", "y": "y"
        }] })
            .to_string(),
        )
        .expect("ec384")[0]
            .clone();
        assert!(ec384.supports_algorithm(JwtAlgorithm::Es384));
        assert!(!ec384.supports_algorithm(JwtAlgorithm::Es256));
        assert!(!ec384.supports_algorithm(JwtAlgorithm::EdDsa));

        let okp = parse_jwks(
            &json!({ "keys": [{
            "kty": "OKP", "kid": "okp", "crv": "Ed25519", "x": "x"
        }] })
            .to_string(),
        )
        .expect("okp")[0]
            .clone();
        assert!(okp.supports_algorithm(JwtAlgorithm::EdDsa));
        assert!(!okp.supports_algorithm(JwtAlgorithm::Es256));
    }

    #[test]
    fn validate_claims_builds_auth_info() {
        let config = config();
        let info = validate_claims(
            &claims_map(&valid_claims()),
            &config,
            1_900_000_000,
            "raw-token",
        )
        .expect("valid claims");
        assert_eq!(info.token_unique_id, "token-1");
        assert_eq!(info.user_id.as_deref(), Some("user-1"));
        assert_eq!(info.client_id.as_deref(), Some("client-1"));
        assert_eq!(
            info.scopes,
            Some(vec!["read".to_string(), "write".to_string()])
        );
        assert_eq!(
            info.audience,
            Some(Audience::Single("https://mcp.example.com/mcp".to_string()))
        );
        assert_eq!(
            info.expires_at,
            Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(2_000_000_000))
        );

        let mut claims = valid_claims();
        claims.as_object_mut().unwrap().remove("jti");
        claims.as_object_mut().unwrap().remove("scope");
        claims
            .as_object_mut()
            .unwrap()
            .insert("azp".to_string(), json!("azp-client"));
        let info = validate_claims(&claims_map(&claims), &config, 1_900_000_000, "raw-token")
            .expect("claims");
        assert!(info.token_unique_id.starts_with("sha256:"));
        assert_eq!(info.token_unique_id.len(), 7 + 64);
        assert!(!info.token_unique_id.contains("raw-token"));
        assert_eq!(info.token_unique_id, token_fingerprint("raw-token"));
        assert_eq!(info.client_id.as_deref(), Some("azp-client"));
        assert_eq!(info.scopes, None);
        assert!(info.has_all_scopes::<&str>(&[]));
    }

    #[test]
    fn validate_claims_accepts_array_audience_with_an_exact_match() {
        let config = config();
        let mut claims = valid_claims();
        claims.as_object_mut().unwrap().insert(
            "aud".to_string(),
            json!(["https://other.example.com", "https://mcp.example.com/mcp"]),
        );
        let info =
            validate_claims(&claims_map(&claims), &config, 1_900_000_000, "token").expect("claims");
        assert_eq!(
            info.audience,
            Some(Audience::Multiple(vec![
                "https://other.example.com".to_string(),
                "https://mcp.example.com/mcp".to_string()
            ]))
        );

        let mut wrong = valid_claims();
        wrong
            .as_object_mut()
            .unwrap()
            .insert("aud".to_string(), json!(["https://other.example.com"]));
        assert_eq!(
            validate_claims(&claims_map(&wrong), &config, 1_900_000_000, "token").err(),
            Some(JwtError::AudienceMismatch)
        );

        let mut empty = valid_claims();
        empty
            .as_object_mut()
            .unwrap()
            .insert("aud".to_string(), json!([]));
        assert_eq!(
            validate_claims(&claims_map(&empty), &config, 1_900_000_000, "token").err(),
            Some(JwtError::InvalidClaims("aud"))
        );
    }

    #[test]
    fn validate_claims_enforces_issuer_audience_and_expiration_boundaries() {
        let config = config();

        let mut wrong_issuer = valid_claims();
        wrong_issuer
            .as_object_mut()
            .unwrap()
            .insert("iss".to_string(), json!("https://evil.example.com"));
        assert_eq!(
            validate_claims(&claims_map(&wrong_issuer), &config, 1_900_000_000, "token").err(),
            Some(JwtError::IssuerMismatch)
        );

        let mut missing_issuer = valid_claims();
        missing_issuer.as_object_mut().unwrap().remove("iss");
        assert_eq!(
            validate_claims(
                &claims_map(&missing_issuer),
                &config,
                1_900_000_000,
                "token"
            )
            .err(),
            Some(JwtError::IssuerMismatch)
        );

        let mut missing_audience = valid_claims();
        missing_audience.as_object_mut().unwrap().remove("aud");
        assert_eq!(
            validate_claims(
                &claims_map(&missing_audience),
                &config,
                25_000_000_000,
                "token"
            )
            .err(),
            Some(JwtError::AudienceMismatch)
        );

        let mut missing_exp = valid_claims();
        missing_exp.as_object_mut().unwrap().remove("exp");
        assert_eq!(
            validate_claims(&claims_map(&missing_exp), &config, 1_900_000_000, "token").err(),
            Some(JwtError::InvalidClaims("exp"))
        );

        let mut expired = valid_claims();
        expired
            .as_object_mut()
            .unwrap()
            .insert("exp".to_string(), json!(1_000u64));
        assert!(validate_claims(
            &claims_map(&expired),
            &config,
            1_000 + config.leeway_secs - 1,
            "token"
        )
        .is_ok());
        assert_eq!(
            validate_claims(
                &claims_map(&expired),
                &config,
                1_000 + config.leeway_secs,
                "token"
            )
            .err(),
            Some(JwtError::TokenExpired)
        );

        let mut not_before = valid_claims();
        not_before
            .as_object_mut()
            .unwrap()
            .insert("nbf".to_string(), json!(1_000u64));
        assert!(validate_claims(
            &claims_map(&not_before),
            &config,
            1_000 - config.leeway_secs,
            "token"
        )
        .is_ok());
        assert_eq!(
            validate_claims(
                &claims_map(&not_before),
                &config,
                1_000 - config.leeway_secs - 1,
                "token"
            )
            .err(),
            Some(JwtError::TokenNotYetValid)
        );
    }

    #[test]
    fn validate_claims_rejects_malformed_optional_claim_types() {
        let config = config();
        for (claim, value) in [
            ("sub", json!(1)),
            ("scope", json!(["read"])),
            ("jti", json!(1)),
            ("client_id", json!(1)),
            ("iat", json!("now")),
            ("nbf", json!(1.5)),
        ] {
            let mut claims = valid_claims();
            claims
                .as_object_mut()
                .unwrap()
                .insert(claim.to_string(), value);
            assert_eq!(
                validate_claims(&claims_map(&claims), &config, 1_900_000_000, "token").err(),
                Some(JwtError::InvalidClaims(match claim {
                    "iat" => "iat",
                    "nbf" => "nbf",
                    other => other,
                }))
            );
        }
    }

    #[test]
    fn errors_map_to_generic_unauthorized_sdk_errors() {
        let error = SdkError::from(JwtError::InvalidSignature);
        assert_eq!(error.message, "Unauthorized: invalid token");
        assert_eq!(
            SdkError::from(JwtError::MissingBearerToken).message,
            "Unauthorized: missing or invalid bearer token"
        );
        assert_eq!(
            SdkError::from(JwtError::TokenExpired).message,
            "Unauthorized: token expired"
        );
        let config_error = SdkError::from(JwtError::InvalidConfig(
            "https://internal.example.com/secret".to_string(),
        ));
        assert_eq!(
            config_error.message,
            "Unauthorized: authentication is misconfigured"
        );
        assert!(!config_error.message.contains("internal"));
    }

    fn prefilled_verifier(
        config: JwtVerifierConfig,
        jwks: &Value,
        fetched_at: Option<Instant>,
    ) -> JwtVerifier {
        let verifier = JwtVerifier::new(config).expect("verifier");
        {
            let mut cache = lock_cache(&verifier.cache);
            cache.fetched_at = fetched_at;
            cache.keys = parse_jwks(&jwks.to_string())
                .expect("jwks")
                .into_iter()
                .map(Arc::new)
                .collect();
        }
        verifier
    }

    #[test]
    fn resolve_key_uses_fresh_cache_and_refuses_stale_or_missing_keys() {
        let jwks = json!({ "keys": [rsa_jwk("key-1")] });

        let fresh = prefilled_verifier(config(), &jwks, Some(Instant::now()));
        let key = block_on(fresh.resolve_key("key-1", JwtAlgorithm::Rs256))
            .expect("cached key")
            .key;
        assert_eq!(key.kid, "key-1");

        // A fresh cache without the requested kid triggers a refresh; on native
        // targets the fetch stub fails closed.
        assert_eq!(
            block_on(fresh.resolve_key("key-2", JwtAlgorithm::Rs256)).err(),
            Some(JwtError::UnsupportedRuntime)
        );
        // Repeat missing-kid lookup within the cooldown skips refreshing.
        assert_eq!(
            block_on(fresh.resolve_key("key-2", JwtAlgorithm::Rs256)).err(),
            Some(JwtError::KeyNotFound)
        );

        // Expired cache entries are never trusted when refresh fails or cools down.
        let stale_fetched_at = Instant::now().checked_sub(Duration::from_secs(10));
        let stale_config = JwtVerifierConfig {
            jwks_max_age_secs: 1,
            ..config()
        };
        let stale = prefilled_verifier(stale_config, &jwks, stale_fetched_at);
        assert_eq!(
            block_on(stale.resolve_key("key-1", JwtAlgorithm::Rs256)).err(),
            Some(JwtError::UnsupportedRuntime)
        );
        assert_eq!(
            block_on(stale.resolve_key("key-1", JwtAlgorithm::Rs256)).err(),
            Some(JwtError::JwksFetchFailed)
        );
    }

    #[test]
    fn jwks_refresh_cooldown_and_body_bounds_work() {
        let mut cache = JwksCache::default();
        let now = Instant::now();
        assert!(cache.can_attempt_refresh(now, 15));
        cache.last_refresh_attempt = Some(now);
        assert!(!cache.can_attempt_refresh(now, 15));
        assert!(cache.can_attempt_refresh(now, 0));

        assert_eq!(check_jwks_content_length(None), Ok(None));
        assert_eq!(check_jwks_content_length(Some("128")), Ok(Some(128)));
        assert_eq!(
            check_jwks_content_length(Some(&(MAX_JWKS_BODY_SIZE + 1).to_string())),
            Err(JwtError::JwksFetchFailed)
        );
        assert_eq!(check_jwks_content_length(Some("not-a-number")), Ok(None));

        let mut buf = Vec::new();
        assert!(append_bounded_jwks(&mut buf, &vec![b'a'; MAX_JWKS_BODY_SIZE]).is_ok());
        assert_eq!(
            append_bounded_jwks(&mut buf, b"b"),
            Err(JwtError::JwksFetchFailed)
        );
    }

    #[test]
    fn verify_token_never_accepts_a_signature_on_native_targets() {
        let jwks = json!({ "keys": [rsa_jwk("key-1")] });
        let verifier = prefilled_verifier(config(), &jwks, Some(Instant::now()));
        let token = token(&json!({ "alg": "RS256", "kid": "key-1" }), &valid_claims());
        assert_eq!(
            block_on(verifier.verify_token(&token)).err(),
            Some(JwtError::UnsupportedRuntime)
        );
    }

    #[test]
    fn authenticate_rejects_missing_authorization_header() {
        let verifier = JwtVerifier::new(config()).expect("verifier");
        let headers = HeaderMap::new();
        assert_eq!(
            block_on(verifier.authenticate(&headers)).err(),
            Some(JwtError::MissingBearerToken)
        );
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    const ISSUER: &str = "https://auth.example.com";
    const AUDIENCE: &str = "https://mcp.example.com/mcp";

    const CASES: &[(JwtAlgorithm, &str, &str)] = &[
    (JwtAlgorithm::Rs256, r#"{"kty":"RSA","n":"2xn09ylz4v42MJDt0957l7R1aZwYtoPcIIv1OHnZCBLq5OBzyElKxnndEIlAJ8cnMKpvgoGxm8cba-GbQdROewuzEGcOKuv2vAvGoHC4i0SyfKkyMo2TO-9kgyavSV3CY9l_A9bG8dtk4119qpKapozXzgPxJzckJ-D1M5uU-2XDx-78YVQn4J0NPd4qgXCrpVjApRIqlKqhl_vLaH1BOti-tTLJ7ZDxMhLls2vhhXS89N0zP5ytzfamPMUbMyt9D6eXtjebFLYRewNmlJy79jMJkR6iguPJhvDVrxClkOvx36a5ymV1w-NGU9DZ_umzFIYO_KvqbQ1GKw2nu26XQQ","e":"AQAB","kid":"rsa-key","use":"sig"}"#, "eyJhbGciOiJSUzI1NiIsImtpZCI6InJzYS1rZXkiLCJ0eXAiOiJKV1QifQ.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLVJTMjU2In0.qgV83aTsRNs3yGp_mceetsWX9idyS0mnLnnyr-Mkn_t0npCuz39B9Cr-QCageDEeV1iRPWrEGVYH09_HvYEWWoOo6owKyBDdaA9r4kC_Yv3uWMF6Ej4agHqgbM7hpAD7vgw5-42Bt7A4OcwAwoSH61v6BOAegGlJNSegfxRZafsdqKV9fnKQDGHYp7KVOnQ1XsCru618l5trYvk-v2-09ZCQcpAjLLThRrzrLeRjNY-S50mXcM7bPMz3T-iTheRfVtowVE9-E31ycIMal3gg3IJ_KE1D1oZiLtyvXqIuRSKLX_NlGo_tGkR9Beh3kQf5soxT0kmx0Imt-hTvNQxRGA"),
    (JwtAlgorithm::Rs384, r#"{"kty":"RSA","n":"2xn09ylz4v42MJDt0957l7R1aZwYtoPcIIv1OHnZCBLq5OBzyElKxnndEIlAJ8cnMKpvgoGxm8cba-GbQdROewuzEGcOKuv2vAvGoHC4i0SyfKkyMo2TO-9kgyavSV3CY9l_A9bG8dtk4119qpKapozXzgPxJzckJ-D1M5uU-2XDx-78YVQn4J0NPd4qgXCrpVjApRIqlKqhl_vLaH1BOti-tTLJ7ZDxMhLls2vhhXS89N0zP5ytzfamPMUbMyt9D6eXtjebFLYRewNmlJy79jMJkR6iguPJhvDVrxClkOvx36a5ymV1w-NGU9DZ_umzFIYO_KvqbQ1GKw2nu26XQQ","e":"AQAB","kid":"rsa-key","use":"sig"}"#, "eyJhbGciOiJSUzM4NCIsImtpZCI6InJzYS1rZXkiLCJ0eXAiOiJKV1QifQ.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLVJTMzg0In0.1j0vM_tk_z1Oba-bX7teLRe8mkTVggLD4B6lxaop1HrQQwB5tSY9Eo9O1zhW6zgo520d_X-GOCswNkPVdoyLlXcQvc-QGzDX4uMknBmTKpuwnJEPBW0AK9fQWSL76dWWw8tQoGyv3L3M0WyukxY0WwfO1mVbN0hFlQHTWPJpTAwfbKOtxEs7FIsT98VhB-d79pmaAqerGqiKCkSUSWVitwCg6dKXdkcqr5DwlKxDY4Xu_zmDPSDEnJTr6VB8Hci55KVoYpw20dphGgtdYMMBU0fyERAqrsZ0Z_mSTyYI66cR7lhA1UWJbCnFYKhP5BmGRj8RQqGxatJHOZEZ2Q3bIg"),
    (JwtAlgorithm::Rs512, r#"{"kty":"RSA","n":"2xn09ylz4v42MJDt0957l7R1aZwYtoPcIIv1OHnZCBLq5OBzyElKxnndEIlAJ8cnMKpvgoGxm8cba-GbQdROewuzEGcOKuv2vAvGoHC4i0SyfKkyMo2TO-9kgyavSV3CY9l_A9bG8dtk4119qpKapozXzgPxJzckJ-D1M5uU-2XDx-78YVQn4J0NPd4qgXCrpVjApRIqlKqhl_vLaH1BOti-tTLJ7ZDxMhLls2vhhXS89N0zP5ytzfamPMUbMyt9D6eXtjebFLYRewNmlJy79jMJkR6iguPJhvDVrxClkOvx36a5ymV1w-NGU9DZ_umzFIYO_KvqbQ1GKw2nu26XQQ","e":"AQAB","kid":"rsa-key","use":"sig"}"#, "eyJhbGciOiJSUzUxMiIsImtpZCI6InJzYS1rZXkiLCJ0eXAiOiJKV1QifQ.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLVJTNTEyIn0.QNm9ToH14fsh8thEVtduMU4eT-hAM1UHX2b6yvkVqTI0PYUyaC8WsjOBbeI85fzXT0NnQDxZtoctEbKtnyHTfOcIB6qnJdyGIe9ouQCP0-4npzMA6m98pWPUE7hST6UobrJN7WFXUUYTY-REHhTl9oEnxtSi6xsEVS6RHvCgGqjFJU519EsStdaT65H5fltLlOFOYkFjjlP8Q5TFWRodlWi286rL5D5PGkEHnF8SBIfBT_kizlPcRGJltKWe-4bJmmiE7rqJs51SltWAjg9h38pxDFBmDk4OoKwQC_Ud4kq-lIEHiNOB2_C9sQTmt3I_SVL_IhG2TtIRu5E2Tj5z6A"),
    (JwtAlgorithm::Ps256, r#"{"kty":"RSA","n":"2xn09ylz4v42MJDt0957l7R1aZwYtoPcIIv1OHnZCBLq5OBzyElKxnndEIlAJ8cnMKpvgoGxm8cba-GbQdROewuzEGcOKuv2vAvGoHC4i0SyfKkyMo2TO-9kgyavSV3CY9l_A9bG8dtk4119qpKapozXzgPxJzckJ-D1M5uU-2XDx-78YVQn4J0NPd4qgXCrpVjApRIqlKqhl_vLaH1BOti-tTLJ7ZDxMhLls2vhhXS89N0zP5ytzfamPMUbMyt9D6eXtjebFLYRewNmlJy79jMJkR6iguPJhvDVrxClkOvx36a5ymV1w-NGU9DZ_umzFIYO_KvqbQ1GKw2nu26XQQ","e":"AQAB","kid":"rsa-key","use":"sig"}"#, "eyJhbGciOiJQUzI1NiIsImtpZCI6InJzYS1rZXkiLCJ0eXAiOiJKV1QifQ.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLVBTMjU2In0.iJ6QAXxH_McyCjw06wNsrRqGGQEPzvuUCjyIsr7xeDxM8su2g0WWlvvyffB83dDVaRVpbBWZgANpFeLAq1fWyxcULPhpTrQ8yK3Gt7fZoFZsXZ66rkpmdmNSZVcXMZYu_WXpT1V7eJcJFdsAMHrGMKNpLo1lBmJ5Ug52apX0m1jTd8nnIrktvpGq_Au7ffgzdbYQwUm_zww9sKnLDX1AlQFA_c5SdJelT_Ctoo5ke19hLjxD0fB50MWug9dBYcoi3-g2l3mQDMCVrXwTGLgJX50YanNrZcNCN9TFXNW-4zZkJlPPzZ9erSMXZxVYxjgJdqilGEFJzYECAVfENdvx1A"),
    (JwtAlgorithm::Ps384, r#"{"kty":"RSA","n":"2xn09ylz4v42MJDt0957l7R1aZwYtoPcIIv1OHnZCBLq5OBzyElKxnndEIlAJ8cnMKpvgoGxm8cba-GbQdROewuzEGcOKuv2vAvGoHC4i0SyfKkyMo2TO-9kgyavSV3CY9l_A9bG8dtk4119qpKapozXzgPxJzckJ-D1M5uU-2XDx-78YVQn4J0NPd4qgXCrpVjApRIqlKqhl_vLaH1BOti-tTLJ7ZDxMhLls2vhhXS89N0zP5ytzfamPMUbMyt9D6eXtjebFLYRewNmlJy79jMJkR6iguPJhvDVrxClkOvx36a5ymV1w-NGU9DZ_umzFIYO_KvqbQ1GKw2nu26XQQ","e":"AQAB","kid":"rsa-key","use":"sig"}"#, "eyJhbGciOiJQUzM4NCIsImtpZCI6InJzYS1rZXkiLCJ0eXAiOiJKV1QifQ.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLVBTMzg0In0.FtgMISo5A1AaufcsonoiMVadQF3ms3zkcN3UXhOy0am4zeyyKCyu91Q4sWW6TK5yiGeuSWCmhcKfXQ9glphWbH5AWBRcv6O13TiV8CmLtDKBHs7PQI216M5Q7Gw6E32Cnt1VN9SAWQ3qEcJFMTv8UCdD7ZzN4wklWLsLsIDl7BAJw-cAgNk0PEgJflaOwSwAV2AFAygtyKD0qez9M-oxLmh12_qCWDcnLIWYO3F852_ta7YIqgbUUjeu9IMMOcGfgZ2JM9Ehv1WQAh2m5FBsy7NwQ9q3ULxHPBh5nQ0-Nlbz9xhIIOp2XE_PxDGViK0RaQ6BeihEpf0TqF_zeG7WyA"),
    (JwtAlgorithm::Ps512, r#"{"kty":"RSA","n":"2xn09ylz4v42MJDt0957l7R1aZwYtoPcIIv1OHnZCBLq5OBzyElKxnndEIlAJ8cnMKpvgoGxm8cba-GbQdROewuzEGcOKuv2vAvGoHC4i0SyfKkyMo2TO-9kgyavSV3CY9l_A9bG8dtk4119qpKapozXzgPxJzckJ-D1M5uU-2XDx-78YVQn4J0NPd4qgXCrpVjApRIqlKqhl_vLaH1BOti-tTLJ7ZDxMhLls2vhhXS89N0zP5ytzfamPMUbMyt9D6eXtjebFLYRewNmlJy79jMJkR6iguPJhvDVrxClkOvx36a5ymV1w-NGU9DZ_umzFIYO_KvqbQ1GKw2nu26XQQ","e":"AQAB","kid":"rsa-key","use":"sig"}"#, "eyJhbGciOiJQUzUxMiIsImtpZCI6InJzYS1rZXkiLCJ0eXAiOiJKV1QifQ.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLVBTNTEyIn0.1viPDvxVE8z8252Wey1_bPl52jbs4H3C9Eoi2bLZ1K3P5oTDxpM8FeFkD2QCkD4_DrC2YIk3yH_Q-m5H9Lrl9Vre7vIOm8Ws2ZyUTG4IVnjHci1Pmm9xSge9bJ3Rb1zLvrX4JEY20zIk2TuLAy3N9FwEZY2M2HN5edNSJrJyYTbRLtuqTuhDLlJOfmbauAYRYmc21mrS-f2WNUU4A8tINd__ftVqffJc6LOO6ykvA8hqr5rm87Fv_onoMySQ3RbLwLQWY04-iUrxv1NmIf4rngaau-L7FVr0JYlvnAFXNkHhLS3CGiyXCkWzPz-J3gSmcBeQB1qchRlaCTtsXIfOYw"),
    (JwtAlgorithm::Es256, r#"{"kty":"EC","crv":"P-256","x":"t3AMPP1w6wQJGXHbHoccr-NTzt0a0d2z4pyXPdrO2kI","y":"VCyWFLCOrfTIKA3Oo4FIIGbbXoIn5mgcTTwZNMMV_mg","kid":"ec256-key","use":"sig"}"#, "eyJhbGciOiJFUzI1NiIsImtpZCI6ImVjMjU2LWtleSIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLUVTMjU2In0.DvGvZ-kMp6HQWC3xlfdlFWg_JQhtgSF0hzMMewWQL628u6d-eeTKIsjH9ZO5z7tujuHf9PaNswjyQgiNgFx6aQ"),
    (JwtAlgorithm::Es384, r#"{"kty":"EC","crv":"P-384","x":"oCfmA7Fw41I2PnDjaG1uaZvF6npMfWExNfaE8yFgNEIMALV1xftNPDRCeBth1dMV","y":"ciJBOeVe9DIeo1WJ5Bfepx2Dlbzu3lWN9VtEyL8rmvLoVNYrl33YTzRwtZUKyids","kid":"ec384-key","use":"sig"}"#, "eyJhbGciOiJFUzM4NCIsImtpZCI6ImVjMzg0LWtleSIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLUVTMzg0In0.3XE4lJ-DuaRad3f0jNd6OsLhC2epNPiJ2xJfMsVhOlXkbuWu5FrQlyLJ6ahNU9461OJZe27SZbpaMFT-pH5PmBES2f4D2yTqMJJ6dLm6K7KdvCJyo5TKA4hru79aroqX"),
    (JwtAlgorithm::EdDsa, r#"{"kty":"OKP","crv":"Ed25519","x":"ZwiihEkxB4a7777u7Od2NxfyNGUvZXpMnjXQ4DuqZwY","kid":"ed-key","use":"sig"}"#, "eyJhbGciOiJFZERTQSIsImtpZCI6ImVkLWtleSIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJhdWQiOiJodHRwczovL21jcC5leGFtcGxlLmNvbS9tY3AiLCJleHAiOjQxMDI0NDQ4MDAsInN1YiI6InVzZXItMSIsImNsaWVudF9pZCI6ImNsaWVudC0xIiwic2NvcGUiOiJyZWFkIHdyaXRlIiwianRpIjoianRpLUVkRFNBIn0.ATp8p5yzT7nLDAmOLyFoRMaA_jtiBNLEMKE5LJrgkNxJXkNv2jOzFWiq9txEVsQOsf80zc3foFIyvIp5xi6GAg"),
    ];

    fn verifier_for(jwk: &str) -> JwtVerifier {
        let verifier = JwtVerifier::new(JwtVerifierConfig::new(
            "https://auth.example.com/.well-known/jwks.json",
            ISSUER,
            [AUDIENCE],
        ))
        .expect("verifier");
        let jwks = format!(r#"{{"keys":[{jwk}]}}"#);
        {
            let mut cache = lock_cache(&verifier.cache);
            cache.fetched_at = Some(Instant::now());
            cache.keys = parse_jwks(&jwks)
                .expect("jwks")
                .into_iter()
                .map(Arc::new)
                .collect();
        }
        verifier
    }

    #[wasm_bindgen_test]
    async fn web_crypto_verifies_all_supported_algorithms() {
        for (alg, jwk, token) in CASES {
            let verifier = verifier_for(jwk);
            let info = verifier
                .verify_token(token)
                .await
                .unwrap_or_else(|error| panic!("{alg:?} failed: {error}"));
            assert_eq!(info.user_id.as_deref(), Some("user-1"));
            assert_eq!(info.client_id.as_deref(), Some("client-1"));
            assert_eq!(
                info.scopes,
                Some(vec!["read".to_owned(), "write".to_owned()])
            );
            assert_eq!(info.token_unique_id, format!("jti-{}", alg.as_str()));
        }
    }

    #[wasm_bindgen_test]
    async fn web_crypto_rejects_tampered_payload_and_signature() {
        let (_, jwk, token) = CASES[0];
        let verifier = verifier_for(jwk);
        let segments: Vec<&str> = token.split('.').collect();
        let mut claims: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(segments[1]).expect("claims"))
                .expect("claims json");
        claims["sub"] = Value::String("attacker".to_owned());
        let forged = format!(
            "{}.{}.{}",
            segments[0],
            URL_SAFE_NO_PAD.encode(claims.to_string()),
            segments[2]
        );
        assert_eq!(
            verifier.verify_token(&forged).await.err(),
            Some(JwtError::InvalidSignature)
        );

        let mut signature = URL_SAFE_NO_PAD.decode(segments[2]).expect("signature");
        signature[0] ^= 0x01;
        let forged_signature = format!(
            "{}.{}.{}",
            segments[0],
            segments[1],
            URL_SAFE_NO_PAD.encode(signature)
        );
        assert_eq!(
            verifier.verify_token(&forged_signature).await.err(),
            Some(JwtError::InvalidSignature)
        );
    }

    #[wasm_bindgen_test]
    async fn web_crypto_rejects_wrong_key_type_and_malformed_ecdsa_signature() {
        let ec_jwk =
            parse_jwks(&format!(r#"{{"keys":[{}]}}"#, CASES[6].1)).expect("ec key")[0].clone();
        assert_eq!(
            verify_signature(JwtAlgorithm::Es256, &ec_jwk, b"input", b"short", None).await,
            Err(JwtError::InvalidSignature)
        );

        let rsa_jwk =
            parse_jwks(&format!(r#"{{"keys":[{}]}}"#, CASES[0].1)).expect("rsa key")[0].clone();
        assert_eq!(
            verify_signature(JwtAlgorithm::Rs256, &ec_jwk, b"input", &[0; 256], None).await,
            Err(JwtError::JwksInvalid)
        );
        assert_eq!(
            verify_signature(JwtAlgorithm::EdDsa, &rsa_jwk, b"input", &[0; 64], None).await,
            Err(JwtError::JwksInvalid)
        );
    }
}
