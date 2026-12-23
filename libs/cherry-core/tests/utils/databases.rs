// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Database definition fixtures.

use cherry_core::databases::{ConnectionUrl, Name as DatabaseName, Schema};
use cherry_core::db::{Actor, ScopedTx, Tx};
use cherry_core::{Database, OrgId, V1Services};
use cherry_render::Dialect;
use std::str::FromStr;

use super::Session;
use super::fixtures::unique;

/// Database definition fixtures over the session's transaction.
pub struct Databases<'s, 'h> {
    services: &'h V1Services,
    org: OrgId,
    tx: &'s mut Tx<'h, ScopedTx<'h>>,
}

impl<'h> Session<'h> {
    /// Database definition fixtures.
    pub fn databases(&mut self) -> Databases<'_, 'h> {
        Databases {
            services: self.services,
            org: self.org,
            tx: &mut self.tx,
        }
    }
}

impl Databases<'_, '_> {
    /// Register a database definition with an auto-generated name.
    pub async fn create_database(&mut self, url: &str) -> Database {
        let services = self.services;
        let org = self.org;

        services
            .databases
            .register(
                Some(self.tx.as_scoped()),
                Actor::System,
                org,
                DatabaseName::try_from(unique("db")).unwrap(),
                ConnectionUrl::try_from(url).unwrap(),
                Schema::try_from("public").unwrap(),
                Dialect::from_str("POSTGRES").unwrap(),
            )
            .await
            .unwrap()
    }
}
