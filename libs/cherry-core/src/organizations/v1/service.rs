// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations service: provisioning and the organization's own lifecycle.

use std::sync::Arc;

use crate::OrgId;
use crate::db::{AdminTx, OrgTx, Tx};
use crate::organizations::Name;
use crate::organizations::v1::error::OrganizationsError;
use crate::organizations::v1::model::Organization;
use crate::organizations::v1::repository::OrganizationsRepository;
use crate::pagination::{Page, Pagination};

/// The organizations domain service.
pub struct OrganizationsService {
    repository: OrganizationsRepository,
}

impl OrganizationsService {
    /// Build the service over its repository.
    pub fn new(repository: OrganizationsRepository) -> Arc<Self> {
        Arc::new(Self { repository })
    }

    /// Return the organization if it exists, creating it otherwise.
    pub async fn ensure(
        &self,
        tx: Option<&mut AdminTx<'_, '_>>,
        org_id: OrgId,
        name: Name,
    ) -> Result<Organization, OrganizationsError> {
        let mut tx = Tx::admin(self.repository.pool(), tx).await?;
        let raw = tx.inner().await?;

        let organization = match self.repository.find_by_id(raw, org_id).await? {
            Some(organization) => organization,

            None => {
                let organization = Organization::new(org_id, name);
                self.repository.insert(raw, &organization).await?
            }
        };

        tx.commit().await?;

        Ok(organization)
    }

    /// Load an organization by id; `None` when the org does not own it.
    pub async fn get(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        org_id: OrgId,
        organization_id: OrgId,
    ) -> Result<Option<Organization>, OrganizationsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, tx).await?;

        let organization = self
            .repository
            .find_by_id(tx.inner().await?, organization_id)
            .await?;

        tx.commit().await?;

        Ok(organization)
    }

    /// The organizations visible to the org, newest first.
    pub async fn list(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        org_id: OrgId,
        pagination: Pagination,
    ) -> Result<Page<Organization>, OrganizationsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, tx).await?;
        let organizations = self.repository.list(tx.inner().await?, &pagination).await?;

        tx.commit().await?;

        Ok(organizations)
    }

    /// Rename an organization. An unowned target is `NotFound`.
    pub async fn update(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        org_id: OrgId,
        organization_id: OrgId,
        name: Name,
    ) -> Result<Organization, OrganizationsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, tx).await?;
        let raw = tx.inner().await?;

        let existing = self
            .repository
            .find_by_id(raw, organization_id)
            .await?
            .ok_or(OrganizationsError::NotFound)?;

        let organization = Organization {
            id: existing.id,
            name,
            created_at: existing.created_at,
            updated_at: existing.updated_at,
        };

        let organization = self.repository.update(raw, &organization).await?;

        tx.commit().await?;

        Ok(organization)
    }

    /// Soft-delete an organization. Live dependents are `HasDependents`; an
    /// unowned target is `NotFound`.
    pub async fn delete(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        org_id: OrgId,
        organization_id: OrgId,
    ) -> Result<(), OrganizationsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, tx).await?;

        self.repository
            .delete(tx.inner().await?, organization_id)
            .await?;

        tx.commit().await?;

        Ok(())
    }
}
