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

use cherry_core::db::Actor;
use cherry_core::{ModelId, ModelName};
use cherry_core::{ModelsError, OpenAiUrl, Pagination, SecretValue};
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
            Actor::System,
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
        .ai_config(tx.as_scoped(), Actor::System, org, model.id)
        .await
        .unwrap();

    assert_eq!(config.model, "ai-config");
    assert_eq!(config.base_url, URL);
    assert_eq!(config.api_key.expose_secret(), KEY);
}

#[tokio::test]
async fn reads_and_lists_models() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let model = session.models().create_model().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let fetched = services
        .models
        .get(Some(&mut tx.as_org()), Actor::System, org, model.id)
        .await
        .unwrap();

    assert_eq!(fetched.map(|m| m.id), Some(model.id));

    let absent = services
        .models
        .get(Some(&mut tx.as_org()), Actor::System, org, ModelId::new())
        .await
        .unwrap();

    assert!(absent.is_none());

    let page = services
        .models
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            Pagination::first(),
        )
        .await
        .unwrap();

    assert!(page.items().iter().any(|m| m.id == model.id));
}

#[tokio::test]
async fn updates_a_model_url_and_key() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let model = session
        .models()
        .create_model_named("update-url-model")
        .await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let updated = services
        .models
        .update(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            model.id,
            None,
            Some(OpenAiUrl::try_from("http://localhost:9999/v1").unwrap()),
            Some(SecretValue::from("sk-rotated-key".to_owned())),
        )
        .await
        .unwrap();

    assert_eq!(updated.open_ai_url.as_str(), "http://localhost:9999/v1");

    let config = services
        .models
        .ai_config(tx.as_scoped(), Actor::System, org, model.id)
        .await
        .unwrap();

    assert_eq!(config.base_url, "http://localhost:9999/v1");
    assert_eq!(config.api_key.expose_secret(), "sk-rotated-key");
}

#[tokio::test]
async fn rejects_updating_a_missing_model() {
    let harness = Harness::new().await;
    let org = harness.org;
    let services = &harness.services;

    let not_found = services
        .models
        .update(None, Actor::System, org, ModelId::new(), None, None, None)
        .await;

    assert!(matches!(not_found, Err(ModelsError::NotFound)));
}

#[tokio::test]
async fn rejects_ai_config_for_a_missing_model() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let missing = services
        .models
        .ai_config(tx.as_scoped(), Actor::System, org, ModelId::new())
        .await;

    assert!(matches!(missing, Err(ModelsError::NotFound)));
}

#[tokio::test]
async fn upserts_a_model_binding() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let existing = session.models().create_model().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let upserted = services
        .models
        .upsert(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            ModelId::new(),
            ModelName::try_from("upserted-model").unwrap(),
            OpenAiUrl::try_from(URL).unwrap(),
            existing.open_ai_key,
        )
        .await
        .unwrap();

    assert_eq!(upserted.model, "upserted-model");
    assert_eq!(upserted.open_ai_key, existing.open_ai_key);
}

#[tokio::test]
async fn deletes_a_model() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let model = session.models().create_model().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .models
        .delete(Some(&mut tx.as_org()), Actor::System, org, model.id)
        .await
        .unwrap();

    let gone = services
        .models
        .get(Some(&mut tx.as_org()), Actor::System, org, model.id)
        .await
        .unwrap();

    assert!(gone.is_none());
}

#[tokio::test]
async fn rejects_deleting_a_model_bound_to_an_app() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    let model = session.models().create_model().await;
    let app = session.apps().create_app(catalogue.components_id).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .apps
        .update(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            app.id,
            None,
            Some(model.id),
        )
        .await
        .unwrap();

    let blocked = services
        .models
        .delete(Some(&mut tx.as_org()), Actor::System, org, model.id)
        .await;

    assert!(matches!(blocked, Err(ModelsError::Bound)));
}

#[tokio::test]
async fn pages_models_by_id() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    session.models().create_model().await;
    session.models().create_model().await;

    let newest = session.models().create_model().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let page = services
        .models
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            Pagination::new(1, None).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(page.items().len(), 1);
    assert_eq!(page.items()[0].id, newest.id);
    assert!(page.next_cursor().is_some());

    let older = page.items()[0].id;

    let next = services
        .models
        .list(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            Pagination::new(1, Some(older)).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(next.items().len(), 1);
    assert_ne!(next.items()[0].id, older);
}
