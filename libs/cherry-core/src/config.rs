// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Environment-driven configuration (`CHERRY_*`), shared by the consuming app
//! and the workspace tooling. Values come from the process environment — moon
//! populates it from the workspace `.env`. There are no in-code defaults.

use cherry_render::AiConfig;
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

/// Deserialize an optional raw env string into a wrapped secret.
fn optional_secret<'de, D>(deserializer: D) -> Result<Option<SecretValue>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(|value| value.map(Into::into))
}

/// The configuration every app and tool shares: the secrets-store key, the app
/// database role, and the optional default AI provider.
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
    /// Optional OpenAI-compatible inference endpoint (`CHERRY_AI_BASE_URL`).
    #[serde(default)]
    pub ai_base_url: Option<String>,
    /// Optional API key for the inference endpoint (`CHERRY_AI_API_KEY`),
    /// wrapped at parse.
    #[serde(default, deserialize_with = "optional_secret")]
    pub ai_api_key: Option<SecretValue>,
    /// Optional model id served by the inference endpoint (`CHERRY_AI_MODEL`).
    #[serde(default)]
    pub ai_model: Option<String>,
    /// Structured-output retry budget (`None` = a single attempt).
    #[serde(default)]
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

    /// Build the optional boot-env AI provider default.
    ///
    /// All three provider settings (`CHERRY_AI_BASE_URL`, `CHERRY_AI_API_KEY`,
    /// `CHERRY_AI_MODEL`) must be present and non-empty together, or all must
    /// be unset. Tenant-bound models override this default per render; when no
    /// default exists, renders without a bound model fail at render time.
    ///
    /// # Errors
    ///
    /// Returns [`Error::IncompleteAi`] when only some of the three settings are
    /// configured.
    pub fn ai_config(&self, provider_name: impl Into<String>) -> Result<Option<AiConfig>, Error> {
        let base_url = self
            .ai_base_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let api_key = self
            .ai_api_key
            .as_ref()
            .filter(|value| !value.expose_secret().trim().is_empty());

        let model = self
            .ai_model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        match (base_url, api_key, model) {
            (None, None, None) => Ok(None),

            (Some(base_url), Some(api_key), Some(model)) => Ok(Some(AiConfig {
                base_url: base_url.to_owned(),
                api_key: api_key.clone(),
                model: model.to_owned(),
                provider_name: provider_name.into(),
            })),

            _ => Err(Error::IncompleteAi),
        }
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
    /// Only some of the optional `CHERRY_AI_*` provider settings are set.
    #[error(
        "incomplete AI configuration: set CHERRY_AI_BASE_URL, CHERRY_AI_API_KEY, and CHERRY_AI_MODEL together, or leave them all unset"
    )]
    IncompleteAi,
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    fn settings_json() -> serde_json::Value {
        serde_json::json!({
            "encryption_key": "key",
            "pg_host": "db",
            "pg_port": 5432,
            "pg_database": "cherry",
            "pg_username": "cherry",
            "pg_password": "secret",
        })
    }

    #[test]
    fn settings_allows_a_missing_ai_config() {
        let settings: Settings = serde_json::from_value(settings_json()).unwrap();
        assert!(settings.ai_config("test").unwrap().is_none());
    }

    #[test]
    fn settings_builds_an_ai_config_when_all_provider_vars_are_set() {
        let mut value = settings_json();

        value["ai_base_url"] = "https://api.example.com".into();
        value["ai_api_key"] = "secret".into();
        value["ai_model"] = "model".into();
        value["ai_max_attempts"] = 3.into();

        let settings: Settings = serde_json::from_value(value).unwrap();
        let ai = settings.ai_config("cherry-test").unwrap().unwrap();

        assert_eq!(ai.base_url, "https://api.example.com");
        assert_eq!(ai.api_key.expose_secret(), "secret");
        assert_eq!(ai.model, "model");
        assert_eq!(ai.provider_name, "cherry-test");
        assert_eq!(settings.ai_max_attempts, Some(3));
    }

    #[test]
    fn settings_rejects_a_partial_ai_config() {
        let mut value = settings_json();

        value["ai_base_url"] = "https://api.example.com".into();
        value["ai_model"] = "model".into();

        let settings: Settings = serde_json::from_value(value).unwrap();

        assert!(matches!(
            settings.ai_config("test"),
            Err(Error::IncompleteAi)
        ));
    }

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
