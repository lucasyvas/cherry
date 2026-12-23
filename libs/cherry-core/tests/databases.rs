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

use cherry_core::databases::{ConnectionUrl, Name, Schema};
use cherry_core::db::Actor;
use cherry_core::{DatabaseId, DatabasesError, Pagination};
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
            Actor::System,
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
        .connection(tx.as_scoped(), Actor::System, org, database.id)
        .await
        .unwrap();

    assert_eq!(connection.url.expose_secret(), URL);
}

#[tokio::test]
async fn re_registers_a_database_by_name() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let name = Name::try_from("re-registered-db").unwrap();

    let first = services
        .databases
        .register(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            name.clone(),
            ConnectionUrl::try_from(URL).unwrap(),
            Schema::try_from("public").unwrap(),
            Dialect::Postgres,
        )
        .await
        .unwrap();

    let again = services
        .databases
        .register(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            name,
            ConnectionUrl::try_from("postgres://user:pass@localhost/rotated").unwrap(),
            Schema::try_from("public").unwrap(),
            Dialect::Postgres,
        )
        .await
        .unwrap();

    assert_eq!(again.id, first.id);
    assert_eq!(again.secret_id, first.secret_id);

    let connection = services
        .databases
        .connection(tx.as_scoped(), Actor::System, org, first.id)
        .await
        .unwrap();

    assert_eq!(
        connection.url.expose_secret(),
        "postgres://user:pass@localhost/rotated"
    );
}

#[tokio::test]
async fn reads_and_lists_databases() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let database = session.databases().create_database(URL).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let fetched = services
        .databases
        .get(Some(&mut tx.as_org()), Actor::System, org, database.id)
        .await
        .unwrap();

    assert_eq!(fetched.map(|d| d.id), Some(database.id));

    let by_name = services
        .databases
        .by_name(Some(&mut tx.as_org()), Actor::System, org, &database.name)
        .await
        .unwrap();

    assert_eq!(by_name.map(|d| d.id), Some(database.id));

    let absent = services
        .databases
        .get(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            DatabaseId::new(),
        )
        .await
        .unwrap();

    assert!(absent.is_none());

    let page = services
        .databases
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            Pagination::first(),
        )
        .await
        .unwrap();

    assert!(page.items().iter().any(|d| d.id == database.id));
}

#[tokio::test]
async fn updates_a_database_url_and_schema() {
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
            Actor::System,
            org,
            database.id,
            None,
            Some(ConnectionUrl::try_from("postgres://user:pass@localhost/other").unwrap()),
            Some(Schema::try_from("analytics").unwrap()),
            None,
        )
        .await
        .unwrap();

    assert_eq!(updated.schema, "analytics");
    assert_eq!(updated.secret_id, database.secret_id);

    let connection = services
        .databases
        .connection(tx.as_scoped(), Actor::System, org, database.id)
        .await
        .unwrap();

    assert_eq!(
        connection.url.expose_secret(),
        "postgres://user:pass@localhost/other"
    );
    assert_eq!(connection.schema, "analytics");
}

#[tokio::test]
async fn rejects_updating_a_missing_database() {
    let harness = Harness::new().await;
    let org = harness.org;
    let services = &harness.services;

    let not_found = services
        .databases
        .update(
            None,
            Actor::System,
            org,
            DatabaseId::new(),
            Some(Name::try_from("ghost").unwrap()),
            None,
            None,
            None,
        )
        .await;

    assert!(matches!(not_found, Err(DatabasesError::NotFound)));
}

#[tokio::test]
async fn rejects_a_duplicate_database_name() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .databases
        .register(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            Name::try_from("duplicate-db-a").unwrap(),
            ConnectionUrl::try_from(URL).unwrap(),
            Schema::try_from("public").unwrap(),
            Dialect::Postgres,
        )
        .await
        .unwrap();

    let second = services
        .databases
        .register(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            Name::try_from("duplicate-db-b").unwrap(),
            ConnectionUrl::try_from(URL).unwrap(),
            Schema::try_from("public").unwrap(),
            Dialect::Postgres,
        )
        .await
        .unwrap();

    let conflict = services
        .databases
        .update(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            second.id,
            Some(Name::try_from("duplicate-db-a").unwrap()),
            None,
            None,
            None,
        )
        .await;

    assert!(matches!(conflict, Err(DatabasesError::NameConflict)));
}

#[tokio::test]
async fn rejects_a_missing_connection() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let missing = services
        .databases
        .connection(tx.as_scoped(), Actor::System, org, DatabaseId::new())
        .await;

    assert!(matches!(missing, Err(DatabasesError::NotFound)));
}

#[tokio::test]
async fn deletes_a_database() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let database = session.databases().create_database(URL).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .databases
        .delete(Some(&mut tx.as_org()), Actor::System, org, database.id)
        .await
        .unwrap();

    let gone = services
        .databases
        .get(Some(&mut tx.as_org()), Actor::System, org, database.id)
        .await
        .unwrap();

    assert!(gone.is_none());
}

#[tokio::test]
async fn rejects_deleting_a_database_with_views() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let blocked = services
        .databases
        .delete(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.database.id,
        )
        .await;

    assert!(matches!(blocked, Err(DatabasesError::HasViews)));
}

#[tokio::test]
async fn pages_databases_by_id() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    session
        .databases()
        .create_database("postgres://user:pass@localhost/a")
        .await;

    session
        .databases()
        .create_database("postgres://user:pass@localhost/b")
        .await;

    let newest = session
        .databases()
        .create_database("postgres://user:pass@localhost/c")
        .await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .databases
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            Pagination::new(1, None).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(page.items().len(), 1);
    assert_eq!(page.items()[0].id, newest.id);
    assert!(page.next_cursor().is_some());

    let older = page.items()[0].id;

    let next = services
        .databases
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            Pagination::new(1, Some(older)).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(next.items().len(), 1);
    assert_ne!(next.items()[0].id, older);
}
