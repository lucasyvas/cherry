// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views handlers, folded under the apps router: create a view under an app
//! (`POST /apps/{app_id}/views`), update or delete it, render it
//! (`POST .../{view_id}/render` or the versioned `.../{view_id}/{version}/render`),
//! and fetch it together with its layout (`GET .../{view_id}` or
//! `.../{view_id}/{version}`).
//!
//! A view is pure intent and inherits its app's components catalogue. Its
//! compiled layouts are pinned to catalogue versions: a render targets the
//! catalogue's latest (or an explicit version), while a fetch without a version
//! serves the newest already-rendered version.

use axum::extract::State;
use axum::http::StatusCode;
use cherry_core::Scope;
use cherry_core::databases::Name;
use cherry_core::views::{PromptText, View, ViewId, ViewLayout, ViewsService};

use cherry_core::{
    AppId, ComponentsId, ComponentsVersionId, Materialized, Pagination, RenderJob, RenderedSurface,
    RendererError, RendererService, V1Services, Version, ViewsError,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use tracing::Instrument;

use crate::api::v1::auth::AuthContext;
use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath, ValidQuery};

#[cfg(feature = "openapi")]
use crate::api::v1::extractors::{OrgHeaderParam, PaginationParams};

#[cfg(feature = "openapi")]
use crate::api::v1::responses::{DataResponse, ErrorResponse, ListResponse, StatusResponse};
use crate::api::v1::responses::{HandlerListResult, HandlerResult, Response, ResponseList};
use crate::extractors::RequestId;

/// A view to create: the intent prompt and the database it runs against.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CreateView {
    /// The intent prompt.
    pub prompt: PromptText,
    /// The database definition (by name) the view's query runs against.
    pub database: Name,
}

/// A view patch; `None` leaves a field unchanged.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A view patch. Fields that are omitted are left unchanged.")
)]
pub struct UpdateView {
    /// The new intent prompt.
    pub prompt: Option<PromptText>,
    /// The database definition (by name) the view's query runs against.
    pub database: Option<Name>,
}

/// A saved view plus its resolved layout: the components version the layout is
/// pinned to and the materialized tree, when the view has one for the resolved
/// version.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub(crate) struct ViewResponse {
    #[serde(flatten)]
    view: View,
    /// The resolved per-org components version, when one was resolvable.
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<Version>,
    /// The resolved components catalogue's id, when one was resolvable.
    #[serde(skip_serializing_if = "Option::is_none")]
    components_id: Option<ComponentsId>,
    /// The resolved components version's id, when one was resolvable.
    #[serde(skip_serializing_if = "Option::is_none")]
    components_version_id: Option<ComponentsVersionId>,
    /// The materialized A2UI surface, absent until the view has an artifact for
    /// the resolved version.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    layout: Option<RenderedSurface>,
}

impl ViewResponse {
    /// Pair a view with its materialization result.
    fn new(view: View, materialized: Materialized) -> Self {
        Self {
            view,
            version: materialized.version,
            components_id: materialized.components_id,
            components_version_id: materialized.components_version_id,
            layout: materialized.layout,
        }
    }
}

