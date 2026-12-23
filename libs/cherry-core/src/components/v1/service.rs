// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components service: an org's catalogue identities and their append-only
//! versions. Each method operates with-or-accepts an optional org transaction.

use std::sync::Arc;

use crate::OrgId;
use crate::components::v1::error::ComponentsError;
use crate::components::v1::model::{Components, ComponentsVersion, NewComponentsVersion};
use crate::components::v1::repository::ComponentsRepository;
use crate::components::v1::schema::{ComponentsId, ComponentsVersionId, Name, Version};
use crate::db::{Actor, OrgTx, Tx};
use crate::pagination::{Page, Pagination};

/// The components domain service.
pub struct ComponentsService {
    repository: ComponentsRepository,
}

impl ComponentsService {
    /// Build the service over its repository.
    pub(crate) fn new(repository: ComponentsRepository) -> Arc<Self> {
        Arc::new(Self { repository })
    }

    /// Create a named catalogue **with its first version** in one transaction.
    /// The id is caller-supplied; a duplicate name is
    /// [`ComponentsError::NameConflict`] and a malformed catalogue is
    /// [`ComponentsError::InvalidCatalogue`].
    pub async fn create_catalogue(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
        name: Name,
        catalogue: serde_json::Value,
    ) -> Result<ComponentsVersion, ComponentsError> {
        let components = Components::new(components_id, name);
        let version = NewComponentsVersion::new(components.id, catalogue)?;

        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;
        let raw_tx = tx.inner().await?;

        self.repository
            .insert_components(raw_tx, org_id, &components)
            .await?;

        let version = self
            .repository
            .insert_version(raw_tx, org_id, &version)
            .await?;

        tx.commit().await?;

        Ok(version)
    }

    /// The org's catalogues, newest first.
    pub async fn list_catalogues(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        pagination: Pagination<ComponentsId>,
    ) -> Result<Page<Components>, ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let catalogues = self
            .repository
            .list_components(tx.inner().await?, &pagination)
            .await?;

        tx.commit().await?;

        Ok(catalogues)
    }

    /// A catalogue within the org.
    pub async fn get_catalogue(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
    ) -> Result<Option<Components>, ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let components = self
            .repository
            .find_components_by_id(tx.inner().await?, components_id)
            .await?;

        tx.commit().await?;

        Ok(components)
    }

    /// A catalogue by its per-org unique name.
    pub async fn get_catalogue_by_name(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        name: &Name,
    ) -> Result<Option<Components>, ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let components = self
            .repository
            .find_components_by_name(tx.inner().await?, name)
            .await?;

        tx.commit().await?;

        Ok(components)
    }

    /// Update a catalogue's mutable fields; `None` leaves a field unchanged.
    /// A missing catalogue is `NotFound`; a duplicate name is `NameConflict`.
    pub async fn update_catalogue(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
        name: Option<Name>,
    ) -> Result<Components, ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;
        let raw_tx = tx.inner().await?;

        let existing = self
            .repository
            .find_components_by_id(raw_tx, components_id)
            .await?
            .ok_or(ComponentsError::NotFound)?;

        let components = Components {
            id: existing.id,
            name: name.unwrap_or(existing.name),
            created_at: existing.created_at,
            updated_at: existing.updated_at,
        };

        let components = self.repository.update(raw_tx, &components).await?;

        tx.commit().await?;

        Ok(components)
    }

    /// Soft-delete a catalogue. A missing catalogue is `NotFound`; a live app
    /// bound to it blocks the delete (`Bound`).
    pub async fn delete_catalogue(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
    ) -> Result<(), ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        self.repository
            .delete_components(tx.inner().await?, components_id)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Append a version to a catalogue. A missing catalogue is `NotFound`; a
    /// malformed catalogue is `InvalidCatalogue`.
    pub async fn append_version(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
        catalogue: serde_json::Value,
    ) -> Result<ComponentsVersion, ComponentsError> {
        let version = NewComponentsVersion::new(components_id, catalogue)?;
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let version = self
            .repository
            .insert_version(tx.inner().await?, org_id, &version)
            .await?;

        tx.commit().await?;

        Ok(version)
    }

    /// A catalogue's versions, newest first.
    pub async fn list_versions(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
        pagination: Pagination<ComponentsVersionId>,
    ) -> Result<Page<ComponentsVersion>, ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let versions = self
            .repository
            .list_versions(tx.inner().await?, components_id, &pagination)
            .await?;

        tx.commit().await?;

        Ok(versions)
    }

    /// A catalogue version by its per-catalogue number.
    pub async fn get_version(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
        version: Version,
    ) -> Result<Option<ComponentsVersion>, ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let version = self
            .repository
            .find_version(tx.inner().await?, components_id, version)
            .await?;

        tx.commit().await?;

        Ok(version)
    }

    /// A catalogue version by id.
    pub async fn get_version_by_id(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        version_id: ComponentsVersionId,
    ) -> Result<Option<ComponentsVersion>, ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let version = self
            .repository
            .find_version_by_id(tx.inner().await?, version_id)
            .await?;

        tx.commit().await?;

        Ok(version)
    }

    /// A catalogue's newest version.
    pub async fn latest_version(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
    ) -> Result<Option<ComponentsVersion>, ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let version = self
            .repository
            .latest_version(tx.inner().await?, components_id)
            .await?;

        tx.commit().await?;

        Ok(version)
    }

    /// Soft-delete a catalogue version. A missing version is `VersionNotFound`;
    /// a live view layout pinning it blocks the delete (`VersionPinned`); a
    /// catalogue's last live version cannot be deleted (`LastVersion`).
    pub async fn delete_version(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
        version: Version,
    ) -> Result<(), ComponentsError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;
        let raw_tx = tx.inner().await?;

        // Lock the catalogue so two concurrent deletes cannot both observe a
        // removable last-but-one version and leave the catalogue empty.
        self.repository
            .lock_components(raw_tx, components_id)
            .await?;

        if self
            .repository
            .find_version(raw_tx, components_id, version)
            .await?
            .is_none()
        {
            return Err(ComponentsError::VersionNotFound);
        }

        // A live catalogue must keep at least one version: an app is born bound
        // to a catalogue and inherits it, so an empty catalogue leaves every
        // dependent unusable.
        if self
            .repository
            .count_live_versions(raw_tx, components_id)
            .await?
            <= 1
        {
            return Err(ComponentsError::LastVersion);
        }

        self.repository
            .delete_version(raw_tx, components_id, version)
            .await?;

        tx.commit().await?;

        Ok(())
    }
}
