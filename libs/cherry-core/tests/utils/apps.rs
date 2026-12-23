// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! App fixtures.

use cherry_core::apps::Name as AppName;
use cherry_core::db::{Actor, ScopedTx, Tx};
use cherry_core::{App, AppId, ComponentsId, OrgId, V1Services};

use super::Session;
use super::fixtures::unique;

/// App fixtures over the session's transaction.
pub struct Apps<'s, 'h> {
    services: &'h V1Services,
    org: OrgId,
    tx: &'s mut Tx<'h, ScopedTx<'h>>,
}

impl<'h> Session<'h> {
    /// App fixtures.
    pub fn apps(&mut self) -> Apps<'_, 'h> {
        Apps {
            services: self.services,
            org: self.org,
            tx: &mut self.tx,
        }
    }
}

impl Apps<'_, '_> {
    /// Create an app bound to a catalogue, with an auto-generated name.
    pub async fn create_app(&mut self, components_id: ComponentsId) -> App {
        let services = self.services;
        let org = self.org;

        services
            .apps
            .create(
                Some(&mut self.tx.as_org()),
                Actor::System,
                org,
                AppId::new(),
                AppName::try_from(unique("app")).unwrap(),
                components_id,
            )
            .await
            .unwrap()
    }
}