/// List an app's views, newest first. `404` when the app does not exist.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/apps/{app_id}/views",
        tag = "Views",
        operation_id = "listViews",
        summary = "List views",
        description = "Returns the app's views, newest first.",
        params(
            OrgHeaderParam,
            PaginationParams,
            ("app_id" = String, Path, description = "The app id (UUID).")
        ),
        responses(
            (status = 200, description = "A page of views, newest first", body = ListResponse<View>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse),
            (status = 404, description = "App not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn list_views(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(app_id): ValidPath<AppId>,
    ValidQuery(pagination): ValidQuery<Pagination<ViewId>>,
) -> HandlerListResult<View> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ViewsRead])
        .await?;

    match services
        .views
        .list(None, auth.actor(), org_id, app_id, pagination)
        .await
    {
        Ok(found) => Ok(ResponseList::page(found)),

        Err(ViewsError::AppNotFound(app_id)) => Ok(ResponseList::error(
            StatusCode::NOT_FOUND,
            "app not found",
            Some(json!({ "app_id": app_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Create a view for the path's app (`201`). The app must exist (404
/// otherwise) and the database must be registered for the org (400 otherwise).
/// A new view has no layouts until it is rendered.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/apps/{app_id}/views",
        tag = "Views",
        operation_id = "createView",
        summary = "Create a view",
        description = "Creates a view from an intent prompt and a registered database. The view has no layout until it is rendered.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID).")
        ),
        request_body = CreateView,
        responses(
            (status = 201, description = "The created view", body = DataResponse<View>),
            (status = 400, description = "The database is not registered", body = ErrorResponse),
            (status = 404, description = "App not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn create_view(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(app_id): ValidPath<AppId>,
    ValidJson(body): ValidJson<CreateView>,
) -> HandlerResult<View> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ViewsWrite])
        .await?;

    match services
        .views
        .create(
            None,
            auth.actor(),
            org_id,
            app_id,
            body.prompt,
            body.database,
        )
        .await
    {
        Ok(view) => Ok(Response::Success(StatusCode::CREATED, view)),

        Err(ViewsError::AppNotFound(app_id)) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "app not found",
            Some(json!({ "app_id": app_id })),
        )),

        Err(ViewsError::DatabaseNotFound(name)) => Ok(Response::error(
            StatusCode::BAD_REQUEST,
            "database not found",
            Some(json!({ "database": name.as_str() })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Return a view and its layout for the app's catalogue: the newest version
/// **that already has a layout**, or the catalogue's latest version (with no
/// layout) when none has one. `200`; `404` when the view does not exist. Any
/// `{{name}}` query tokens bind from the query string.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/apps/{app_id}/views/{view_id}",
        tag = "Views",
        operation_id = "getView",
        summary = "Get a view",
        description = "Returns the view with its most recent layout, or the latest catalogue version when no layout exists yet. Query parameters bind to the view's template variables.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID)."),
            ("view_id" = String, Path, description = "The view id (UUID).")
        ),
        responses(
            (status = 200, description = "The view and its newest materialized layout", body = DataResponse<ViewResponse>),
            (status = 400, description = "Unknown query parameter", body = ErrorResponse),
            (status = 404, description = "View not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_view(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((app_id, view_id)): ValidPath<(AppId, ViewId)>,
    ValidQuery(params): ValidQuery<BTreeMap<String, String>>,
) -> HandlerResult<ViewResponse> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ViewsRead])
        .await?;

    let view = match services
        .views
        .get(None, auth.actor(), org_id, app_id, view_id)
        .await?
    {
        Some(view) => view,
        None => return Ok(view_not_found(view_id)),
    };

    let materialized = match services
        .renderer
        .materialize(None, auth.actor(), org_id, app_id, view_id, None, &params)
        .await
    {
        Ok(materialized) => materialized,
        Err(err) => return materialize_error(err, view_id),
    };

    Ok(Response::Success(
        StatusCode::OK,
        ViewResponse::new(view, materialized),
    ))
}

/// Return a view and its layout for an exact catalogue version. `200`; `404`
/// when the view does not exist, the version is unknown, or the view has no
/// layout for that version.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/apps/{app_id}/views/{view_id}/{version}",
        tag = "Views",
        operation_id = "getViewVersion",
        summary = "Get a view layout",
        description = "Returns the view's layout for an exact catalogue version.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID)."),
            ("view_id" = String, Path, description = "The view id (UUID)."),
            ("version" = u32, Path, minimum = 1, description = "The components version number (1-based).")
        ),
        responses(
            (status = 200, description = "The view and its layout for that version", body = DataResponse<ViewResponse>),
            (status = 400, description = "Unknown query parameter", body = ErrorResponse),
            (status = 404, description = "View or layout not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_view_version(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((app_id, view_id, version)): ValidPath<(AppId, ViewId, Version)>,
    ValidQuery(params): ValidQuery<BTreeMap<String, String>>,
) -> HandlerResult<ViewResponse> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ViewsRead])
        .await?;

    let view = match services
        .views
        .get(None, auth.actor(), org_id, app_id, view_id)
        .await?
    {
        Some(view) => view,
        None => return Ok(view_not_found(view_id)),
    };

    let materialized = match services
        .renderer
        .materialize(
            None,
            auth.actor(),
            org_id,
            app_id,
            view_id,
            Some(version),
            &params,
        )
        .await
    {
        Ok(materialized) => materialized,
        Err(err) => return materialize_error(err, view_id),
    };

    if materialized.layout.is_none() {
        return Ok(Response::error(
            StatusCode::NOT_FOUND,
            "the view has no layout for that components version",
            Some(json!({ "view_id": view_id, "version": version })),
        ));
    }

    Ok(Response::Success(
        StatusCode::OK,
        ViewResponse::new(view, materialized),
    ))
}

