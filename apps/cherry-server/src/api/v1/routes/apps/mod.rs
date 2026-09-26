// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps routes: app management under `/apps`, plus the app-scoped views
//! (intents plus their versioned layouts). An app is born bound to a components
//! catalogue. Org-scoped (the org arrives via the header, the resource ids via
//! the path).

mod views;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::apps::Name;
use cherry_core::{App, AppId, AppsError, ComponentsId, ModelId, V1Services};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath};

use crate::api::v1::responses::{
    HandlerListResult, HandlerResult, ListMeta, Response, ResponseList,
};

/// A new app: a display name and the components catalogue it is born bound to.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateApp {
    /// The app's display name.
    pub name: Name,
    /// The components catalogue the app is bound to.
    pub components_id: ComponentsId,
}

/// An app patch; `None` leaves a field unchanged.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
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
            .route("/{app_id}/views", post(views::create_view))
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
async fn create_app(
    State(V1Services { apps, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidJson(body): ValidJson<CreateApp>,
) -> HandlerResult<App> {
    match apps
        .create(None, org_id, AppId::new(), body.name, body.components_id)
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

/// List the org's apps, by name.
async fn list_apps(
    State(V1Services { apps, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
) -> HandlerListResult<App> {
    let apps = apps.list(None, org_id).await?;
    let total = apps.len() as u64;

    Ok(ResponseList::Success(
        StatusCode::OK,
        apps,
        ListMeta { total },
    ))
}

/// Return an app within the org.
async fn get_app(
    State(V1Services { apps, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(app_id): ValidPath<AppId>,
) -> HandlerResult<App> {
    match apps.get(None, org_id, app_id).await? {
        Some(app) => Ok(Response::Success(StatusCode::OK, app)),
        None => Ok(app_not_found(app_id)),
    }
}

/// Update an app's mutable fields. `404` when it does not exist; `400` when a
/// referenced model does not exist.
async fn update_app(
    State(V1Services { apps, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(app_id): ValidPath<AppId>,
    ValidJson(body): ValidJson<UpdateApp>,
) -> HandlerResult<App> {
    match apps
        .update(None, org_id, app_id, body.name, body.model_id)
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
async fn delete_app(
    State(V1Services { apps, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(app_id): ValidPath<AppId>,
) -> HandlerResult<Value> {
    match apps.delete(None, org_id, app_id).await {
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
