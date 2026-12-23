// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use cherry_core::{AppId, DatabaseId, ModelId, ViewId};
use serde_json::json;

use utils::{
    Harness, Session, app, catalogue, catalogue_document, database, model, reachable_database, view,
};

#[tokio::test(flavor = "multi_thread")]
async fn updates_a_view() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let aid = session
        .apps
        .create(&app("app", cid))
        .send()
        .await
        .created("id");

    let _: DatabaseId = session
        .databases
        .create(&database("database"))
        .send()
        .await
        .created("id");

    let vid = session
        .apps
        .views(aid)
        .create(&view("view-prompt", "database"))
        .send()
        .await
        .created("id");

    let response = session
        .apps
        .views(aid)
        .update(vid, &json!({ "prompt": "view-prompt-renamed" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_a_view() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let aid = session
        .apps
        .create(&app("app", cid))
        .send()
        .await
        .created("id");

    let _: DatabaseId = session
        .databases
        .create(&database("database"))
        .send()
        .await
        .created("id");

    let vid = session
        .apps
        .views(aid)
        .create(&view("view-prompt", "database"))
        .send()
        .await
        .created("id");

    let response = session.apps.views(aid).delete(vid).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

/// Build a catalogue, database, app, and view; return the app and view ids.
async fn view_fixture(session: &Session) -> (AppId, ViewId) {
    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let aid = session
        .apps
        .create(&app("app", cid))
        .send()
        .await
        .created("id");

    let _: DatabaseId = session
        .databases
        .create(&database("database"))
        .send()
        .await
        .created("id");

    let vid = session
        .apps
        .views(aid)
        .create(&view("view-prompt", "database"))
        .send()
        .await
        .created("id");

    (aid, vid)
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_an_apps_views() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;
    let (aid, _vid) = view_fixture(&session).await;

    assert_eq!(
        session.apps.views(aid).list().send().await.status,
        StatusCode::OK
    );
    assert_eq!(
        session.apps.views(AppId::new()).list().send().await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn gets_a_view_without_a_layout() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;
    let (aid, vid) = view_fixture(&session).await;

    assert_eq!(
        session.apps.views(aid).get(vid).send().await.status,
        StatusCode::OK
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .get_version(vid, 1)
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .get(ViewId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .get_version(ViewId::new(), 1)
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn materializes_a_stored_layout() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let aid = session
        .apps
        .create(&app("app", cid))
        .send()
        .await
        .created("id");

    let _: DatabaseId = session
        .databases
        .create(&reachable_database("database", &harness.app_database_url))
        .send()
        .await
        .created("id");

    let vid = session
        .apps
        .views(aid)
        .create(&view("view-prompt", "database"))
        .send()
        .await
        .created("id");

    harness
        .seed_layout(
            session.org,
            vid,
            cid,
            "SELECT json_build_object('ok', true)::text",
        )
        .await
        .unwrap();

    // The unversioned GET resolves the stored layout's version.
    assert_eq!(
        session.apps.views(aid).get(vid).send().await.status,
        StatusCode::OK
    );
    // The versioned GET returns the layout pinned to that exact version.
    assert_eq!(
        session
            .apps
            .views(aid)
            .get_version(vid, 1)
            .send()
            .await
            .status,
        StatusCode::OK
    );
    // A supplied parameter the stored query does not bind is a 400, not a no-op.
    assert_eq!(
        session
            .apps
            .views(aid)
            .get(vid)
            .query(&[("unknown", "1")])
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .get_version(vid, 1)
            .query(&[("unknown", "1")])
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );

    // A version pinned by a live layout cannot be deleted, even when the
    // catalogue has another live version.
    let appended = session
        .components
        .versions(cid)
        .create(&json!({ "catalogue": catalogue_document() }))
        .send()
        .await;

    assert_eq!(appended.status, StatusCode::CREATED);

    assert_eq!(
        session
            .components
            .versions(cid)
            .delete(1)
            .send()
            .await
            .status,
        StatusCode::CONFLICT
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_rendering_unknown_views_and_versions() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;
    let (aid, vid) = view_fixture(&session).await;

    assert_eq!(
        session
            .apps
            .views(aid)
            .render(ViewId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .render_version(vid, 99)
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_creating_and_updating_with_unknown_inputs() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;
    let (aid, vid) = view_fixture(&session).await;

    assert_eq!(
        session
            .apps
            .views(AppId::new())
            .create(&view("view-prompt", "database"))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .create(&view("view-prompt", "unregistered"))
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .update(ViewId::new(), &json!({ "prompt": "renamed" }))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .delete(ViewId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .update(vid, &json!({ "database": "unregistered" }))
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn accepts_a_render_and_reports_a_missing_version() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("render-catalogue"))
        .send()
        .await
        .created("components_id");

    let aid = session
        .apps
        .create(&app("render-app", cid))
        .send()
        .await
        .created("id");

    let _: DatabaseId = session
        .databases
        .create(&database("render-database"))
        .send()
        .await
        .created("id");

    let vid = session
        .apps
        .views(aid)
        .create(&view("render-prompt", "render-database"))
        .send()
        .await
        .created("id");

    // Bind a model whose endpoint is unreachable, so the background render
    // fails fast rather than reaching a real provider.
    let mid: ModelId = session
        .models
        .create(&model("render-model"))
        .send()
        .await
        .created("id");

    assert_eq!(
        session
            .apps
            .update(aid, &json!({ "model_id": mid }))
            .send()
            .await
            .status,
        StatusCode::OK
    );

    assert_eq!(
        session.apps.views(aid).render(vid).send().await.status,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .render_version(vid, 1)
            .send()
            .await
            .status,
        StatusCode::ACCEPTED
    );

    assert_eq!(
        session
            .apps
            .views(aid)
            .render_version(vid, 99)
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .apps
            .views(aid)
            .render(ViewId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_layout_that_cannot_run_is_a_server_error() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("broken-catalogue"))
        .send()
        .await
        .created("components_id");

    let aid = session
        .apps
        .create(&app("broken-app", cid))
        .send()
        .await
        .created("id");

    let _: DatabaseId = session
        .databases
        .create(&reachable_database(
            "broken-database",
            &harness.app_database_url,
        ))
        .send()
        .await
        .created("id");

    let vid = session
        .apps
        .views(aid)
        .create(&view("broken-prompt", "broken-database"))
        .send()
        .await
        .created("id");

    // `SELECT 1` returns one row with one non-JSON column, so materialization
    // fails against the pinned catalogue — an internal defect, not a conflict.
    harness
        .seed_layout(session.org, vid, cid, "SELECT 1")
        .await
        .unwrap();

    assert_eq!(
        session
            .apps
            .views(aid)
            .get_version(vid, 1)
            .send()
            .await
            .status,
        StatusCode::INTERNAL_SERVER_ERROR
    );
}
