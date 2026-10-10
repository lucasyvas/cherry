// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models service integration, inside a scoped transaction that is never
//! committed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::ModelName;
use secrecy::ExposeSecret;
use utils::Harness;

const URL: &str = "http://localhost:8080/v1";
const KEY: &str = "sk-model-key";

#[tokio::test]
async fn creates_a_model() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let model = session.models().create_model_named("create-model").await;

    assert_eq!(model.model, "create-model");
}

#[tokio::test]
async fn updates_a_model_name() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let model = session.models().create_model_named("update-model").await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let updated = services
        .models
        .update(
            Some(tx.as_scoped()),
            org,
            model.id,
            Some(ModelName::try_from("renamed-model").unwrap()),
            None,
            None,
        )
        .await
        .unwrap();

    assert_eq!(updated.model, "renamed-model");
    assert_eq!(updated.open_ai_key, model.open_ai_key);
}

#[tokio::test]
async fn decrypts_a_model_api_key() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let model = session.models().create_model_named("ai-config").await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let config = services
        .models
        .ai_config(tx.as_scoped(), org, model.id)
        .await
        .unwrap();

    assert_eq!(config.model, "ai-config");
    assert_eq!(config.base_url, URL);
    assert_eq!(config.api_key.expose_secret(), KEY);
}
