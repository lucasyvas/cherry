// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views service integration, inside a scoped transaction that is never
//! committed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::AppsError;
use utils::{Harness, catalogue_document};

const URL: &str = "postgres://user:pass@localhost/view-fixture";

#[tokio::test]
async fn creates_a_view() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    let database = session.databases().create_database(URL).await;
    let app = session.apps().create_app(catalogue.components_id).await;
    let view = session.views().create_view(app.id, &database).await;

    assert_eq!(view.app_id, app.id);
    assert_eq!(view.components_id, catalogue.components_id);
    assert_eq!(view.database_id, database.id);
}

#[tokio::test]
async fn returns_none_when_a_view_has_no_layout() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let layout = services
        .views
        .latest_layout(Some(&mut tx.as_org()), org, fixture.view.id)
        .await
        .unwrap();

    assert!(layout.is_none());
}

#[tokio::test]
async fn upserts_a_view_layout() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .views
        .upsert_layout(
            Some(&mut tx.as_org()),
            org,
            fixture.view.id,
            fixture.catalogue.components_id,
            fixture.catalogue.id,
            "SELECT 1",
        )
        .await
        .unwrap();

    let layout = services
        .views
        .find_layout(
            Some(&mut tx.as_org()),
            org,
            fixture.view.id,
            fixture.catalogue.id,
        )
        .await
        .unwrap()
        .expect("the layout was upserted");

    assert_eq!(layout.query, "SELECT 1");
}

#[tokio::test]
async fn returns_the_newest_rendered_version() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .views
        .upsert_layout(
            Some(&mut tx.as_org()),
            org,
            fixture.view.id,
            fixture.catalogue.components_id,
            fixture.catalogue.id,
            "SELECT 1",
        )
        .await
        .unwrap();

    // A newer catalogue version exists but has no layout yet.
    services
        .components
        .append_version(
            Some(&mut tx.as_org()),
            org,
            fixture.catalogue.components_id,
            catalogue_document(),
        )
        .await
        .unwrap();

    let latest = services
        .views
        .latest_layout(Some(&mut tx.as_org()), org, fixture.view.id)
        .await
        .unwrap()
        .expect("a rendered version is returned");

    assert_eq!(latest.components_version_id, fixture.catalogue.id);
}

#[tokio::test]
async fn rejects_deleting_an_app_with_a_live_view() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let blocked = services
        .apps
        .delete(Some(&mut tx.as_org()), org, fixture.app.id)
        .await;

    assert!(matches!(blocked, Err(AppsError::HasViews)));
}
