// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Idempotently seed tenant zero's UI catalogue, app, and model through
//! cherry-core's own services (no inline SQL). Every value is supplied by the
//! invoking task; cherry-core bakes in none.

use cherry_a2ui::Catalog;
use cherry_render::AiConfig;
use secrecy::ExposeSecret;
use sqlx::PgPool;
use std::error::Error as StdError;
use std::path::PathBuf;
use thiserror::Error;

use crate::apps::Name as AppName;
use crate::components::Name as ComponentsName;
use crate::db::Actor;

use crate::{
    AppId, ComponentsId, ModelId, ModelName, OpenAiUrl, OrgId, SecretId, ServicesArgs, V1Services,
    create_services,
};

/// The label the seeded api-key secret carries.
const API_KEY_NAME: &str = "open_ai_key";

/// What to seed: the catalogue and the stable ids.
#[derive(Debug, Clone)]
pub struct SeedSpec {
    /// Path to the authored UI catalogue document.
    pub catalogue: PathBuf,
    /// Stable id of the seeded app.
    pub app_id: AppId,
    /// Display name of the seeded app.
    pub app_name: AppName,
    /// Stable id of the seeded components catalogue.
    pub components_id: ComponentsId,
    /// Display name of the seeded components catalogue.
    pub components_name: ComponentsName,
    /// Stable id of the seeded api-key secret.
    pub secret_id: SecretId,
    /// Stable id of the seeded model.
    pub model_id: ModelId,
}

/// Seed the catalogue, the app (bound to it), the api-key secret, and the
/// model, all into tenant zero.
///
/// # Errors
///
/// Returns [`enum@Error`] when config or the catalogue cannot be loaded, or when a
/// service call fails.
pub async fn run(spec: SeedSpec) -> Result<(), Error> {
    let settings = crate::config::settings()?;

    let pool = PgPool::connect(settings.database_url().expose_secret())
        .await
        .map_err(unexpected_error)?;

    let services = create_services(args(&settings), pool.clone()).map_err(unexpected_error)?;
    let v1 = services.v1;

    let org_id = crate::db::default_org_id(&pool)
        .await
        .map_err(unexpected_error)?;

    let components_id = seed_catalogue(&v1, org_id, &spec).await?;

    seed_app(&v1, org_id, &spec, components_id).await?;
    seed_model(&v1, &settings, org_id, &spec).await?;

    tracing::info!("seed complete");

    Ok(())
}

/// The bootstrap arguments drawn from config.
fn args(settings: &crate::config::Settings) -> ServicesArgs {
    ServicesArgs {
        encryption_key: settings.encryption_key.clone(),
        ai: AiConfig {
            base_url: settings.ai_base_url.clone(),
            api_key: settings.ai_api_key.clone(),
            model: settings.ai_model.clone(),
            provider_name: "cherry-core".into(),
        },
        max_attempts: settings.ai_max_attempts,
    }
}

/// Ensure the catalogue exists, creating it with its first version or
/// appending a version only when the authored document changed. Returns the
/// catalogue's id (the spec's stable id when it created the row, otherwise the
/// existing row's id).
async fn seed_catalogue(
    v1: &V1Services,
    org_id: OrgId,
    spec: &SeedSpec,
) -> Result<ComponentsId, Error> {
    let raw = tokio::fs::read_to_string(&spec.catalogue)
        .await
        .map_err(|source| Error::Read {
            path: spec.catalogue.display().to_string(),
            source,
        })?;

    let value: serde_json::Value = serde_json::from_str(&raw)?;
    let parsed = Catalog::parse(&value).map_err(|err| Error::Catalogue(err.detail()))?;

    if let Some(components) = v1
        .components
        .get_catalogue_by_name(None, Actor::System, org_id, &spec.components_name)
        .await
        .map_err(unexpected_error)?
    {
        let pinned = parsed
            .with_catalog_id(cherry_a2ui::catalog_id_for(&components.id.to_string()))
            .map_err(|err| Error::Catalogue(err.detail()))?;

        if let Some(latest) = v1
            .components
            .latest_version(None, Actor::System, org_id, components.id)
            .await
            .map_err(unexpected_error)?
            && latest.catalogue == pinned
        {
            tracing::info!("catalogue unchanged (version {})", latest.version);
            return Ok(components.id);
        }

        let canonical = serde_json::to_value(&pinned)?;

        let version = v1
            .components
            .append_version(None, Actor::System, org_id, components.id, canonical)
            .await
            .map_err(unexpected_error)?;

        tracing::info!("appended catalogue version {}", version.version);

        return Ok(components.id);
    }

    let pinned = parsed
        .with_catalog_id(cherry_a2ui::catalog_id_for(&spec.components_id.to_string()))
        .map_err(|err| Error::Catalogue(err.detail()))?;

    let canonical = serde_json::to_value(&pinned)?;

    let version = v1
        .components
        .create_catalogue(
            None,
            Actor::System,
            org_id,
            spec.components_id,
            spec.components_name.clone(),
            canonical,
        )
        .await
        .map_err(unexpected_error)?;

    tracing::info!("created catalogue (version {})", version.version);

    Ok(version.components_id)
}

