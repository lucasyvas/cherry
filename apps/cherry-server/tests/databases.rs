// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use cherry_core::{DatabaseId, ViewId};
use serde_json::json;
use utils::{Harness, app, catalogue, database, view};

#[tokio::test(flavor = "multi_thread")]
async fn gets_a_database() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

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
    let session = harness.tenant_session().await;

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
async fn locks_schema_after_a_view_has_rendered() {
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

    let did = session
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

    // A database without a rendered view can change schema through both
    // re-registration and PATCH.
    let mut re_registered = database("database");
    re_registered["schema"] = json!("staging");

    assert_eq!(
        session.databases.create(&re_registered).send().await.status,
        StatusCode::CREATED
    );

    let response = session
        .databases
        .update(did, &json!({ "schema": "analytics" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);

    harness
        .seed_layout(session.org, vid, cid, "SELECT 1")
        .await
        .unwrap();

    // Once a view has a layout, changing schema is a conflict.
    let response = session
        .databases
        .update(did, &json!({ "schema": "warehouse" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::CONFLICT);

    let body: serde_json::Value = response.json();

    assert_eq!(
        body["error"]["message"],
        "database schema or dialect cannot change after a view has been rendered"
    );

    assert_eq!(body["error"]["context"]["database_id"], json!(did));

    // Repeating the current schema/dialect is not a change; URLs and names
    // remain mutable.
    assert_eq!(
        session
            .databases
            .update(
                did,
                &json!({ "schema": "analytics", "dialect": "POSTGRES" })
            )
            .send()
            .await
            .status,
        StatusCode::OK
    );

    assert_eq!(
        session
            .databases
            .update(did, &json!({ "url": "postgres://user:new@localhost/db" }))
            .send()
            .await
            .status,
        StatusCode::OK
    );

    assert_eq!(
        session
            .databases
            .update(did, &json!({ "name": "database-renamed" }))
            .send()
            .await
            .status,
        StatusCode::OK
    );

    // Re-registering by name follows the same schema/dialect guard.
    let mut changed = database("database-renamed");
    changed["schema"] = json!("warehouse");

    let response = session.databases.create(&changed).send().await;

    assert_eq!(response.status, StatusCode::CONFLICT);

    let body: serde_json::Value = response.json();

    assert_eq!(body["error"]["context"]["database_id"], json!(did));

    // Rotating the URL with the same schema still succeeds.
    let mut rotated = database("database-renamed");
    rotated["url"] = json!("postgres://user:rotated@localhost/db");
    rotated["schema"] = json!("analytics");

    assert_eq!(
        session.databases.create(&rotated).send().await.status,
        StatusCode::CREATED
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_a_database() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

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

#[tokio::test(flavor = "multi_thread")]
async fn lists_databases_and_handles_missing() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let _: DatabaseId = session
        .databases
        .create(&database("database"))
        .send()
        .await
        .created("id");

    assert_eq!(session.databases.list().send().await.status, StatusCode::OK);
    assert_eq!(
        session.databases.get(DatabaseId::new()).send().await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .databases
            .update(DatabaseId::new(), &json!({ "name": "ghost" }))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .databases
            .delete(DatabaseId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn re_registers_and_rejects_duplicate_names() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    assert_eq!(
        session
            .databases
            .create(&database("database"))
            .send()
            .await
            .status,
        StatusCode::CREATED
    );

    // Re-registering an existing name updates it in place.
    assert_eq!(
        session
            .databases
            .create(&database("database"))
            .send()
            .await
            .status,
        StatusCode::CREATED
    );

    let other: DatabaseId = session
        .databases
        .create(&database("other-database"))
        .send()
        .await
        .created("id");

    assert_eq!(
        session
            .databases
            .update(other, &json!({ "name": "database" }))
            .send()
            .await
            .status,
        StatusCode::CONFLICT
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_bad_database_bodies() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let missing_dialect = session
        .databases
        .create(&json!({ "name": "a", "url": "postgres://localhost/db", "schema": "public" }))
        .send()
        .await;

    assert_eq!(missing_dialect.status, StatusCode::BAD_REQUEST);

    let bad_dialect = session
        .databases
        .create(&json!({
            "name": "b",
            "url": "postgres://localhost/db",
            "schema": "public",
            "dialect": "MYSQL"
        }))
        .send()
        .await;

    assert_eq!(bad_dialect.status, StatusCode::BAD_REQUEST);

    let bad_url = session
        .databases
        .create(&json!({
            "name": "c",
            "url": "ftp://localhost/db",
            "schema": "public",
            "dialect": "POSTGRES"
        }))
        .send()
        .await;

    assert_eq!(bad_url.status, StatusCode::BAD_REQUEST);
}
