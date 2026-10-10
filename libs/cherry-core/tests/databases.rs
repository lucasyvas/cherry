// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases service integration, inside a scoped transaction that is never
//! committed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::databases::Name;
use cherry_render::Dialect;
use secrecy::ExposeSecret;
use utils::Harness;

const URL: &str = "postgres://user:pass@localhost/registered-database";

#[tokio::test]
async fn registers_a_database() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let database = session.databases().create_database(URL).await;

    assert_eq!(database.schema, "public");
    assert_eq!(database.dialect, Dialect::Postgres);
}

#[tokio::test]
async fn updates_a_database_name() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let database = session.databases().create_database(URL).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let updated = services
        .databases
        .update(
            Some(tx.as_scoped()),
            org,
            database.id,
            Some(Name::try_from("renamed-database").unwrap()),
            None,
            None,
            None,
        )
        .await
        .unwrap();

    assert_eq!(updated.name, "renamed-database");
    assert_eq!(updated.schema, "public");
    assert_eq!(updated.dialect, Dialect::Postgres);
}

#[tokio::test]
async fn decrypts_a_registered_connection_url() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let database = session.databases().create_database(URL).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let connection = services
        .databases
        .connection(tx.as_scoped(), org, database.id)
        .await
        .unwrap();

    assert_eq!(connection.url.expose_secret(), URL);
}