/// Update a view's intent and database binding; `200`. `404` when the view
/// does not exist; `400` when the database is not registered. Existing layouts
/// are kept — re-render to regenerate them for the new intent.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        patch,
        path = "/apps/{app_id}/views/{view_id}",
        tag = "Views",
        operation_id = "updateView",
        summary = "Update a view",
        description = "Updates the intent prompt or database binding. Existing layouts are kept; render again to regenerate them.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID)."),
            ("view_id" = String, Path, description = "The view id (UUID).")
        ),
        request_body = UpdateView,
        responses(
            (status = 200, description = "The updated view", body = DataResponse<View>),
            (status = 400, description = "The database is not registered", body = ErrorResponse),
            (status = 404, description = "View not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn update_view(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((app_id, view_id)): ValidPath<(AppId, ViewId)>,
    ValidJson(body): ValidJson<UpdateView>,
) -> HandlerResult<View> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ViewsWrite])
        .await?;

    match services
        .views
        .update(
            None,
            auth.actor(),
            org_id,
            app_id,
            view_id,
            body.prompt,
            body.database,
        )
        .await
    {
        Ok(view) => Ok(Response::Success(StatusCode::OK, view)),

        Err(ViewsError::NotFound) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "view not found",
            Some(json!({ "view_id": view_id })),
        )),

        Err(ViewsError::DatabaseNotFound(name)) => Ok(Response::error(
            StatusCode::BAD_REQUEST,
            "database not found",
            Some(json!({ "database": name.as_str() })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Soft-delete a view and its layouts; `200`. `404` when the view does not
/// exist.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        delete,
        path = "/apps/{app_id}/views/{view_id}",
        tag = "Views",
        operation_id = "deleteView",
        summary = "Delete a view",
        description = "Deletes the view and its layouts.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID)."),
            ("view_id" = String, Path, description = "The view id (UUID).")
        ),
        responses(
            (status = 200, description = "The view was deleted", body = DataResponse<StatusResponse>),
            (status = 404, description = "View not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn delete_view(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((app_id, view_id)): ValidPath<(AppId, ViewId)>,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ViewsWrite])
        .await?;

    match services
        .views
        .delete(None, auth.actor(), org_id, app_id, view_id)
        .await
    {
        Ok(()) => Ok(Response::Success(
            StatusCode::OK,
            json!({ "status": "deleted" }),
        )),

        Err(ViewsError::NotFound) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "view not found",
            Some(json!({ "view_id": view_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Render a view against the app's catalogue's latest version: `202`
/// immediately. The request is validated synchronously (the view/app must
/// exist and the version must resolve) before the engine runs in the
/// background; on success the winning query is upserted onto the view's layout
/// for that version.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/apps/{app_id}/views/{view_id}/render",
        tag = "Views",
        operation_id = "renderView",
        summary = "Render a view",
        description = "Starts rendering the view against the latest catalogue version. Rendering runs in the background and the response returns immediately.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID)."),
            ("view_id" = String, Path, description = "The view id (UUID).")
        ),
        responses(
            (status = 202, description = "The render was accepted and runs in the background", body = DataResponse<StatusResponse>),
            (status = 404, description = "View not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn render_view(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((app_id, view_id)): ValidPath<(AppId, ViewId)>,
    request_id: RequestId,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ViewsWrite])
        .await?;

    let job = match services
        .renderer
        .prepare_render(None, auth.actor(), org_id, app_id, view_id, None)
        .await
    {
        Ok(job) => job,
        Err(err) => return render_precheck_error(err, app_id, view_id),
    };

    spawn_render(
        Some(request_id),
        services.views,
        services.renderer,
        auth.actor(),
        org_id,
        app_id,
        view_id,
        job,
    );

    Ok(Response::Success(
        StatusCode::ACCEPTED,
        json!({ "status": "accepted" }),
    ))
}

/// Render a view against an exact catalogue version: `202` on success. The
/// request is validated synchronously — the version must exist (`404`) — before
/// the engine runs in the background.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/apps/{app_id}/views/{view_id}/{version}/render",
        tag = "Views",
        operation_id = "renderViewVersion",
        summary = "Render a view at a version",
        description = "Starts rendering the view against an exact catalogue version. Rendering runs in the background and the response returns immediately.",
        params(
            OrgHeaderParam,
            ("app_id" = String, Path, description = "The app id (UUID)."),
            ("view_id" = String, Path, description = "The view id (UUID)."),
            ("version" = u32, Path, minimum = 1, description = "The components version number (1-based).")
        ),
        responses(
            (status = 202, description = "The render was accepted and runs in the background", body = DataResponse<StatusResponse>),
            (status = 404, description = "View or version not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn render_view_version(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((app_id, view_id, version)): ValidPath<(AppId, ViewId, Version)>,
    request_id: RequestId,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ViewsWrite])
        .await?;

    let job = match services
        .renderer
        .prepare_render(None, auth.actor(), org_id, app_id, view_id, Some(version))
        .await
    {
        Ok(job) => job,
        Err(err) => return render_precheck_error(err, app_id, view_id),
    };

    spawn_render(
        Some(request_id),
        services.views,
        services.renderer,
        auth.actor(),
        org_id,
        app_id,
        view_id,
        job,
    );

    Ok(Response::Success(
        StatusCode::ACCEPTED,
        json!({ "status": "accepted" }),
    ))
}

/// The `404` envelope for a missing view.
fn view_not_found(view_id: ViewId) -> Response<ViewResponse> {
    Response::error(
        StatusCode::NOT_FOUND,
        "view not found",
        Some(json!({ "view_id": view_id })),
    )
}

/// Map a materialization failure to its response, or hand an unexpected
/// failure back to the catch-all (`500`, logged).
fn materialize_error(err: RendererError, view_id: ViewId) -> HandlerResult<ViewResponse> {
    match err {
        RendererError::ViewNotFound | RendererError::AppNotFound(_) => Ok(view_not_found(view_id)),

        RendererError::UnknownParam { param } => Ok(Response::error(
            StatusCode::BAD_REQUEST,
            "unknown query parameter",
            Some(json!({ "param": param })),
        )),

        err => Err(err.into()),
    }
}

/// Map a synchronous render-precheck failure to its response, or hand an
/// unexpected failure back to the catch-all (`500`, logged).
fn render_precheck_error(
    err: RendererError,
    app_id: AppId,
    view_id: ViewId,
) -> HandlerResult<Value> {
    match err {
        RendererError::ViewNotFound | RendererError::AppNotFound(_) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "view not found",
            Some(json!({ "app_id": app_id, "view_id": view_id })),
        )),

        RendererError::VersionNotFound(version) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "components version not found",
            Some(json!({ "version": version })),
        )),

        err => Err(err.into()),
    }
}

