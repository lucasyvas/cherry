// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps service: app lookup/creation and the app's model binding. An app is
//! born bound to a components catalogue, so a view always inherits one. Each
//! method operates with-or-accepts an optional org transaction.

use std::sync::Arc;

use crate::OrgId;
use crate::apps::AppId;
use crate::apps::Name;
use crate::apps::v1::error::AppsError;
use crate::apps::v1::model::App;
use crate::apps::v1::repository::AppsRepository;
use crate::components::ComponentsId;
use crate::db::{Actor, OrgTx, Tx};
use crate::models::ModelId;
use crate::pagination::{Page, Pagination};

/// The apps domain service.
pub struct AppsService {
    repository: AppsRepository,
}

impl AppsService {
    /// Build the service over its repository.
    pub(crate) fn new(repository: AppsRepository) -> Arc<Self> {
        Arc::new(Self { repository })
    }

    /// Create an app bound to a components catalogue. A missing catalogue is
    /// `ComponentsNotFound`.
    pub async fn create(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        name: Name,
        components_id: ComponentsId,
    ) -> Result<App, AppsError> {
        let app = App::new(org_id, app_id, name, components_id);
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let app = self
            .repository
            .insert(tx.inner().await?, org_id, &app)
            .await?;

        tx.commit().await?;

        Ok(app)
    }

    /// Load an app by id; `None` when the org has no such app.
    pub async fn get(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
    ) -> Result<Option<App>, AppsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let app = self
            .repository
            .find_by_id(tx.inner().await?, app_id)
            .await?;

        tx.commit().await?;

        Ok(app)
    }

    /// Load an app by name; `None` when the org has no such app.
    pub async fn get_by_name(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        name: &Name,
    ) -> Result<Option<App>, AppsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let app = self
            .repository
            .find_by_name(tx.inner().await?, name)
            .await?;

        tx.commit().await?;

        Ok(app)
    }

    /// The org's apps, newest first.
    pub async fn list(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        pagination: Pagination<AppId>,
    ) -> Result<Page<App>, AppsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;
        let apps = self.repository.list(tx.inner().await?, &pagination).await?;

        tx.commit().await?;

        Ok(apps)
    }

    /// Update an app's mutable fields; `None` leaves a field unchanged. A
    /// missing app is `AppNotFound`; a missing model is `ModelNotFound`.
    pub async fn update(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        name: Option<Name>,
        model_id: Option<ModelId>,
    ) -> Result<App, AppsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;
        let raw_tx = tx.inner().await?;

        let existing = self
            .repository
            .find_by_id(raw_tx, app_id)
            .await?
            .ok_or(AppsError::AppNotFound(app_id))?;

        let app = App {
            org_id: existing.org_id,
            id: existing.id,
            name: name.unwrap_or(existing.name),
            model_id: model_id.or(existing.model_id),
            components_id: existing.components_id,
            created_at: existing.created_at,
            updated_at: existing.updated_at,
        };

        let app = self.repository.update(raw_tx, &app).await?;

        tx.commit().await?;

        Ok(app)
    }

    /// Soft-delete an app. A missing app is `AppNotFound`; live views block
    /// the delete (`HasViews`).
    pub async fn delete(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
    ) -> Result<(), AppsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;
        self.repository.delete(tx.inner().await?, app_id).await?;

        tx.commit().await?;

        Ok(())
    }
}
