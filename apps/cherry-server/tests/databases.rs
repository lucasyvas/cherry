// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use cherry_core::ViewId;
use serde_json::json;
use utils::{Harness, app, catalogue, database, view};

#[tokio::test(flavor = "multi_thread")]
async fn gets_a_database() {
    let harness = Harness::new().await;
    let session = harness.session().await;

    let did = session
        .databases
        .create(&database("database"))
        .send()
        .await
        .created("id");

    let response = session.databases.get(did).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_a_database() {
    let harness = Harness::new().await;
    let session = harness.session().await;

    let did = session
        .databases
        .create(&database("database"))
        .send()
        .await
        .created("id");

    let response = session
        .databases
        .update(did, &json!({ "name": "database-renamed" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_a_database() {
    let harness = Harness::new().await;
    let session = harness.session().await;

    let did = session
        .databases
        .create(&database("database"))
        .send()
        .await
        .created("id");

    let response = session.databases.delete(did).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_deleting_a_database_used_by_a_view() {
    let harness = Harness::new().await;
    let session = harness.session().await;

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

    let did = session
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

    let response = session.databases.delete(did).send().await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}