/// Ensure the app exists, born bound to the catalogue.
async fn seed_app(
    v1: &V1Services,
    org_id: OrgId,
    spec: &SeedSpec,
    components_id: ComponentsId,
) -> Result<(), Error> {
    if v1
        .apps
        .get(None, Actor::System, org_id, spec.app_id)
        .await
        .map_err(unexpected_error)?
        .is_some()
    {
        return Ok(());
    }

    v1.apps
        .create(
            None,
            Actor::System,
            org_id,
            spec.app_id,
            spec.app_name.clone(),
            components_id,
        )
        .await
        .map_err(unexpected_error)?;

    tracing::info!(
        "created app {} ({})",
        spec.app_name.as_str(),
        spec.app_id.as_uuid()
    );

    Ok(())
}

/// Upsert the api-key secret and the model, then bind the model to the app.
async fn seed_model(
    v1: &V1Services,
    settings: &crate::config::Settings,
    org_id: OrgId,
    spec: &SeedSpec,
) -> Result<(), Error> {
    let name: crate::secrets::Name = API_KEY_NAME.try_into().map_err(unexpected_error)?;

    v1.secrets
        .store(
            None,
            Actor::System,
            spec.secret_id,
            name,
            settings.ai_api_key.clone(),
        )
        .await
        .map_err(unexpected_error)?;

    let url = OpenAiUrl::try_from(settings.ai_base_url.as_str()).map_err(model_error)?;
    let model = ModelName::try_from(settings.ai_model.as_str()).map_err(model_error)?;

    v1.models
        .upsert(
            None,
            Actor::System,
            org_id,
            spec.model_id,
            model,
            url,
            spec.secret_id,
        )
        .await
        .map_err(unexpected_error)?;

    v1.apps
        .update(
            None,
            Actor::System,
            org_id,
            spec.app_id,
            None,
            Some(spec.model_id),
        )
        .await
        .map_err(unexpected_error)?;

    tracing::info!(
        "bound model {} ({})",
        settings.ai_model,
        spec.model_id.as_uuid()
    );

    Ok(())
}

/// Wrap a driver or service error as an unexpected failure.
fn unexpected_error<E>(err: E) -> Error
where
    E: StdError + Send + Sync + 'static,
{
    Error::Unexpected(Box::new(err))
}

/// Wrap a model-value parse error.
fn model_error<E>(err: E) -> Error
where
    E: StdError + Send + Sync + 'static,
{
    Error::Model(Box::new(err))
}

/// Seed failures.
#[derive(Debug, Error)]
pub enum Error {
    /// The catalogue file could not be read.
    #[error("failed to read the catalogue at `{path}`")]
    Read {
        /// The path that could not be read.
        path: String,
        /// The underlying I/O failure.
        #[source]
        source: std::io::Error,
    },

    /// The catalogue file is not valid JSON.
    #[error("the catalogue is not valid JSON")]
    Json(#[from] serde_json::Error),

    /// The catalogue failed validation against the schema.
    #[error("the catalogue is invalid: {0}")]
    Catalogue(String),

    /// Configuration could not be loaded.
    #[error(transparent)]
    Config(#[from] crate::config::Error),

    /// A model value (base URL or model name) was invalid.
    #[error("invalid model configuration")]
    Model(#[source] Box<dyn StdError + Send + Sync>),

    /// A database or service operation failed.
    #[error("an unexpected error occurred")]
    Unexpected(#[source] Box<dyn StdError + Send + Sync>),
}
