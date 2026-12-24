// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Bearer authentication: generic OIDC/JWT verification against a configured
//! issuer, JWKS, and audience, followed by DB-backed principal resolution and
//! authorization context extraction (admin claim or org-scoped grants).

mod middleware;

pub(crate) mod verifier;

use cherry_core::AuthService;
use std::sync::Arc;

use crate::error::Context;
use crate::result::Result;
use crate::settings::AuthSettings;

pub use middleware::{
    AdminContext, AuthContext, PrincipalContext, ScopeDenied, ScopedContext, require_auth,
};

pub use verifier::{TokenVerifier, VerifyError};

/// Shared authentication state: the token verifier and auth service.
#[derive(Clone)]
pub struct AuthState {
    /// The token verifier over the configured issuer/JWKS/audience.
    pub verifier: Arc<TokenVerifier>,
    /// The v1 auth service (shared with `V1Services`).
    pub service: Arc<AuthService>,
}

impl AuthState {
    /// Fetch the JWKS and build the auth state from configuration.
    ///
    /// # Errors
    ///
    /// Returns an error when the configured issuer/audience is empty, the JWKS
    /// URL is invalid or unreachable, or its document is malformed.
    pub async fn new(config: &AuthSettings, service: Arc<AuthService>) -> Result<Arc<Self>> {
        let settings = config.validate().context("invalid auth configuration")?;

        let verifier = TokenVerifier::fetch(settings)
            .await
            .context("loading the JWKS")?;

        Ok(Arc::new(Self {
            verifier: Arc::new(verifier),
            service,
        }))
    }

    /// Build auth state with an injected JWKS, for tests that exercise the
    /// real verifier without a network JWKS endpoint.
    ///
    /// # Errors
    ///
    /// Returns an error when the auth configuration is invalid.
    pub async fn with_jwks(
        config: &AuthSettings,
        service: Arc<AuthService>,
        jwks: jsonwebtoken::jwk::JwkSet,
    ) -> Result<Arc<Self>> {
        let settings = config.validate().context("invalid auth configuration")?;

        Ok(Arc::new(Self {
            verifier: Arc::new(TokenVerifier::from_jwks(settings, jwks)),
            service,
        }))
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use cherry_core::auth::Subject;
    use cherry_core::{ServicesArgs, create_services};
    use cherry_render::AiConfig;
    use jsonwebtoken::jwk::JwkSet;
    use secrecy::SecretString;
    use std::time::Duration;
    use url::Url;

    fn service() -> Arc<AuthService> {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(100))
            .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
            .unwrap();

        create_services(
            ServicesArgs {
                encryption_key: SecretString::from("test-encryption-key"),
                ai: AiConfig {
                    base_url: "http://127.0.0.1:1".to_owned(),
                    api_key: SecretString::from("test-api-key"),
                    model: "test-model".to_owned(),
                    provider_name: "test".to_owned(),
                },
                max_attempts: None,
            },
            pool,
        )
        .unwrap()
        .v1
        .auth
    }

    fn settings() -> AuthSettings {
        AuthSettings {
            issuer: "https://issuer.test".to_owned(),
            api_url: "http://api.test".to_owned(),
            jwks_url: Url::parse("https://issuer.test/jwks").unwrap(),
            audience: "cherry-test".to_owned(),
            admin_subject: Subject::try_from("admin-subject").unwrap(),
        }
    }

    #[tokio::test]
    async fn with_jwks_builds_state_and_validates_configuration() {
        let service = service();
        let config = settings();

        let state = AuthState::with_jwks(&config, service.clone(), JwkSet { keys: vec![] })
            .await
            .unwrap();

        assert!(Arc::ptr_eq(&state.service, &service));

        let mut invalid = settings();

        invalid.issuer.clear();

        assert!(
            AuthState::with_jwks(&invalid, service, JwkSet { keys: vec![] })
                .await
                .is_err()
        );
    }
}
