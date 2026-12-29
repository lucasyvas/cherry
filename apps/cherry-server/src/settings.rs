// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Server configuration: the HTTP transport plus cherry-core's shared settings.
//! Values come from the process environment — moon populates it from the
//! workspace `.env` via `options.envFile` on the server tasks (see `moon.yml`);
//! there are no in-code defaults.

use cherry_core::auth::Subject;
use serde::Deserialize;
use url::Url;

use crate::api::v1::auth::verifier::VerifierSettings;
use crate::error::{Context, Error};
use crate::result::Result;

/// The HTTP-only transport settings.
#[derive(Debug, Clone, Deserialize)]
struct Http {
    /// HTTP bind host.
    host: String,
    /// HTTP bind port.
    port: u16,
}

/// Authentication configuration: one trusted issuer per deployment. All
/// fields, including the admin-bootstrap subject, are required.
#[derive(Debug, Clone)]
pub struct AuthSettings {
    /// Expected token issuer (`CHERRY_AUTH_ISSUER`).
    pub issuer: String,
    /// Zitadel API base (`CHERRY_AUTH_API_URL`).
    pub api_url: String,
    /// JWKS endpoint (`CHERRY_AUTH_JWKS_URL`).
    pub jwks_url: Url,
    /// Expected token audience (`CHERRY_AUTH_AUDIENCE`).
    pub audience: String,
    /// External subject granted the persistent `admin` claim and default-org
    /// `org_admin` policy on startup (`CHERRY_AUTH_ADMIN_SUBJECT`).
    pub admin_subject: Subject,
}

impl AuthSettings {
    /// Convert to the verifier's string-based settings.
    pub(crate) fn validate(&self) -> Result<VerifierSettings> {
        if self.issuer.trim().is_empty() {
            return Err(Error::msg("CHERRY_AUTH_ISSUER must not be empty"));
        }

        if self.api_url.trim().is_empty() {
            return Err(Error::msg("CHERRY_AUTH_API_URL must not be empty"));
        }

        if self.audience.trim().is_empty() {
            return Err(Error::msg("CHERRY_AUTH_AUDIENCE must not be empty"));
        }

        Ok(VerifierSettings {
            issuer: self.issuer.clone(),
            jwks_url: self.jwks_url.to_string(),
            audience: self.audience.clone(),
        })
    }
}

/// The raw environment shape for auth variables (`CHERRY_AUTH_*`).
#[derive(Debug, Clone, Deserialize)]
struct AuthEnv {
    auth_issuer: String,
    auth_api_url: String,
    auth_jwks_url: String,
    auth_audience: String,
    auth_admin_subject: String,
}

/// Runtime configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// HTTP bind host.
    pub host: String,
    /// HTTP bind port.
    pub port: u16,
    /// The shared app settings (database, secrets key, AI provider).
    pub core: cherry_core::Settings,
    /// Bearer-token verification and user resolution settings.
    pub auth: AuthSettings,
}

/// Load configuration from the (moon-provided) process environment. A missing
/// variable fails boot — config errors are loud.
pub fn load() -> Result<Config> {
    let http: Http = cherry_core::config::from_env().context("invalid HTTP configuration")?;
    let core = cherry_core::config::settings().context("invalid core configuration")?;

    let auth_env: AuthEnv =
        cherry_core::config::from_env().context("invalid auth configuration")?;

    let jwks_url =
        Url::parse(&auth_env.auth_jwks_url).context("CHERRY_AUTH_JWKS_URL must be a valid URL")?;

    let admin_subject = Subject::try_from(auth_env.auth_admin_subject)
        .context("CHERRY_AUTH_ADMIN_SUBJECT is invalid")?;

    let auth = AuthSettings {
        issuer: auth_env.auth_issuer,
        api_url: auth_env.auth_api_url,
        jwks_url,
        audience: auth_env.auth_audience,
        admin_subject,
    };

    auth.validate()?;

    Ok(Config {
        host: http.host,
        port: http.port,
        core,
        auth,
    })
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    fn settings() -> AuthSettings {
        AuthSettings {
            issuer: "http://issuer".to_owned(),
            api_url: "http://api".to_owned(),
            jwks_url: Url::parse("http://issuer/jwks").unwrap(),
            audience: "audience".to_owned(),
            admin_subject: Subject::try_from("admin").unwrap(),
        }
    }

    #[test]
    fn validates_required_auth_values() {
        let valid = settings().validate().unwrap();

        assert_eq!(valid.issuer, "http://issuer");
        assert_eq!(valid.audience, "audience");

        for mutate in [
            (|s: &mut AuthSettings| s.issuer = " ".to_owned()) as fn(&mut AuthSettings),
            |s| s.api_url = " ".to_owned(),
            |s| s.audience = " ".to_owned(),
        ] {
            let mut value = settings();
            mutate(&mut value);
            assert!(value.validate().is_err());
        }
    }
}