/// Run the engine in the background for an already-prepared render and upsert
/// the winning query and A2UI surface as the view's layout for the resolved
/// version. Failures are logged; readiness is observed by polling the view's
/// GET.
#[expect(
    clippy::too_many_arguments,
    reason = "background render carries the request actor and routing identifiers"
)]
fn spawn_render(
    request_id: Option<RequestId>,
    views: Arc<ViewsService>,
    renderer: Arc<RendererService>,
    actor: cherry_core::Actor,
    org_id: cherry_core::OrgId,
    app_id: AppId,
    view_id: ViewId,
    job: RenderJob,
) {
    let span = tracing::info_span!(
        "render",
        request_id = tracing::field::Empty,
        %org_id,
        %app_id,
        %view_id,
    );

    if let Some(request_id) = request_id {
        span.record("request_id", tracing::field::display(request_id.0));
    }

    tokio::spawn(
        async move { render_and_save(views, renderer, actor, org_id, view_id, job).await }
            .instrument(span),
    );
}

/// Run the prepared render, then persist the winning query and A2UI surface.
async fn render_and_save(
    views: Arc<ViewsService>,
    renderer: Arc<RendererService>,
    actor: cherry_core::Actor,
    org_id: cherry_core::OrgId,
    view_id: ViewId,
    job: RenderJob,
) {
    match renderer.run_render(job).await {
        Ok((components_id, components_version_id, query, surface)) => {
            let layout = ViewLayout::new(
                view_id,
                components_id,
                components_version_id,
                query,
                surface,
            );

            save_rendered_layout(&views, actor, org_id, layout).await;
        }

        Err(err) => {
            let error = anyhow::Error::new(err);

            tracing::error!(error = %format!("{error:#}"), "render failed");
        }
    }
}

