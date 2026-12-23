// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! View intent fixtures.

use cherry_core::db::{Actor, ScopedTx, Tx};
use cherry_core::{AppId, Database, OrgId, PromptText, V1Services, View};

use super::Session;

/// View intent fixtures over the session's transaction.
pub struct Views<'s, 'h> {
    services: &'h V1Services,
    org: OrgId,
    tx: &'s mut Tx<'h, ScopedTx<'h>>,
}

impl<'h> Session<'h> {
    /// View intent fixtures.
    pub fn views(&mut self) -> Views<'_, 'h> {
        Views {
            services: self.services,
            org: self.org,
            tx: &mut self.tx,
        }
    }
}

impl Views<'_, '_> {
    /// Create a view intent against a registered database.
    pub async fn create_view(&mut self, app_id: AppId, database: &Database) -> View {
        let services = self.services;
        let org = self.org;

        services
            .views
            .create(
                Some(&mut self.tx.as_org()),
                Actor::System,
                org,
                app_id,
                PromptText::try_from("view-prompt").unwrap(),
                database.name.clone(),
            )
            .await
            .unwrap()
    }
}
