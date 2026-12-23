// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views service: persistence and lookup for a view (an app-owned intent) and
//! its compiled layout artifacts (`view_layouts`, one per pinned components
//! version). A view always inherits its app's catalogue, so creation requires
//! only that the app exists.

use std::sync::Arc;

use crate::OrgId;
use crate::apps::{AppId, AppsService};
use crate::components::ComponentsVersionId;
use crate::databases::{DatabasesService, Name};
use crate::db::{Actor, OrgTx, Tx};
use crate::pagination::{Page, Pagination};
use crate::views::v1::error::ViewsError;
use crate::views::v1::model::{View, ViewLayout};
use crate::views::v1::repository::ViewsRepository;
use crate::views::v1::schema::{PromptText, ViewId};

/// The views domain service.
pub struct ViewsService {
    repository: ViewsRepository,
    databases: Arc<DatabasesService>,
    apps: Arc<AppsService>,
}

impl ViewsService {
    /// Build the service over its repository and the databases and apps
    /// services.
    pub(crate) fn new(
        repository: ViewsRepository,
        databases: Arc<DatabasesService>,
        apps: Arc<AppsService>,
    ) -> Arc<Self> {
        Arc::new(Self {
            repository,
            databases,
            apps,
        })
    }

    /// Create a view for an app: the intent prompt bound to the named database
    /// definition. The app must exist and the view inherits its catalogue. A
    /// view starts with no layouts.
    pub async fn create(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        prompt: PromptText,
        database: Name,
    ) -> Result<View, ViewsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let database = self
            .databases
            .by_name(Some(&mut tx.as_org()), actor, org_id, &database)
            .await?
            .ok_or_else(|| ViewsError::DatabaseNotFound(database.clone()))?;

        // A view inherits its app's catalogue; require the app to exist.
        let app = self
            .apps
            .get(Some(&mut tx.as_org()), actor, org_id, app_id)
            .await?
            .ok_or(ViewsError::AppNotFound(app_id))?;

        let view = View::new(app_id, app.components_id, prompt, database.id);

        let view = self
            .repository
            .insert(tx.inner().await?, org_id, &view)
            .await?;

        tx.commit().await?;

        Ok(view)
    }

    /// List an app's views, newest first. A missing app is `AppNotFound`.
    pub async fn list(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        pagination: Pagination<ViewId>,
    ) -> Result<Page<View>, ViewsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        // A list under an app that does not exist is a 404, not an empty page.
        self.apps
            .get(Some(&mut tx.as_org()), actor, org_id, app_id)
            .await?
            .ok_or(ViewsError::AppNotFound(app_id))?;

        let views = self
            .repository
            .list(tx.inner().await?, app_id, &pagination)
            .await?;

        tx.commit().await?;

        Ok(views)
    }

    /// Load an app's view by id; `None` when the org or app does not own it.
    pub async fn get(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        id: ViewId,
    ) -> Result<Option<View>, ViewsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let view = self
            .repository
            .find_by_id(tx.inner().await?, app_id, id)
            .await?;

        tx.commit().await?;

        Ok(view)
    }

    /// Upsert a view's layout for a pinned components version.
    pub async fn upsert_layout(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        layout: ViewLayout,
    ) -> Result<ViewLayout, ViewsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let layout = self
            .repository
            .upsert_layout(tx.inner().await?, org_id, &layout)
            .await?;

        tx.commit().await?;

        Ok(layout)
    }

    /// A view's layout for a pinned components version, if any.
    pub async fn find_layout(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        view_id: ViewId,
        components_version_id: ComponentsVersionId,
    ) -> Result<Option<ViewLayout>, ViewsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let layout = self
            .repository
            .find_layout(tx.inner().await?, view_id, components_version_id)
            .await?;

        tx.commit().await?;

        Ok(layout)
    }

    /// A view's newest layout, if it has ever been rendered.
    pub async fn latest_layout(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        view_id: ViewId,
    ) -> Result<Option<ViewLayout>, ViewsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let layout = self
            .repository
            .latest_layout(tx.inner().await?, view_id)
            .await?;

        tx.commit().await?;

        Ok(layout)
    }

    /// Update a view's mutable fields; `None` leaves a field unchanged. A
    /// missing view is `NotFound` and an unregistered database is
    /// `DatabaseNotFound`. Existing layouts are left in place; re-render to
    /// regenerate them for the new intent.
    #[expect(
        clippy::too_many_arguments,
        reason = "request actor plus routing/resource identifiers mirror the scoped call"
    )]
    pub async fn update(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        view_id: ViewId,
        prompt: Option<PromptText>,
        database: Option<Name>,
    ) -> Result<View, ViewsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let existing = {
            let raw_tx = tx.inner().await?;

            self.repository
                .find_by_id(raw_tx, app_id, view_id)
                .await?
                .ok_or(ViewsError::NotFound)?
        };

        let database_id = match database {
            Some(database) => {
                self.databases
                    .by_name(Some(&mut tx.as_org()), actor, org_id, &database)
                    .await?
                    .ok_or_else(|| ViewsError::DatabaseNotFound(database.clone()))?
                    .id
            }

            None => existing.database_id,
        };

        let view = View {
            id: existing.id,
            app_id: existing.app_id,
            components_id: existing.components_id,
            prompt: prompt.unwrap_or(existing.prompt),
            database_id,
            created_at: existing.created_at,
            updated_at: existing.updated_at,
        };

        let view = self.repository.update(tx.inner().await?, &view).await?;

        tx.commit().await?;

        Ok(view)
    }

    /// Soft-delete a view; its layouts are tombstoned with it. A missing view
    /// is `NotFound`.
    pub async fn delete(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        view_id: ViewId,
    ) -> Result<(), ViewsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        self.repository
            .delete(tx.inner().await?, app_id, view_id)
            .await?;

        tx.commit().await?;

        Ok(())
    }
}
