// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use cherry_core::{AppId, ComponentsId};
use serde_json::json;
use utils::{Harness, catalogue, catalogue_document};

#[tokio::test(flavor = "multi_thread")]
async fn updates_a_catalogue() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let response = session
        .components
        .update(cid, &json!({ "name": "catalogue-renamed" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn appends_a_catalogue_version() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let response = session
        .components
        .versions(cid)
        .create(&json!({ "catalogue": catalogue_document() }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::CREATED);
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_a_catalogue() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let response = session.components.delete(cid).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_deleting_the_last_version() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let response = session.components.versions(cid).delete(1).send().await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_deleting_a_catalogue_bound_to_an_app() {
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
        .create(&utils::app("app", cid))
        .send()
        .await
        .created("id");

    let response = session.components.delete(cid).send().await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}

#[tokio::test(flavor = "multi_thread")]
async fn last_version_deletes_cannot_race() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    for round in 0..8 {
        let cid = session
            .components
            .create(&catalogue(&format!("race-{round}")))
            .send()
            .await
            .created("components_id");

        let response = session
            .components
            .versions(cid)
            .create(&json!({ "catalogue": catalogue_document() }))
            .send()
            .await;

        assert_eq!(response.status, StatusCode::CREATED);

        let version_one = session.components.versions(cid).delete(1);
        let version_two = session.components.versions(cid).delete(2);

        let (one, two) = tokio::join!(version_one.send(), version_two.send());
        let statuses = [one.status, two.status];

        assert_eq!(
            statuses.iter().filter(|s| **s == StatusCode::OK).count(),
            1,
            "round {round}: {statuses:?}"
        );

        assert_eq!(
            statuses
                .iter()
                .filter(|s| **s == StatusCode::CONFLICT)
                .count(),
            1,
            "round {round}: {statuses:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_and_gets_catalogues() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    assert_eq!(
        session.components.list().send().await.status,
        StatusCode::OK
    );
    assert_eq!(
        session.components.get(cid).send().await.status,
        StatusCode::OK
    );
    assert_eq!(
        session
            .components
            .get(ComponentsId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_and_gets_catalogue_versions() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    assert_eq!(
        session.components.versions(cid).list().send().await.status,
        StatusCode::OK
    );
    assert_eq!(
        session.components.versions(cid).get(1).send().await.status,
        StatusCode::OK
    );
    assert_eq!(
        session.components.versions(cid).get(99).send().await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_a_catalogue_version() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    assert_eq!(
        session
            .components
            .versions(cid)
            .create(&json!({ "catalogue": catalogue_document() }))
            .send()
            .await
            .status,
        StatusCode::CREATED
    );

    assert_eq!(
        session
            .components
            .versions(cid)
            .delete(1)
            .send()
            .await
            .status,
        StatusCode::OK
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_unknown_catalogues_and_versions() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let cid = session
        .components
        .create(&catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    assert_eq!(
        session
            .components
            .update(ComponentsId::new(), &json!({ "name": "ghost" }))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .components
            .delete(ComponentsId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .components
            .versions(ComponentsId::new())
            .create(&json!({ "catalogue": catalogue_document() }))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .components
            .versions(cid)
            .delete(99)
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_duplicate_names_and_malformed_catalogues() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let _: ComponentsId = session
        .components
        .create(&catalogue("duplicated"))
        .send()
        .await
        .created("components_id");

    assert_eq!(
        session
            .components
            .create(&catalogue("duplicated"))
            .send()
            .await
            .status,
        StatusCode::CONFLICT
    );

    assert_eq!(
        session
            .components
            .create(&json!({ "name": "malformed", "catalogue": { "schemaVersion": "1" } }))
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );

    let cid = session
        .components
        .create(&catalogue("versioned"))
        .send()
        .await
        .created("components_id");

    assert_eq!(
        session
            .components
            .versions(cid)
            .create(&json!({ "catalogue": { "schemaVersion": "1" } }))
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_duplicate_name_on_rename() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let _: ComponentsId = session
        .components
        .create(&catalogue("first-name"))
        .send()
        .await
        .created("components_id");

    let second = session
        .components
        .create(&catalogue("second-name"))
        .send()
        .await
        .created("components_id");

    assert_eq!(
        session
            .components
            .update(second, &json!({ "name": "first-name" }))
            .send()
            .await
            .status,
        StatusCode::CONFLICT
    );
}
