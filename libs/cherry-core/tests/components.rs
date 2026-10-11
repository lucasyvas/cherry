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
use cherry_core::{ComponentsError, ComponentsId, Version};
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
        .delete_catalogue(Some(&mut tx.as_org()), org, catalogue.components_id)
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
            org,
            ComponentsId::new(),
            Name::try_from("duplicate-catalogue").unwrap(),
            catalogue_document(),
        )
        .await;

    assert!(matches!(duplicate, Err(ComponentsError::NameConflict)));
}
