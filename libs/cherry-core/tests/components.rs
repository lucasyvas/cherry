// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components service integration, inside a scoped transaction that is never
//! committed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::components::Name;
use cherry_core::db::Actor;
use cherry_core::{ComponentsError, ComponentsId, Pagination, Version};
use utils::{Harness, catalogue_document};

#[tokio::test]
async fn creates_a_catalogue_with_its_first_version() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;

    assert_eq!(catalogue.version, Version::try_from(1u32).unwrap());
}

#[tokio::test]
async fn appends_a_catalogue_version() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let first = session.components().create_catalogue().await;

    let second = session
        .components()
        .append_catalogue_version(first.components_id)
        .await;

    assert_eq!(second.version, Version::try_from(2u32).unwrap());
    assert_eq!(second.components_id, first.components_id);
}

#[tokio::test]
async fn updates_a_catalogue_name() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let renamed = services
        .components
        .update_catalogue(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            catalogue.components_id,
            Some(Name::try_from("renamed-catalogue").unwrap()),
        )
        .await
        .unwrap();

    assert_eq!(renamed.name, "renamed-catalogue");
}

#[tokio::test]
async fn deletes_a_catalogue_version() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let first = session.components().create_catalogue().await;

    session
        .components()
        .append_catalogue_version(first.components_id)
        .await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .components
        .delete_version(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            first.components_id,
            first.version,
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn rejects_deleting_the_last_version() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let pinned = services
        .components
        .delete_version(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            catalogue.components_id,
            catalogue.version,
        )
        .await;

    assert!(matches!(pinned, Err(ComponentsError::LastVersion)));
}

#[tokio::test]
async fn rejects_deleting_a_catalogue_bound_to_an_app() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    session.apps().create_app(catalogue.components_id).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let blocked = services
        .components
        .delete_catalogue(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            catalogue.components_id,
        )
        .await;

    assert!(matches!(blocked, Err(ComponentsError::Bound)));
}

#[tokio::test]
async fn rejects_a_duplicate_catalogue_name() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    session
        .components()
        .create_catalogue_named("duplicate-catalogue")
        .await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let duplicate = services
        .components
        .create_catalogue(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            ComponentsId::new(),
            Name::try_from("duplicate-catalogue").unwrap(),
            catalogue_document(),
        )
        .await;

    assert!(matches!(duplicate, Err(ComponentsError::NameConflict)));
}

#[tokio::test]
async fn lists_and_reads_catalogues() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let name = "catalogue-lookup";
    let created = session.components().create_catalogue_named(name).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .components
        .list_catalogues(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            Pagination::first(),
        )
        .await
        .unwrap();

    assert!(page.items().iter().any(|c| c.id == created.components_id));

    let by_id = services
        .components
        .get_catalogue(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            created.components_id,
        )
        .await
        .unwrap();

    assert_eq!(by_id.map(|c| c.id), Some(created.components_id));

    let by_name = services
        .components
        .get_catalogue_by_name(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            &Name::try_from(name).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(by_name.map(|c| c.id), Some(created.components_id));

    let missing = services
        .components
        .get_catalogue(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            ComponentsId::new(),
        )
        .await
        .unwrap();

    assert!(missing.is_none());

    let unknown = services
        .components
        .get_catalogue_by_name(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            &Name::try_from("no-such-catalogue").unwrap(),
        )
        .await
        .unwrap();

    assert!(unknown.is_none());
}

#[tokio::test]
async fn reads_catalogue_versions() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let first = session.components().create_catalogue().await;

    let second = session
        .components()
        .append_catalogue_version(first.components_id)
        .await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .components
        .list_versions(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            first.components_id,
            Pagination::first(),
        )
        .await
        .unwrap();

    assert_eq!(page.items().len(), 2);

    let by_version = services
        .components
        .get_version(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            first.components_id,
            first.version,
        )
        .await
        .unwrap();

    assert_eq!(by_version.map(|v| v.id), Some(first.id));

    let by_id = services
        .components
        .get_version_by_id(Some(&mut tx.as_org()), Actor::System, org, second.id)
        .await
        .unwrap();

    assert_eq!(by_id.map(|v| v.version), Some(second.version));

    let latest = services
        .components
        .latest_version(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            first.components_id,
        )
        .await
        .unwrap();

    assert_eq!(latest.map(|v| v.version), Some(second.version));

    let absent = services
        .components
        .get_version(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            first.components_id,
            Version::new(99).unwrap(),
        )
        .await
        .unwrap();

    assert!(absent.is_none());
}

#[tokio::test]
async fn rejects_unknown_catalogues() {
    let harness = Harness::new().await;
    let org = harness.org;
    let components = &harness.services.components;
    let missing_id = ComponentsId::new();

    let not_found = components
        .update_catalogue(
            None,
            Actor::System,
            org,
            missing_id,
            Some(Name::try_from("renamed").unwrap()),
        )
        .await;

    assert!(matches!(not_found, Err(ComponentsError::NotFound)));

    // A missing catalogue is an FK violation on insert, which aborts its
    // transaction — so each call gets its own (`None` rather than a shared tx).
    let not_found = components
        .append_version(None, Actor::System, org, missing_id, catalogue_document())
        .await;

    assert!(matches!(not_found, Err(ComponentsError::NotFound)));

    let not_found = components
        .delete_catalogue(None, Actor::System, org, missing_id)
        .await;

    assert!(matches!(not_found, Err(ComponentsError::NotFound)));
}

#[tokio::test]
async fn rejects_deleting_an_unknown_version() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let absent = services
        .components
        .delete_version(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            catalogue.components_id,
            Version::new(99).unwrap(),
        )
        .await;

    assert!(matches!(absent, Err(ComponentsError::VersionNotFound)));
}

#[tokio::test]
async fn rejects_a_malformed_catalogue() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    let malformed = serde_json::json!({ "schemaVersion": "1" });

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let rejected = services
        .components
        .create_catalogue(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            ComponentsId::new(),
            Name::try_from("malformed-catalogue").unwrap(),
            malformed.clone(),
        )
        .await;

    assert!(matches!(
        rejected,
        Err(ComponentsError::InvalidCatalogue(_))
    ));

    let rejected = services
        .components
        .append_version(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            catalogue.components_id,
            malformed,
        )
        .await;

    assert!(matches!(
        rejected,
        Err(ComponentsError::InvalidCatalogue(_))
    ));
}

#[tokio::test]
async fn pages_catalogues_by_id() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    session.components().create_catalogue_named("page-a").await;
    session.components().create_catalogue_named("page-b").await;

    let newest = session.components().create_catalogue_named("page-c").await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .components
        .list_catalogues(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            Pagination::new(1, None).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(page.items().len(), 1);
    assert_eq!(page.items()[0].id, newest.components_id);
    assert!(page.next_cursor().is_some());

    let older = page.items()[0].id;

    let next = services
        .components
        .list_catalogues(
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

#[tokio::test]
async fn pages_catalogue_versions_by_id() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    session
        .components()
        .append_catalogue_version(catalogue.components_id)
        .await;

    let newest = session
        .components()
        .append_catalogue_version(catalogue.components_id)
        .await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .components
        .list_versions(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            catalogue.components_id,
            Pagination::new(1, None).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(page.items().len(), 1);
    assert_eq!(page.items()[0].id, newest.id);
    assert!(page.next_cursor().is_some());

    let older = page.items()[0].id;

    let next = services
        .components
        .list_versions(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            catalogue.components_id,
            Pagination::new(1, Some(older)).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(next.items().len(), 1);
    assert_ne!(next.items()[0].id, older);
}
