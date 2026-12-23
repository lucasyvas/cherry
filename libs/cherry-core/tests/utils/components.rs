// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Component catalogue fixtures.

use cherry_core::components::Name as ComponentsName;
use cherry_core::db::{Actor, ScopedTx, Tx};
use cherry_core::{ComponentsId, ComponentsVersion, OrgId, V1Services};

use super::Session;
use super::fixtures::{catalogue_document, unique};

/// Component catalogue fixtures over the session's transaction.
pub struct Components<'s, 'h> {
    services: &'h V1Services,
    org: OrgId,
    tx: &'s mut Tx<'h, ScopedTx<'h>>,
}

impl<'h> Session<'h> {
    /// Component catalogue fixtures.
    pub fn components(&mut self) -> Components<'_, 'h> {
        Components {
            services: self.services,
            org: self.org,
            tx: &mut self.tx,
        }
    }
}

impl Components<'_, '_> {
    /// Create a catalogue with an auto-generated name.
    pub async fn create_catalogue(&mut self) -> ComponentsVersion {
        self.create_catalogue_named(&unique("cat")).await
    }

    /// Create a catalogue under an explicit name.
    pub async fn create_catalogue_named(&mut self, name: &str) -> ComponentsVersion {
        let services = self.services;
        let org = self.org;

        services
            .components
            .create_catalogue(
                Some(&mut self.tx.as_org()),
                Actor::System,
                org,
                ComponentsId::new(),
                ComponentsName::try_from(name).unwrap(),
                catalogue_document(),
            )
            .await
            .unwrap()
    }

    /// Append a version to a catalogue.
    pub async fn append_catalogue_version(
        &mut self,
        components_id: ComponentsId,
    ) -> ComponentsVersion {
        let services = self.services;
        let org = self.org;

        services
            .components
            .append_version(
                Some(&mut self.tx.as_org()),
                Actor::System,
                org,
                components_id,
                catalogue_document(),
            )
            .await
            .unwrap()
    }
}
