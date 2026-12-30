// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations service: creation and the organization's own lifecycle.

use std::sync::Arc;

use crate::OrgId;
use crate::auth::AuthService;
use crate::auth::v1::schema::PrincipalId;
use crate::db::{Actor, AdminTx, OrgTx, Tx};
use crate::organizations::Name;
use crate::organizations::v1::error::OrganizationsError;
use crate::organizations::v1::model::Organization;
use crate::organizations::v1::repository::OrganizationsRepository;
use crate::pagination::{Page, Pagination};

/// The organizations domain service.
pub struct OrganizationsService {
    repository: OrganizationsRepository,
    auth: Arc<AuthService>,
}

impl OrganizationsService {
    /// Build the service over its repository.
    pub(crate) fn new(repository: OrganizationsRepository, auth: Arc<AuthService>) -> Arc<Self> {
        Arc::new(Self { repository, auth })
    }

    /// Create an organization with a freshly minted id, its system `org_admin`
    /// policy, and that policy's assignment to `creator`, all atomically.
    pub async fn create(
        &self,
        tx: Option<&mut AdminTx<'_, '_>>,
        actor: Actor,
        creator: PrincipalId,
        name: Name,
    ) -> Result<Organization, OrganizationsError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, tx).await?;

        let organization = Organization::new(OrgId::new(), name);

        let organization = self
            .repository
            .insert(tx.inner().await?, &organization)
            .await?;

        self.auth
            .create_org_admin_policy(Some(tx.as_admin()), actor, organization.id, creator)
            .await?;

        tx.commit().await?;

        Ok(organization)
    }

    /// Load an organization by id; `None` when it does not exist.
    pub async fn get(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        organization_id: OrgId,
    ) -> Result<Option<Organization>, OrganizationsError> {
        let mut tx = Tx::org(self.repository.pool(), organization_id, actor, tx).await?;

        let organization = self
            .repository
            .find_by_id(tx.inner().await?, organization_id)
            .await?;

        tx.commit().await?;

        Ok(organization)
    }

    /// Organizations newest first, optionally restricted to the organization
    /// ids in `filter`. An empty filter lists every organization; callers are
    /// responsible for only passing it when unrestricted access is intended.
    pub async fn list(
        &self,
        tx: Option<&mut AdminTx<'_, '_>>,
        actor: Actor,
        filter: &[OrgId],
        pagination: Pagination<OrgId>,
    ) -> Result<Page<Organization>, OrganizationsError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, tx).await?;

        let organizations = self
            .repository
            .list(tx.inner().await?, filter, &pagination)
            .await?;

        tx.commit().await?;

        Ok(organizations)
    }

    /// Rename an organization. A missing organization is `NotFound`.
    pub async fn update(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        organization_id: OrgId,
        name: Name,
    ) -> Result<Organization, OrganizationsError> {
        let mut tx = Tx::org(self.repository.pool(), organization_id, actor, tx).await?;
        let raw_tx = tx.inner().await?;

        let existing = self
            .repository
            .find_by_id(raw_tx, organization_id)
            .await?
            .ok_or(OrganizationsError::NotFound)?;

        let organization = Organization {
            id: existing.id,
            name,
            created_at: existing.created_at,
            updated_at: existing.updated_at,
        };

        let organization = self.repository.update(raw_tx, &organization).await?;

        tx.commit().await?;

        Ok(organization)
    }

    /// Soft-delete an organization. Live dependents are `HasDependents`; a
    /// missing organization is `NotFound`.
    pub async fn delete(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        organization_id: OrgId,
    ) -> Result<(), OrganizationsError> {
        let mut tx = Tx::org(self.repository.pool(), organization_id, actor, tx).await?;

        self.repository
            .delete(tx.inner().await?, organization_id)
            .await?;

        tx.commit().await?;

        Ok(())
    }
}
