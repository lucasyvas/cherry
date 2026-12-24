// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Generic JWT verification over a JWKS document. No provider-specific
//! claims are required — only standard `iss`, `aud`, `exp`, and `sub`, with
//! asymmetric signature algorithms. JWKS fetching, caching, and HTTP
//! cache-control refresh are handled by `jsonwebtoken-jwks-cache`.

use ::jsonwebtoken::jwk::{AlgorithmParameters, Jwk, JwkSet, KeyAlgorithm, PublicKeyUse};
use ::jsonwebtoken::{Algorithm, AlgorithmFamily, DecodingKey, Validation, decode, decode_header};
use cherry_core::auth::Subject;
use jsonwebtoken_jwks_cache::{CachedJWKS, TimeoutSpec};
use serde::Deserialize;
use std::error::Error as StdError;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use url::Url;

/// Token verification failures.
#[derive(Debug, Error)]
pub enum VerifyError {
    /// The token was missing, malformed, expired, or failed a claim/algorithm
    /// check.
    #[error("invalid bearer token")]
    Invalid,
    /// The JWKS could not be fetched or refreshed.
    #[error("the token verification keys are unavailable")]
    Unavailable(#[source] Arc<dyn StdError + Send + Sync>),
}

/// The validated auth configuration used by the verifier.
#[derive(Debug, Clone)]
pub struct VerifierSettings {
    /// Expected `iss` claim.
    pub issuer: String,
    /// JWKS endpoint URL.
    pub jwks_url: String,
    /// Expected audience value in `aud`.
    pub audience: String,
}

#[derive(Debug, Deserialize)]
struct Claims {
    sub: String,
}

/// How long before the HTTP cache expiry the JWKS is refreshed in the
/// background. Must exceed [`JWKS_TIMEOUT`]`s deadline.
const JWKS_UPDATE_PERIOD: Duration = Duration::from_secs(60);

/// Bounds on each JWKS fetch so an unavailable issuer cannot stall requests.
fn jwks_timeout() -> TimeoutSpec {
    TimeoutSpec {
        retries: 2,
        retry_after: Duration::from_secs(10),
        backoff: Duration::from_secs(1),
        deadline: Duration::from_secs(30),
    }
}

/// Where verification keys come from: a cached remote JWKS in production, or
/// a fixed set injected by tests.
enum KeySource {
    Cached(CachedJWKS),
    Static(JwkSet),
}

/// The JWT verifier, holding the cached JWKS used to validate signatures.
pub struct TokenVerifier {
    settings: VerifierSettings,
    keys: KeySource,
}

impl TokenVerifier {
    /// Build a verifier by loading the JWKS through the caching client.
    ///
    /// # Errors
    ///
    /// Returns an error if the JWKS URL is invalid, cannot be fetched or
    /// parsed, or contains no usable keys.
    pub async fn fetch(settings: VerifierSettings) -> crate::result::Result<Self> {
        let url = Url::parse(&settings.jwks_url).map_err(FetchError::Url)?;

        let cache = CachedJWKS::new(url, JWKS_UPDATE_PERIOD, jwks_timeout())
            .map_err(|err| FetchError::Client(Box::new(err)))?;

        let jwks = cache
            .get()
            .await
            .map_err(|err| FetchError::Cache(Box::new(err)))?;

        if !has_usable_key(&jwks) {
            return Err(FetchError::NoUsableKeys.into());
        }

        Ok(Self {
            settings,
            keys: KeySource::Cached(cache),
        })
    }

    /// Build a verifier with an injected JWKS (for tests).
    pub fn from_jwks(settings: VerifierSettings, jwks: JwkSet) -> Self {
        Self {
            settings,
            keys: KeySource::Static(jwks),
        }
    }

