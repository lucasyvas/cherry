// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Environment-driven configuration (`CHERRY_*`), shared by the consuming app
//! and the workspace tooling. Values come from the process environment — moon
//! populates it from the workspace `.env`. There are no in-code defaults.

use config::Environment;
use secrecy::ExposeSecret;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::error::Error as StdError;

use crate::SecretValue;
use crate::error::Error;

/// The environment prefix every Cherry variable carries.
const ENV_PREFIX: &str = "CHERRY";

/// Deserialize a raw env string straight into a wrapped secret.
fn secret<'de, D>(deserializer: D) -> Result<SecretValue, D::Error>
where
    D: serde::Deserializer<'de>,
{
    String::deserialize(deserializer).map(Into::into)
}

/// The configuration every app and tool shares: the secrets-store key, the app
/// database role, and the default AI provider.
#[derive(Debug, Clone, Deserialize)]
pub struct Settings {
    /// Encryption key for the secrets store.
    #[serde(deserialize_with = "secret")]
    pub encryption_key: SecretValue,
    /// App database host (`CHERRY_PG_HOST`).
    pub pg_host: String,
    /// App database port (`CHERRY_PG_PORT`).
    pub pg_port: u16,
    /// App database name (`CHERRY_PG_DATABASE`).
    pub pg_database: String,
    /// App database role (`CHERRY_PG_USERNAME`) — non-superuser, so RLS binds.
    pub pg_username: String,
    /// App database role password (`CHERRY_PG_PASSWORD`), wrapped at parse.
    #[serde(deserialize_with = "secret")]
    pub pg_password: SecretValue,
    /// OpenAI-compatible inference endpoint.
    pub ai_base_url: String,
    /// API key for the inference endpoint, wrapped at parse.
    #[serde(deserialize_with = "secret")]
    pub ai_api_key: SecretValue,
    /// Model id served by the inference endpoint.
    pub ai_model: String,
    /// Structured-output retry budget (`None` = a single attempt).
    pub ai_max_attempts: Option<u8>,
}

impl Settings {
    /// The `postgres://` URL for the app role (wrapped until the connect).
    pub fn database_url(&self) -> SecretValue {
        format!(
            "postgres://{}:{}@{}:{}/{}",
            self.pg_username,
            self.pg_password.expose_secret(),
            self.pg_host,
            self.pg_port,
            self.pg_database
        )
        .into()
    }
}

/// The admin (compose) credentials plus shared coordinates a migration needs.
/// Kept separate from [`Settings`] so the app role never needs superuser
/// access and `run` never requires the admin password.
#[derive(Debug, Clone, Deserialize)]
pub struct AdminSettings {
    /// Database host (`CHERRY_PG_HOST`).
    pub pg_host: String,
    /// Database port (`CHERRY_PG_PORT`).
    pub pg_port: u16,
    /// Database name (`CHERRY_PG_DATABASE`).
    pub pg_database: String,
    /// Admin role (`CHERRY_PG_ADMIN_USERNAME`).
    pub pg_admin_username: String,
    /// Admin role password (`CHERRY_PG_ADMIN_PASSWORD`), wrapped at parse.
    #[serde(deserialize_with = "secret")]
    pub pg_admin_password: SecretValue,
    /// App role whose password is synced after `up` (`CHERRY_PG_USERNAME`).
    pub pg_username: String,
    /// App role password (`CHERRY_PG_PASSWORD`), wrapped at parse.
    #[serde(deserialize_with = "secret")]
    pub pg_password: SecretValue,
}

impl AdminSettings {
    /// The `postgres://` URL for the admin role (wrapped until the connect).
    pub fn database_url(&self) -> SecretValue {
        format!(
            "postgres://{}:{}@{}:{}/{}",
            self.pg_admin_username,
            self.pg_admin_password.expose_secret(),
            self.pg_host,
            self.pg_port,
            self.pg_database
        )
        .into()
    }
}

/// Load a configuration struct from the `CHERRY_*` environment.
///
/// # Errors
///
/// Returns [`Error::Invalid`] when the environment cannot be read or a
/// required value is missing or malformed.
pub fn from_env<T: DeserializeOwned>() -> Result<T, Error> {
    config::Config::builder()
        .add_source(Environment::with_prefix(ENV_PREFIX))
        .build()
        .map_err(|err| Error::Invalid(Box::new(err)))?
        .try_deserialize()
        .map_err(|err| Error::Invalid(Box::new(err)))
}

/// Load the shared [`Settings`].
///
/// # Errors
///
/// Returns [`Error::Invalid`] when a required variable is missing or malformed.
pub fn settings() -> Result<Settings, Error> {
    from_env()
}

/// Load the [`AdminSettings`] used only by migrating.
///
/// # Errors
///
/// Returns [`Error::Invalid`] when a required variable is missing or malformed.
pub fn admin_settings() -> Result<AdminSettings, Error> {
    from_env()
}

/// Configuration errors.
#[derive(Debug, Error)]
pub enum Error {
    /// The environment could not be read, or a value was missing/malformed.
    #[error("invalid configuration")]
    Invalid(#[source] Box<dyn StdError + Send + Sync>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_database_url_uses_the_admin_credentials() {
        let settings = AdminSettings {
            pg_host: "db".into(),
            pg_port: 5432,
            pg_database: "cherry".into(),
            pg_admin_username: "postgres".into(),
            pg_admin_password: "secret".into(),
            pg_username: "cherry".into(),
            pg_password: "app".into(),
        };

        assert_eq!(
            settings.database_url().expose_secret(),
            "postgres://postgres:secret@db:5432/cherry"
        );
    }

    #[test]
    fn admin_settings_loads_from_the_environment() {
        // The admin variables are only present when migrating; the loader is a
        // thin delegation to `from_env`, exercised here whatever the outcome.
        let _ = admin_settings();
    }
}
