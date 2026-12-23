// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps service integration, inside a scoped transaction that is never
//! committed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::apps::Name as AppName;
use cherry_core::db::Actor;
use cherry_core::{AppId, AppsError, ComponentsId, Pagination};
use utils::Harness;

#[tokio::test]
async fn creates_an_app() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    let app = session.apps().create_app(catalogue.components_id).await;

    assert_eq!(app.components_id, catalogue.components_id);
}

#[tokio::test]
async fn updates_an_app_name() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    let app = session.apps().create_app(catalogue.components_id).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let renamed = services
        .apps
        .update(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            app.id,
            Some(AppName::try_from("renamed-app").unwrap()),
            None,
        )
        .await
        .unwrap();

    assert_eq!(renamed.name, "renamed-app");
    assert_eq!(renamed.components_id, catalogue.components_id);
}

#[tokio::test]
async fn rejects_creating_an_app_for_a_missing_catalogue() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let missing = ComponentsId::new();

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let error = services
        .apps
        .create(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            AppId::new(),
            AppName::try_from("orphan-app").unwrap(),
            missing,
        )
        .await;

    assert!(matches!(error, Err(AppsError::ComponentsNotFound(id)) if id == missing));
}

#[tokio::test]
async fn pages_apps_by_id() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;

    session.apps().create_app(catalogue.components_id).await;
    session.apps().create_app(catalogue.components_id).await;
    let newest = session.apps().create_app(catalogue.components_id).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .apps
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
        .apps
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
