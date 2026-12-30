// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models routes: manage an org's AI provider bindings — org-scoped (the org
//! arrives via the header). The api key is accepted once and encrypted into
//! the secrets store; it is never returned.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::Pagination;
use cherry_core::Scope;
use cherry_core::models::{Model, ModelId, ModelName, ModelsError, OpenAiUrl};
use cherry_core::{SecretValue, V1Services};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::api::v1::auth::AuthContext;
use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath, ValidQuery};

#[cfg(feature = "openapi")]
use crate::api::v1::extractors::{OrgHeaderParam, PaginationParams};
#[cfg(feature = "openapi")]
use crate::api::v1::responses::{DataResponse, ErrorResponse, ListResponse, StatusResponse};

use crate::api::v1::responses::{HandlerListResult, HandlerResult, Response, ResponseList};

/// A model binding to create or update.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "An AI model binding to create.")
)]
pub struct ModelPayload {
    /// The provider's model identifier.
    pub model: ModelName,
    /// The OpenAI-compatible endpoint base URL.
    pub open_ai_url: OpenAiUrl,
    /// The provider API key (stored encrypted; never returned).
    #[serde(deserialize_with = "api_key")]
    #[cfg_attr(feature = "openapi", schema(value_type = String, write_only = true))]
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
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "An AI model patch. Fields that are omitted are left unchanged.")
)]
pub struct UpdateModel {
    /// The provider's new model identifier.
    pub model: Option<ModelName>,
    /// The new OpenAI-compatible endpoint base URL.
    pub open_ai_url: Option<OpenAiUrl>,
    /// The new provider API key (stored encrypted; never returned).
    #[serde(default, deserialize_with = "optional_api_key")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>, write_only = true))]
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
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/models",
        tag = "AI Models",
        operation_id = "createModel",
        summary = "Create an AI model",
        description = "Binds an OpenAI-compatible provider. The API key is stored encrypted and is never returned.",
        params(OrgHeaderParam),
        request_body = ModelPayload,
        responses(
            (status = 201, description = "The created model binding", body = DataResponse<Model>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn create_model(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidJson(body): ValidJson<ModelPayload>,
) -> HandlerResult<Model> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ModelsWrite])
        .await?;

    let model = services
        .models
        .create(
            None,
            auth.actor(),
            org_id,
            body.model,
            body.open_ai_url,
            body.api_key,
        )
        .await?;

    Ok(Response::Success(StatusCode::CREATED, model))
}

/// List the org's models, newest first.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/models",
        tag = "AI Models",
        operation_id = "listModels",
        summary = "List AI models",
        description = "Returns the organization's AI model bindings, newest first.",
        params(OrgHeaderParam, PaginationParams),
        responses(
            (status = 200, description = "A page of model bindings, newest first", body = ListResponse<Model>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn list_models(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidQuery(pagination): ValidQuery<Pagination<ModelId>>,
) -> HandlerListResult<Model> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ModelsRead])
        .await?;

    let models = services
        .models
        .list(None, auth.actor(), org_id, pagination)
        .await?;

    Ok(ResponseList::page(models))
}

/// Return a model within the org.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/models/{model_id}",
        tag = "AI Models",
        operation_id = "getModel",
        summary = "Get an AI model",
        description = "Returns an AI model binding by id.",
        params(
            OrgHeaderParam,
            ("model_id" = String, Path, description = "The model binding id (UUID).")
        ),
        responses(
            (status = 200, description = "The model binding", body = DataResponse<Model>),
            (status = 404, description = "Model not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_model(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(model_id): ValidPath<ModelId>,
) -> HandlerResult<Model> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ModelsRead])
        .await?;

    match services
        .models
        .get(None, auth.actor(), org_id, model_id)
        .await?
    {
        Some(model) => Ok(Response::Success(StatusCode::OK, model)),
        None => Ok(model_not_found(model_id)),
    }
}

/// Update a model binding's mutable fields in place. `404` when it does not
/// exist.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        patch,
        path = "/models/{model_id}",
        tag = "AI Models",
        operation_id = "updateModel",
        summary = "Update an AI model",
        description = "Updates the model identifier, endpoint, or API key.",
        params(
            OrgHeaderParam,
            ("model_id" = String, Path, description = "The model binding id (UUID).")
        ),
        request_body = UpdateModel,
        responses(
            (status = 200, description = "The updated model binding", body = DataResponse<Model>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse),
            (status = 404, description = "Model not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn update_model(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(model_id): ValidPath<ModelId>,
    ValidJson(body): ValidJson<UpdateModel>,
) -> HandlerResult<Model> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ModelsWrite])
        .await?;

    match services
        .models
        .update(
            None,
            auth.actor(),
            org_id,
            model_id,
            body.model,
            body.open_ai_url,
            body.api_key,
        )
        .await
    {
        Ok(model) => Ok(Response::Success(StatusCode::OK, model)),
        Err(ModelsError::NotFound) => Ok(model_not_found(model_id)),
        Err(err) => Err(err.into()),
    }
}

/// Soft-delete a model. `404` when it does not exist; `409` while a live app
/// binds it.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        delete,
        path = "/models/{model_id}",
        tag = "AI Models",
        operation_id = "deleteModel",
        summary = "Delete an AI model",
        description = "Deletes the AI model binding once no app uses it.",
        params(
            OrgHeaderParam,
            ("model_id" = String, Path, description = "The model binding id (UUID).")
        ),
        responses(
            (status = 200, description = "The model was deleted", body = DataResponse<StatusResponse>),
            (status = 404, description = "Model not found", body = ErrorResponse),
            (status = 409, description = "Model still bound to a live app", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn delete_model(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(model_id): ValidPath<ModelId>,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ModelsWrite])
        .await?;

    match services
        .models
        .delete(None, auth.actor(), org_id, model_id)
        .await
    {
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
