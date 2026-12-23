// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The integration session: a scoped transaction on the harness's seeded org,
//! with domain facades for fixtures (`session.components()`, `.databases()`,
//! …). The transaction is never committed, so every mutation rolls back.

use cherry_core::db::{Actor, ScopedTx, Tx};
use cherry_core::{OrgId, V1Services};

use super::Harness;
use super::fixtures::ViewFixture;

/// A scoped transaction over the seeded org, with the services for fixtures and
/// direct calls. The services are a `Copy` reference back to the harness, so
/// reading `services` and borrowing `tx` for a call do not conflict.
pub struct Session<'h> {
    /// The wired v1 services.
    pub services: &'h V1Services,
    /// The seeded org id.
    pub org: OrgId,
    /// The held scoped transaction.
    pub tx: Tx<'h, ScopedTx<'h>>,
}

impl<'h> Session<'h> {
    /// Begin a scoped transaction on the harness's seeded org.
    pub(crate) async fn begin(harness: &'h Harness) -> Self {
        let org = harness.org;

        let tx = Tx::scoped(&harness.pool, org, Actor::System, None)
            .await
            .expect("scoped transaction");

        Self {
            services: &harness.services,
            org,
            tx,
        }
    }

    /// Build a renderable view and the chain it hangs off.
    pub async fn renderable_view(&mut self) -> ViewFixture {
        let catalogue = self.components().create_catalogue().await;

        let database = self
            .databases()
            .create_database("postgres://user:pass@localhost/fixture")
            .await;

        let app = self.apps().create_app(catalogue.components_id).await;
        let view = self.views().create_view(app.id, &database).await;

        ViewFixture {
            catalogue,
            database,
            app,
            view,
        }
    }
}
