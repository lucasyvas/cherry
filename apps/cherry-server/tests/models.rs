// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use serde_json::json;
use utils::{Harness, model};

#[tokio::test(flavor = "multi_thread")]
async fn gets_a_model() {
    let harness = Harness::new().await;
    let session = harness.session().await;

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
    let session = harness.session().await;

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
    let session = harness.session().await;

    let mid = session
        .models
        .create(&model("model"))
        .send()
        .await
        .created("id");

    let response = session.models.delete(mid).send().await;

    assert_eq!(response.status, StatusCode::OK);
}
