// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models service: resolve an org's models into render-ready AI configs.
//! `ai_config` reads the model on the transaction's org scope and dips into
//! the admin scope for the api key decrypt, composing the secrets service (the
//! cross-cutting import). The renderer supplies the [`ScopedTx`].

use cherry_render::AiConfig;
use std::sync::Arc;
use time::OffsetDateTime;

use crate::OrgId;
use crate::db::{Actor, OrgTx, ScopedTx, Tx};
use crate::models::ModelId;
use crate::models::v1::error::ModelsError;
use crate::models::v1::model::Model;
use crate::models::v1::repository::ModelsRepository;
use crate::models::v1::schema::{ModelName, OpenAiUrl};
use crate::pagination::{Page, Pagination};
use crate::secrets::{Name as SecretName, SecretId, SecretValue, SecretsService};

/// The label under which a model's api key is stored.
const API_KEY_NAME: &str = "open_ai_key";

/// The models domain service.
pub struct ModelsService {
    repository: ModelsRepository,
    secrets: Arc<SecretsService>,
}

impl ModelsService {
    /// Build the service over its repository (which owns the pool) and the
    /// secrets service (the encryption owner).
    pub(crate) fn new(repository: ModelsRepository, secrets: Arc<SecretsService>) -> Arc<Self> {
        Arc::new(Self {
            repository,
            secrets,
        })
    }

    /// Upsert an org's model binding (org scope). The api key must already
    /// exist in the secrets store.
    #[expect(
        clippy::too_many_arguments,
        reason = "request actor plus routing/resource identifiers mirror the scoped call"
    )]
    pub async fn upsert(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        id: ModelId,
        model: ModelName,
        url: OpenAiUrl,
        open_ai_key: SecretId,
    ) -> Result<Model, ModelsError> {
        let mut model = Model::new(org_id, model, url, open_ai_key);
        model.id = id;

        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;
        let raw_tx = tx.inner().await?;

        self.repository.upsert(raw_tx, org_id, &model).await?;

        let model = self
            .repository
            .find_by_id(raw_tx, org_id, id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;

        tx.commit().await?;

        Ok(model)
    }

    /// Create a model binding: the api key is encrypted into a fresh secret
    /// and the model row written to reference it.
    pub async fn create(
        &self,
        tx: Option<&mut ScopedTx<'_>>,
        actor: Actor,
        org_id: OrgId,
        model: ModelName,
        url: OpenAiUrl,
        api_key: SecretValue,
    ) -> Result<Model, ModelsError> {
        let mut tx = Tx::scoped(self.repository.pool(), org_id, actor, tx).await?;

        let secret_id = {
            let mut admin = tx.as_admin();

            let name: SecretName = API_KEY_NAME
                .try_into()
                .map_err(|err| ModelsError::Error(Box::new(err)))?;

            self.secrets
                .store(Some(&mut admin), actor, SecretId::new(), name, api_key)
                .await?
        };

        let model = Model::new(org_id, model, url, secret_id);
        let id = model.id;

        self.repository
            .upsert(tx.inner().await?, org_id, &model)
            .await?;

        let model = self
            .repository
            .find_by_id(tx.inner().await?, org_id, id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;

        tx.commit().await?;

        Ok(model)
    }

    /// A model by id (org scope).
    pub async fn get(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        model_id: ModelId,
    ) -> Result<Option<Model>, ModelsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let model = self
            .repository
            .find_by_id(tx.inner().await?, org_id, model_id)
            .await?;

        tx.commit().await?;

        Ok(model)
    }

    /// The org's models, newest first.
    pub async fn list(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        pagination: Pagination<ModelId>,
    ) -> Result<Page<Model>, ModelsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;
        let models = self.repository.list(tx.inner().await?, &pagination).await?;

        tx.commit().await?;

        Ok(models)
    }

    /// Update a model binding's mutable fields; `None` leaves a field
    /// unchanged. The api key, when present, is re-encrypted into the existing
    /// secret (so any app binding stays stable). A missing model is `NotFound`.
    #[expect(
        clippy::too_many_arguments,
        reason = "request actor plus routing/resource identifiers mirror the scoped call"
    )]
    pub async fn update(
        &self,
        tx: Option<&mut ScopedTx<'_>>,
        actor: Actor,
        org_id: OrgId,
        model_id: ModelId,
        model: Option<ModelName>,
        url: Option<OpenAiUrl>,
        api_key: Option<SecretValue>,
    ) -> Result<Model, ModelsError> {
        let mut tx = Tx::scoped(self.repository.pool(), org_id, actor, tx).await?;

        let existing = self
            .repository
            .find_by_id(tx.inner().await?, org_id, model_id)
            .await?
            .ok_or(ModelsError::NotFound)?;

        if let Some(api_key) = api_key {
            let mut admin = tx.as_admin();

            self.secrets
                .update_value(Some(&mut admin), actor, existing.open_ai_key, api_key)
                .await?;
        }

        let updated = Model {
            org_id: existing.org_id,
            id: existing.id,
            model: model.unwrap_or(existing.model),
            open_ai_url: url.unwrap_or(existing.open_ai_url),
            open_ai_key: existing.open_ai_key,
            created_at: existing.created_at,
            updated_at: OffsetDateTime::now_utc(),
        };

        self.repository
            .upsert(tx.inner().await?, org_id, &updated)
            .await?;

        let model = self
            .repository
            .find_by_id(tx.inner().await?, org_id, model_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;

        tx.commit().await?;

        Ok(model)
    }

    /// Soft-delete a model. A missing model is `NotFound`; a live app binding
    /// blocks the delete (`Bound`).
    pub async fn delete(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        model_id: ModelId,
    ) -> Result<(), ModelsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        self.repository
            .delete(tx.inner().await?, org_id, model_id)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// The render-ready AI config for a model: its endpoint, model identifier,
    /// and api key. The model row is the org's (read RLS-contained on the
    /// transaction's org scope); the api key decrypt is admin-only (the
    /// secrets store), reached by an admin-scoped dip. The key stays wrapped
    /// in its [`SecretValue`](crate::SecretValue), exposed only at the render
    /// engine's provider call.
    pub async fn ai_config(
        &self,
        tx: &mut ScopedTx<'_>,
        actor: Actor,
        org_id: OrgId,
        model_id: ModelId,
    ) -> Result<AiConfig, ModelsError> {
        let model = self
            .repository
            .find_by_id(tx.inner().await?, org_id, model_id)
            .await?
            .ok_or(ModelsError::NotFound)?;

        let secret = {
            let mut admin = tx.as_admin();

            self.secrets
                .decrypt_by_id(Some(&mut admin), actor, model.open_ai_key)
                .await?
                .ok_or(ModelsError::ApiKeyMissing)?
        };

        Ok(AiConfig {
            base_url: model.open_ai_url.into_inner(),
            api_key: secret.value,
            model: model.model.into_inner(),
            provider_name: "cherry".into(),
        })
    }
}
