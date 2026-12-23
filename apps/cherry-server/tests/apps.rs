// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use cherry_core::{AppId, ComponentsId, DatabaseId, ModelId, ViewId};
use serde_json::json;
use utils::{Harness, app, catalogue, database, model, view};

#[tokio::test(flavor = "multi_thread")]
async fn lists_apps() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let _: AppId = session
        .apps
        .create(&app("app", cid))
        .send()
        .await
        .created("id");

    let response = session.apps.list().send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn gets_an_app() {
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

    let response = session.apps.get(aid).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_an_app() {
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

    let response = session
        .apps
        .update(aid, &json!({ "name": "app-renamed" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_an_app() {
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

    let response = session.apps.delete(aid).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_deleting_an_app_with_a_view() {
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

    let _: ViewId = session
        .apps
        .views(aid)
        .create(&view("view-prompt", "database"))
        .send()
        .await
        .created("id");

    let response = session.apps.delete(aid).send().await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}

#[tokio::test(flavor = "multi_thread")]
async fn handles_missing_apps() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    assert_eq!(
        session.apps.get(AppId::new()).send().await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .apps
            .update(AppId::new(), &json!({ "name": "ghost" }))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session.apps.delete(AppId::new()).send().await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_creating_an_app_for_a_missing_catalogue() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let response = session
        .apps
        .create(&app("app", ComponentsId::new()))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn binds_a_model_and_rejects_an_unknown_one() {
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

    let mid: ModelId = session
        .models
        .create(&model("model"))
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
        session
            .apps
            .update(aid, &json!({ "model_id": ModelId::new() }))
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
}