/// Save a rendered layout and log the outcome; the view's `GET` observes the
/// result by polling.
async fn save_rendered_layout(
    views: &ViewsService,
    actor: cherry_core::Actor,
    org_id: cherry_core::OrgId,
    layout: ViewLayout,
) {
    let components_version_id = layout.components_version_id;

    if let Err(err) = views.upsert_layout(None, actor, org_id, layout).await {
        let error = anyhow::Error::new(err);

        tracing::error!(
            error = %format!("{error:#}"),
            "saving the rendered layout failed"
        );

        return;
    }

    tracing::info!(%components_version_id, "render materialized");
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use axum::response::IntoResponse;

    #[test]
    fn error_mappers_cover_known_and_unexpected_failures() {
        let view_id = ViewId::new();
        let app_id = AppId::new();

        let response = materialize_error(RendererError::ViewNotFound, view_id)
            .ok()
            .unwrap()
            .into_response();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let response = materialize_error(RendererError::AppNotFound(app_id), view_id)
            .ok()
            .unwrap()
            .into_response();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let response = materialize_error(
            RendererError::UnknownParam {
                param: "q".to_owned(),
            },
            view_id,
        )
        .ok()
        .unwrap()
        .into_response();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        assert!(
            materialize_error(RendererError::CatalogueEmpty(ComponentsId::new()), view_id).is_err()
        );

        let response = render_precheck_error(RendererError::ViewNotFound, app_id, view_id)
            .ok()
            .unwrap()
            .into_response();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let response = render_precheck_error(RendererError::AppNotFound(app_id), app_id, view_id)
            .ok()
            .unwrap()
            .into_response();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let version = Version::new(3).unwrap();

        let response =
            render_precheck_error(RendererError::VersionNotFound(version), app_id, view_id)
                .ok()
                .unwrap()
                .into_response();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        assert!(
            render_precheck_error(
                RendererError::CatalogueEmpty(ComponentsId::new()),
                app_id,
                view_id
            )
            .is_err()
        );

        let response = view_not_found(view_id).into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
