// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use cherry_core::ModelId;
use serde_json::json;
use utils::{Harness, app, catalogue, model};

#[tokio::test(flavor = "multi_thread")]
async fn gets_a_model() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let mid = session
        .models
        .create(&model("model"))
        .send()
        .await
        .created("id");

    let response = session.models.get(mid).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_a_model() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let mid = session
        .models
        .create(&model("model"))
        .send()
        .await
        .created("id");

    let response = session
        .models
        .update(mid, &json!({ "model": "model-renamed" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_a_model() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let mid = session
        .models
        .create(&model("model"))
        .send()
        .await
        .created("id");

    let response = session.models.delete(mid).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_models_and_handles_missing() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let _: ModelId = session
        .models
        .create(&model("model"))
        .send()
        .await
        .created("id");

    assert_eq!(session.models.list().send().await.status, StatusCode::OK);
    assert_eq!(
        session.models.get(ModelId::new()).send().await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session
            .models
            .update(ModelId::new(), &json!({ "model": "ghost" }))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        session.models.delete(ModelId::new()).send().await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_malformed_model_body() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let response = session.models.create(&json!({ "model": "m" })).send().await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_a_model_api_key() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    let mid = session
        .models
        .create(&model("model"))
        .send()
        .await
        .created("id");

    let response = session
        .models
        .update(mid, &json!({ "api_key": "sk-rotated" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_deleting_a_model_bound_to_an_app() {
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

    session
        .apps
        .update(aid, &json!({ "model_id": mid }))
        .send()
        .await
        .ok();

    let response = session.models.delete(mid).send().await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}
