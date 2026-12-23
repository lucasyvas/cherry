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

use cherry_core::databases::Name;
use cherry_core::db::Actor;
use cherry_core::{AppId, AppsError, Pagination, PromptText, ViewId, ViewsError};
use utils::{Harness, catalogue_document, surface_layout};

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
        .latest_layout(Some(&mut tx.as_org()), Actor::System, org, fixture.view.id)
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
            Actor::System,
            org,
            cherry_core::views::ViewLayout::new(
                fixture.view.id,
                fixture.catalogue.components_id,
                fixture.catalogue.id,
                "SELECT 1".to_owned(),
                surface_layout(),
            ),
        )
        .await
        .unwrap();

    let layout = services
        .views
        .find_layout(
            Some(&mut tx.as_org()),
            Actor::System,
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
            Actor::System,
            org,
            cherry_core::views::ViewLayout::new(
                fixture.view.id,
                fixture.catalogue.components_id,
                fixture.catalogue.id,
                "SELECT 1".to_owned(),
                surface_layout(),
            ),
        )
        .await
        .unwrap();

    // A newer catalogue version exists but has no layout yet.
    services
        .components
        .append_version(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.catalogue.components_id,
            catalogue_document(),
        )
        .await
        .unwrap();

    let latest = services
        .views
        .latest_layout(Some(&mut tx.as_org()), Actor::System, org, fixture.view.id)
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
        .delete(Some(&mut tx.as_org()), Actor::System, org, fixture.app.id)
        .await;

    assert!(matches!(blocked, Err(AppsError::HasViews)));
}

#[tokio::test]
async fn lists_an_apps_views() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .views
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            Pagination::first(),
        )
        .await
        .unwrap();

    assert!(page.items().iter().any(|v| v.id == fixture.view.id));

    let unknown = services
        .views
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            AppId::new(),
            Pagination::first(),
        )
        .await;

    assert!(matches!(unknown, Err(ViewsError::AppNotFound(_))));
}

#[tokio::test]
async fn gets_a_view_and_returns_none_for_an_unknown_one() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let fetched = services
        .views
        .get(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
        )
        .await
        .unwrap();

    assert_eq!(fetched.map(|v| v.id), Some(fixture.view.id));

    let absent = services
        .views
        .get(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            ViewId::new(),
        )
        .await
        .unwrap();

    assert!(absent.is_none());
}

#[tokio::test]
async fn rejects_an_unknown_app_and_database_on_create() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    let database = session.databases().create_database(URL).await;
    let app = session.apps().create_app(catalogue.components_id).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let missing_app = services
        .views
        .create(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            AppId::new(),
            PromptText::try_from("prompt").unwrap(),
            database.name.clone(),
        )
        .await;

    assert!(matches!(missing_app, Err(ViewsError::AppNotFound(_))));

    let missing_database = services
        .views
        .create(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            app.id,
            PromptText::try_from("prompt").unwrap(),
            Name::try_from("unregistered-database").unwrap(),
        )
        .await;

    assert!(matches!(
        missing_database,
        Err(ViewsError::DatabaseNotFound(_))
    ));
}

#[tokio::test]
async fn updates_a_view_prompt_and_database() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let other = session
        .databases()
        .create_database("postgres://user:pass@localhost/other-view-db")
        .await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let updated = services
        .views
        .update(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            Some(PromptText::try_from("updated-prompt").unwrap()),
            Some(other.name.clone()),
        )
        .await
        .unwrap();

    assert_eq!(updated.prompt, "updated-prompt");
    assert_eq!(updated.database_id, other.id);
}

#[tokio::test]
async fn rejects_updating_a_missing_view_or_unknown_database() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let not_found = services
        .views
        .update(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            ViewId::new(),
            None,
            None,
        )
        .await;

    assert!(matches!(not_found, Err(ViewsError::NotFound)));

    let bad_database = services
        .views
        .update(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            None,
            Some(Name::try_from("unregistered-database").unwrap()),
        )
        .await;

    assert!(matches!(bad_database, Err(ViewsError::DatabaseNotFound(_))));
}

#[tokio::test]
async fn find_layout_returns_none_when_absent() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let layout = services
        .views
        .find_layout(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.view.id,
            fixture.catalogue.id,
        )
        .await
        .unwrap();

    assert!(layout.is_none());
}

#[tokio::test]
async fn deletes_a_view() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .views
        .delete(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
        )
        .await
        .unwrap();

    let gone = services
        .views
        .get(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
        )
        .await
        .unwrap();

    assert!(gone.is_none());
}

#[tokio::test]
async fn pages_views_by_id() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;

    let database = session
        .databases()
        .create_database("postgres://user:pass@localhost/pages-views")
        .await;

    let app = session.apps().create_app(catalogue.components_id).await;

    session.views().create_view(app.id, &database).await;
    session.views().create_view(app.id, &database).await;

    let newest = session.views().create_view(app.id, &database).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .views
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            app.id,
            Pagination::new(1, None).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(page.items().len(), 1);
    assert_eq!(page.items()[0].id, newest.id);
    assert!(page.next_cursor().is_some());

    let older = page.items()[0].id;

    let next = services
        .views
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            app.id,
            Pagination::new(1, Some(older)).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(next.items().len(), 1);
    assert_ne!(next.items()[0].id, older);
}