    /// Verify a raw bearer token and return its parsed subject.
    ///
    /// # Errors
    ///
    /// Returns [`VerifyError::Invalid`] for any signature/claim failure and
    /// [`VerifyError::Unavailable`] when the cached JWKS cannot be fetched.
    pub async fn verify(&self, token: &str) -> Result<Subject, VerifyError> {
        let header = decode_header(token).map_err(|_| VerifyError::Invalid)?;

        if !is_allowed_algorithm(header.alg) {
            return Err(VerifyError::Invalid);
        }

        let jwks = match &self.keys {
            KeySource::Static(jwks) => jwks.clone(),

            KeySource::Cached(cache) => cache
                .get()
                .await
                .map_err(|err| VerifyError::Unavailable(Arc::new(err)))?,
        };

        match verify_with(&jwks, &header, token, &self.settings) {
            Ok(Some(subject)) => Ok(subject),
            Ok(None) | Err(VerifyError::Invalid) => Err(VerifyError::Invalid),
            Err(err) => Err(err),
        }
    }
}

/// Whether a JWKS contains at least one supported public signature key.
fn has_usable_key(jwks: &JwkSet) -> bool {
    jwks.keys.iter().any(is_supported_key)
}

/// Try to verify `token` against the current JWKS. Returns `Ok(None)` when no
/// key matches the token header (the caller refreshes), `Err(Invalid)` when a
/// matching key exists but verification/claims fail.
fn verify_with(
    jwks: &JwkSet,
    header: &::jsonwebtoken::Header,
    token: &str,
    settings: &VerifierSettings,
) -> Result<Option<Subject>, VerifyError> {
    let mut candidates = jwks.keys.iter().filter(|key| key_matches(key, header));

    let Some(first) = candidates.next() else {
        return Ok(None);
    };

    for jwk in std::iter::once(first).chain(candidates) {
        let key = match DecodingKey::from_jwk(jwk) {
            Ok(key) => key,
            Err(_) => continue,
        };

        let mut validation = Validation::new(header.alg);

        validation.set_issuer(&[settings.issuer.as_str()]);
        validation.set_audience(&[settings.audience.as_str()]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        validation.validate_nbf = true;

        let data = match decode::<Claims>(token, &key, &validation) {
            Ok(data) => data,
            Err(_) => continue,
        };

        let subject = Subject::try_from(data.claims.sub).map_err(|_| VerifyError::Invalid)?;

        return Ok(Some(subject));
    }

    Err(VerifyError::Invalid)
}

/// Only asymmetric signature algorithms are accepted; HMAC (`HS*`) and
/// `none` are never allowed for bearer tokens.
fn is_allowed_algorithm(algorithm: Algorithm) -> bool {
    matches!(
        algorithm,
        Algorithm::RS256
            | Algorithm::RS384
            | Algorithm::RS512
            | Algorithm::PS256
            | Algorithm::PS384
            | Algorithm::PS512
            | Algorithm::ES256
            | Algorithm::ES384
            | Algorithm::EdDSA
    )
}

/// Whether a JWK is a usable public signature key (not an HMAC or encryption
/// key).
fn is_supported_key(jwk: &Jwk) -> bool {
    if matches!(jwk.algorithm, AlgorithmParameters::OctetKey(_)) {
        return false;
    }

    !matches!(jwk.common.public_key_use, Some(PublicKeyUse::Encryption))
}

/// Whether a JWK applies to the token's header (`kid`, `alg`, and key type).
fn key_matches(jwk: &Jwk, header: &::jsonwebtoken::Header) -> bool {
    if !is_supported_key(jwk) {
        return false;
    }

    if let Some(kid) = header.kid.as_deref()
        && jwk.common.key_id.as_deref() != Some(kid)
    {
        return false;
    }

    // `jsonwebtoken` already owns the algorithm conversions; a key declaring
    // `alg` is only usable for that exact token algorithm.
    if let Some(key_algorithm) = jwk.common.key_algorithm {
        return key_algorithm == KeyAlgorithm::from(header.alg);
    }

    // Without a declared `alg`, the key type must still be compatible with the
    // token's algorithm family.
    match &jwk.algorithm {
        AlgorithmParameters::RSA(_) => header.alg.family() == AlgorithmFamily::Rsa,
        AlgorithmParameters::EllipticCurve(_) => header.alg.family() == AlgorithmFamily::Ec,
        AlgorithmParameters::OctetKeyPair(_) => header.alg.family() == AlgorithmFamily::Ed,
        _ => false,
    }
}

/// A JWKS setup or fetch failure.
#[derive(Debug, Error)]
enum FetchError {
    /// The configured JWKS URL could not be parsed.
    #[error("invalid JWKS URL: {0}")]
    Url(#[source] url::ParseError),
    /// Building the HTTP client failed.
    #[error("building the JWKS client: {0}")]
    Client(#[source] Box<dyn StdError + Send + Sync>),
    /// The cached JWKS request failed or timed out.
    #[error("fetching JWKS: {0}")]
    Cache(#[source] Box<dyn StdError + Send + Sync>),
    /// The document contained no usable public signature keys.
    #[error("JWKS contains no usable keys")]
    NoUsableKeys,
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use ed25519_dalek::{Signer, SigningKey};

    use jsonwebtoken::jwk::{
        AlgorithmParameters, CommonParameters, EllipticCurve, Jwk, JwkSet, KeyAlgorithm,
        OctetKeyPairParameters, OctetKeyPairType,
    };

    use serde_json::{Value, json};
    use std::time::{SystemTime, UNIX_EPOCH};

    const ISSUER: &str = "https://issuer.test";
    const AUDIENCE: &str = "cherry-test";
    const KID: &str = "test-ed25519-key";

    fn verifier(kid: &str) -> TokenVerifier {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let x = URL_SAFE_NO_PAD.encode(key.verifying_key().to_bytes());

        let jwks = JwkSet {
            keys: vec![Jwk {
                common: CommonParameters {
                    key_algorithm: Some(KeyAlgorithm::EdDSA),
                    key_id: Some(kid.to_owned()),
                    ..Default::default()
                },
                algorithm: AlgorithmParameters::OctetKeyPair(OctetKeyPairParameters {
                    key_type: OctetKeyPairType::OctetKeyPair,
                    curve: EllipticCurve::Ed25519,
                    x,
                }),
            }],
        };

        TokenVerifier::from_jwks(
            VerifierSettings {
                issuer: ISSUER.to_owned(),
                jwks_url: "http://127.0.0.1:9/jwks".to_owned(),
                audience: AUDIENCE.to_owned(),
            },
            jwks,
        )
    }

    fn now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    fn sign(payload: Value, header_kid: &str) -> String {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let header = json!({ "alg": "EdDSA", "typ": "JWT", "kid": header_kid });

        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(payload.to_string())
        );

        let signature = key.sign(input.as_bytes());

        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    fn payload(subject: &str, issuer: &str, audience: &str, expires_in: i64) -> Value {
        let now = now();

        json!({
            "iss": issuer,
            "sub": subject,
            "aud": audience,
            "iat": now,
            "nbf": now - 5,
            "exp": now + expires_in,
        })
    }

    #[tokio::test]
    async fn verifies_valid_tokens_and_ignores_extra_claims() {
        let verifier = verifier(KID);

        let mut claims = payload("user-1", ISSUER, AUDIENCE, 3600);
        claims["admin"] = json!(true);
        claims["role"] = json!("admin");

        let subject = verifier.verify(&sign(claims, KID)).await.unwrap();

        assert_eq!(subject.as_str(), "user-1");
    }

    #[tokio::test]
    async fn rejects_bad_claim_values_and_signatures() {
        let verifier = verifier(KID);

        let cases = [
            (
                "wrong issuer",
                sign(payload("user-1", "https://wrong", AUDIENCE, 3600), KID),
            ),
            (
                "wrong audience",
                sign(payload("user-1", ISSUER, "wrong", 3600), KID),
            ),
            (
                "expired",
                sign(payload("user-1", ISSUER, AUDIENCE, -3600), KID),
            ),
        ];

        for (name, token) in cases {
            assert!(
                matches!(verifier.verify(&token).await, Err(VerifyError::Invalid)),
                "case {name} was accepted"
            );
        }

        // A valid signature from a different key must be rejected.
        let mut token = sign(payload("user-1", ISSUER, AUDIENCE, 3600), KID);
        let last = token.pop().unwrap();

        token.push(if last == 'A' { 'B' } else { 'A' });

        assert!(matches!(
            verifier.verify(&token).await,
            Err(VerifyError::Invalid)
        ));
    }

    #[tokio::test]
    async fn rejects_unknown_kid_missing_subject_and_disallowed_algorithms() {
        let verifier = verifier(KID);

        let unknown_kid = sign(payload("user-1", ISSUER, AUDIENCE, 3600), "unknown");

        assert!(matches!(
            verifier.verify(&unknown_kid).await,
            Err(VerifyError::Invalid)
        ));

        let mut missing_subject = payload("user-1", ISSUER, AUDIENCE, 3600);
        missing_subject.as_object_mut().unwrap().remove("sub");

        assert!(matches!(
            verifier.verify(&sign(missing_subject, KID)).await,
            Err(VerifyError::Invalid)
        ));

        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(payload("user-1", ISSUER, AUDIENCE, 3600).to_string());
        let hmac = format!("{header}.{payload}.signature");

        assert!(matches!(
            verifier.verify(&hmac).await,
            Err(VerifyError::Invalid)
        ));

        assert!(matches!(
            verifier.verify("not-a-jwt").await,
            Err(VerifyError::Invalid)
        ));

        assert!(matches!(
            verifier.verify("").await,
            Err(VerifyError::Invalid)
        ));
    }

    #[tokio::test]
    async fn fetch_rejects_invalid_urls_and_documents_without_usable_keys() {
        let invalid = TokenVerifier::fetch(VerifierSettings {
            issuer: ISSUER.to_owned(),
            jwks_url: "not a url".to_owned(),
            audience: AUDIENCE.to_owned(),
        })
        .await;

        assert!(invalid.is_err());

        let jwks = json!({"keys": []}).to_string();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0_u8; 4096];
            let _ = stream.read(&mut buffer);
            write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{jwks}", jwks.len()).unwrap();
        });

        let empty = TokenVerifier::fetch(VerifierSettings {
            issuer: ISSUER.to_owned(),
            jwks_url: format!("http://{address}/jwks"),
            audience: AUDIENCE.to_owned(),
        })
        .await;

        server.join().unwrap();

        assert!(empty.is_err());
    }
    #[tokio::test]
    async fn rejects_unsupported_key_material_and_key_shapes() {
        let settings = VerifierSettings {
            issuer: ISSUER.to_owned(),
            jwks_url: "http://127.0.0.1:9/jwks".to_owned(),
            audience: AUDIENCE.to_owned(),
        };

        let base = verifier(KID);

        let KeySource::Static(jwks) = &base.keys else {
            unreachable!()
        };

        let good = jwks.keys[0].clone();

        let oct = serde_json::from_value::<Jwk>(json!({"kty": "oct", "k": "AQAB"})).unwrap();
        assert!(!is_supported_key(&oct));

        let mut encryption = good.clone();
        encryption.common.public_key_use = Some(jsonwebtoken::jwk::PublicKeyUse::Encryption);

        assert!(!is_supported_key(&encryption));

        assert!(!key_matches(
            &encryption,
            &jsonwebtoken::Header::new(Algorithm::EdDSA)
        ));

        let rsa =
            serde_json::from_value::<Jwk>(json!({"kty": "RSA", "n": "AQAB", "e": "AQAB"})).unwrap();

        assert!(!key_matches(
            &rsa,
            &jsonwebtoken::Header::new(Algorithm::EdDSA)
        ));

        let mut wrong_header = jsonwebtoken::Header::new(Algorithm::RS256);
        wrong_header.kid = Some(KID.to_owned());

        assert!(!key_matches(&good, &wrong_header));

        let mut bad = good;

        if let AlgorithmParameters::OctetKeyPair(ref mut params) = bad.algorithm {
            params.x = "!!!".to_owned();
        }

        let bad_verifier = TokenVerifier::from_jwks(settings, JwkSet { keys: vec![bad] });
        let token = sign(payload("user-1", ISSUER, AUDIENCE, 3600), KID);

        assert!(matches!(
            bad_verifier.verify(&token).await,
            Err(VerifyError::Invalid)
        ));
    }
}
