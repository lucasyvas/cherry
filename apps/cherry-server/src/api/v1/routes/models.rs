// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models routes: manage an org's AI provider bindings — org-scoped (the org
//! arrives via the header). The api key is accepted once and encrypted into
//! the secrets store; it is never returned.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::models::{Model, ModelId, ModelName, ModelsError, OpenAiUrl};
use cherry_core::{SecretValue, V1Services};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath};

use crate::api::v1::responses::{
    HandlerListResult, HandlerResult, ListMeta, Response, ResponseList,
};

/// A model binding to create or update.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelPayload {
    /// The provider model identifier.
    pub model: ModelName,
    /// The OpenAI-compatible endpoint base URL.
    pub open_ai_url: OpenAiUrl,
    /// The provider api key (encrypted at rest; never returned).
    #[serde(deserialize_with = "api_key")]
    pub api_key: SecretValue,
}

/// Deserialize a raw string into a redacted secret.
fn api_key<'de, D>(deserializer: D) -> Result<SecretValue, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(Into::into)
}

/// A model patch; `None` leaves a field unchanged.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateModel {
    /// The provider model identifier.
    pub model: Option<ModelName>,
    /// The OpenAI-compatible endpoint base URL.
    pub open_ai_url: Option<OpenAiUrl>,
    /// The provider api key (encrypted at rest; never returned).
    #[serde(deserialize_with = "optional_api_key")]
    pub api_key: Option<SecretValue>,
}

/// Deserialize a present api key string into a redacted secret.
fn optional_api_key<'de, D>(deserializer: D) -> Result<Option<SecretValue>, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(|value| Some(value.into()))
}

/// The models routes: create/list at `/`, and get/update/delete by id.
pub fn router() -> Router<V1Services> {
    Router::new().nest(
        "/models",
        Router::new()
            .route("/", post(create_model).get(list_models))
            .route(
                "/{model_id}",
                get(get_model).patch(update_model).delete(delete_model),
            ),
    )
}

/// Create a model binding for the org in the header (`201`). The api key is
/// encrypted into a fresh secret.
async fn create_model(
    State(V1Services { models, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidJson(body): ValidJson<ModelPayload>,
) -> HandlerResult<Model> {
    let model = models
        .create(org_id, body.model, body.open_ai_url, body.api_key)
        .await?;

    Ok(Response::Success(StatusCode::CREATED, model))
}

/// List the org's models, newest first.
async fn list_models(
    State(V1Services { models, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
) -> HandlerListResult<Model> {
    let models = models.list(None, org_id).await?;
    let total = models.len() as u64;

    Ok(ResponseList::Success(
        StatusCode::OK,
        models,
        ListMeta { total },
    ))
}

/// Return a model within the org.
async fn get_model(
    State(V1Services { models, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(model_id): ValidPath<ModelId>,
) -> HandlerResult<Model> {
    match models.get(None, org_id, model_id).await? {
        Some(model) => Ok(Response::Success(StatusCode::OK, model)),
        None => Ok(model_not_found(model_id)),
    }
}

/// Update a model binding's mutable fields in place. `404` when it does not
/// exist.
async fn update_model(
    State(V1Services { models, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(model_id): ValidPath<ModelId>,
    ValidJson(body): ValidJson<UpdateModel>,
) -> HandlerResult<Model> {
    match models
        .update(org_id, model_id, body.model, body.open_ai_url, body.api_key)
        .await
    {
        Ok(model) => Ok(Response::Success(StatusCode::OK, model)),
        Err(ModelsError::NotFound) => Ok(model_not_found(model_id)),
        Err(err) => Err(err.into()),
    }
}

/// Soft-delete a model. `404` when it does not exist; `409` while a live app
/// binds it.
async fn delete_model(
    State(V1Services { models, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(model_id): ValidPath<ModelId>,
) -> HandlerResult<Value> {
    match models.delete(None, org_id, model_id).await {
        Ok(()) => Ok(Response::Success(
            StatusCode::OK,
            json!({ "status": "deleted" }),
        )),

        Err(ModelsError::NotFound) => Ok(model_not_found(model_id)),

        Err(ModelsError::Bound) => Ok(Response::error(
            StatusCode::CONFLICT,
            "model still bound to a live app",
            Some(json!({ "model_id": model_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// The `404` envelope for a missing model.
fn model_not_found<T>(model_id: ModelId) -> Response<T>
where
    T: serde::Serialize,
{
    Response::error(
        StatusCode::NOT_FOUND,
        "model not found",
        Some(json!({ "model_id": model_id })),
    )
}
