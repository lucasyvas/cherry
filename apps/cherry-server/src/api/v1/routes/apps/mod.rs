// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps routes: app management under `/apps`, plus the app-scoped views
//! (intents plus their versioned layouts). An app is born bound to a components
//! catalogue. Org-scoped (the org arrives via the header, the resource ids via
//! the path).

pub(crate) mod views;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::Pagination;
use cherry_core::Scope;
use cherry_core::apps::Name;
use cherry_core::{App, AppId, AppsError, ComponentsId, ModelId, V1Services};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::v1::auth::AuthContext;
use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath, ValidQuery};

#[cfg(feature = "openapi")]
use crate::api::v1::extractors::{OrgHeaderParam, PaginationParams};
#[cfg(feature = "openapi")]
use crate::api::v1::responses::{DataResponse, ErrorResponse, ListResponse, StatusResponse};

use crate::api::v1::responses::{HandlerListResult, HandlerResult, Response, ResponseList};

/// A new app: a display name and the components catalogue it is born bound to.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A new app, bound to a components catalogue.")
)]
pub struct CreateApp {
    /// The app's display name.
    pub name: Name,
    /// The components catalogue the app is bound to.
    pub components_id: ComponentsId,
}

/// An app patch; `None` leaves a field unchanged.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "An app patch. Fields that are omitted are left unchanged.")
)]
pub struct UpdateApp {
    /// The app's new display name.
    pub name: Option<Name>,
    /// The model to bind to the app.
    pub model_id: Option<ModelId>,
}

/// The apps routes: app management plus the views under an app.
pub fn router() -> Router<V1Services> {
    Router::new().nest(
        "/apps",
        Router::new()
            .route("/", post(create_app).get(list_apps))
            .route(
                "/{app_id}",
                get(get_app).patch(update_app).delete(delete_app),
            )
            .route(
                "/{app_id}/views",
                post(views::create_view).get(views::list_views),
            )
            .route(
                "/{app_id}/views/{view_id}",
                get(views::get_view)
                    .patch(views::update_view)
                    .delete(views::delete_view),
            )
            .route(
                "/{app_id}/views/{view_id}/{version}",
                get(views::get_view_version),
            )
            .route("/{app_id}/views/{view_id}/render", post(views::render_view))
            .route(
                "/{app_id}/views/{view_id}/{version}/render",
                post(views::render_view_version),
            ),
    )
}

/// Create an app for the org in the header, bound to the request's components
/// catalogue (`201`). A missing catalogue is `400`.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/apps",
        tag = "Apps",
        operation_id = "createApp",
        summary = "Create an app",
        description = "Creates an app bound to a components catalogue.",
        params(OrgHeaderParam),
        request_body = CreateApp,
        responses(
            (status = 201, description = "The created app", body = DataResponse<App>),
            (status = 400, description = "The referenced components catalogue does not exist", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn create_app(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidJson(body): ValidJson<CreateApp>,
) -> HandlerResult<App> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::AppsWrite])
        .await?;

    match services
        .apps
        .create(
            None,
            auth.actor(),
            org_id,
            AppId::new(),
            body.name,
            body.components_id,
        )
        .await
    {
        Ok(app) => Ok(Response::Success(StatusCode::CREATED, app)),

        Err(AppsError::ComponentsNotFound(components_id)) => Ok(Response::error(
            StatusCode::BAD_REQUEST,
            "components not found",
            Some(json!({ "components_id": components_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// List the org's apps, newest first.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/apps",
        tag = "Apps",
        operation_id = "listApps",
        summary = "List apps",
        description = "Returns the organization's apps, newest first.",
        params(OrgHeaderParam, PaginationParams),
        responses(
            (status = 200, description = "A page of apps, newest first", body = ListResponse<App>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn list_apps(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidQuery(pagination): ValidQuery<Pagination<AppId>>,
) -> HandlerListResult<App> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::AppsRead])
        .await?;
    let apps = services
        .apps
        .list(None, auth.actor(), org_id, pagination)
        .await?;
    Ok(ResponseList::page(apps))
}

/// Return an app within the org.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/apps/{app_id}",
        tag = "Apps",
        operation_id = "getApp",
        summary = "Get an app",
        description = "Returns an app by id.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID).")
        ),
        responses(
            (status = 200, description = "The app", body = DataResponse<App>),
            (status = 404, description = "App not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_app(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(app_id): ValidPath<AppId>,
) -> HandlerResult<App> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::AppsRead])
        .await?;

    match services
        .apps
        .get(None, auth.actor(), org_id, app_id)
        .await?
    {
        Some(app) => Ok(Response::Success(StatusCode::OK, app)),
        None => Ok(app_not_found(app_id)),
    }
}

/// Update an app's mutable fields. `404` when it does not exist; `400` when a
/// referenced model does not exist.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        patch,
        path = "/apps/{app_id}",
        tag = "Apps",
        operation_id = "updateApp",
        summary = "Update an app",
        description = "Updates the app's name or its bound AI model.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID).")
        ),
        request_body = UpdateApp,
        responses(
            (status = 200, description = "The updated app", body = DataResponse<App>),
            (status = 400, description = "The referenced model does not exist", body = ErrorResponse),
            (status = 404, description = "App not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn update_app(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(app_id): ValidPath<AppId>,
    ValidJson(body): ValidJson<UpdateApp>,
) -> HandlerResult<App> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::AppsWrite])
        .await?;

    match services
        .apps
        .update(None, auth.actor(), org_id, app_id, body.name, body.model_id)
        .await
    {
        Ok(app) => Ok(Response::Success(StatusCode::OK, app)),

        Err(AppsError::AppNotFound(_)) => Ok(app_not_found(app_id)),

        Err(AppsError::ModelNotFound(model_id)) => Ok(Response::error(
            StatusCode::BAD_REQUEST,
            "model not found",
            Some(json!({ "model_id": model_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Soft-delete an app. `404` when it does not exist; `409` while it owns live
/// views.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        delete,
        path = "/apps/{app_id}",
        tag = "Apps",
        operation_id = "deleteApp",
        summary = "Delete an app",
        description = "Deletes the app once it has no views.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID).")
        ),
        responses(
            (status = 200, description = "The app was deleted", body = DataResponse<StatusResponse>),
            (status = 404, description = "App not found", body = ErrorResponse),
            (status = 409, description = "App still owns live views", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn delete_app(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(app_id): ValidPath<AppId>,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::AppsWrite])
        .await?;

    match services
        .apps
        .delete(None, auth.actor(), org_id, app_id)
        .await
    {
        Ok(()) => Ok(Response::Success(
            StatusCode::OK,
            json!({ "status": "deleted" }),
        )),

        Err(AppsError::AppNotFound(_)) => Ok(app_not_found(app_id)),

        Err(AppsError::HasViews) => Ok(Response::error(
            StatusCode::CONFLICT,
            "app still owns live views",
            Some(json!({ "app_id": app_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// The `404` envelope for a missing app.
fn app_not_found<T>(app_id: AppId) -> Response<T>
where
    T: serde::Serialize,
{
    Response::error(
        StatusCode::NOT_FOUND,
        "app not found",
        Some(json!({ "app_id": app_id })),
    )
}
