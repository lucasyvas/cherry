// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components routes: an org's catalogue identities and their append-only
//! versions — org-scoped (the org arrives via the header). Creating a catalogue
//! also writes its first version; appending a version is append-only.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::Pagination;
use cherry_core::Scope;
use cherry_core::components::Name;

use cherry_core::{
    Components, ComponentsError, ComponentsId, ComponentsVersion, ComponentsVersionId, V1Services,
    Version,
};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::v1::auth::AuthContext;
use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath, ValidQuery};

#[cfg(feature = "openapi")]
use crate::api::v1::extractors::{OrgHeaderParam, PaginationParams};
#[cfg(feature = "openapi")]
use crate::api::v1::responses::{DataResponse, ErrorResponse, ListResponse, StatusResponse};

use crate::api::v1::responses::{HandlerListResult, HandlerResult, Response, ResponseList};

/// A new components catalogue: a per-org unique name and its first version's
/// `<slug>: <definition>` map.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A new components catalogue: a name and its first version.")
)]
pub struct CreateComponents {
    /// The catalogue's display name (unique per organization).
    pub name: Name,
    /// The catalogue document to store as the first version.
    #[cfg_attr(
        feature = "openapi",
        schema(value_type = Object)
    )]
    pub catalogue: Value,
}

/// A new version to append to an existing catalogue.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A new version to append to an existing catalogue.")
)]
pub struct CreateComponentsVersion {
    /// The catalogue document to store as the next version.
    #[cfg_attr(
        feature = "openapi",
        schema(value_type = Object)
    )]
    pub catalogue: Value,
}

/// A catalogue patch; `None` leaves a field unchanged.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A catalogue patch. Fields that are omitted are left unchanged.")
)]
pub struct UpdateComponents {
    /// The catalogue's new display name (unique per organization).
    pub name: Option<Name>,
}

/// The components routes: catalogues at `/` and versions under
/// `/{components_id}/versions`.
pub fn router() -> Router<V1Services> {
    Router::new().nest(
        "/components",
        Router::new()
            .route("/", post(create_components).get(list_components))
            .route(
                "/{components_id}",
                get(get_components)
                    .delete(delete_components)
                    .patch(update_components),
            )
            .route(
                "/{components_id}/versions",
                post(create_version).get(list_versions),
            )
            .route(
                "/{components_id}/versions/{version}",
                get(get_version).delete(delete_version),
            ),
    )
}

/// Create a catalogue (with its first version) for the org in the header.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/components",
        tag = "Components",
        operation_id = "createComponents",
        summary = "Create a catalogue",
        description = "Creates a components catalogue together with its first version.",
        params(OrgHeaderParam),
        request_body = CreateComponents,
        responses(
            (status = 201, description = "The catalogue with its first version", body = DataResponse<ComponentsVersion>),
            (status = 400, description = "Invalid components catalogue", body = ErrorResponse),
            (status = 409, description = "A catalogue with that name already exists", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn create_components(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidJson(body): ValidJson<CreateComponents>,
) -> HandlerResult<ComponentsVersion> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsWrite])
        .await?;

    match services
        .components
        .create_catalogue(
            None,
            auth.actor(),
            org_id,
            ComponentsId::new(),
            body.name,
            body.catalogue,
        )
        .await
    {
        Ok(version) => Ok(Response::Success(StatusCode::CREATED, version)),

        Err(ComponentsError::InvalidCatalogue(error)) => Ok(Response::error(
            StatusCode::BAD_REQUEST,
            "invalid components catalogue",
            Some(json!({ "detail": error.detail() })),
        )),

        Err(ComponentsError::NameConflict) => Ok(Response::error(
            StatusCode::CONFLICT,
            "a components catalogue with that name already exists",
            None,
        )),

        Err(err) => Err(err.into()),
    }
}

/// List the org's catalogues, newest first.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/components",
        tag = "Components",
        operation_id = "listComponents",
        summary = "List catalogues",
        description = "Returns the organization's components catalogues, newest first.",
        params(OrgHeaderParam, PaginationParams),
        responses(
            (status = 200, description = "A page of catalogues, newest first", body = ListResponse<Components>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn list_components(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidQuery(pagination): ValidQuery<Pagination<ComponentsId>>,
) -> HandlerListResult<Components> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsRead])
        .await?;

    let catalogues = services
        .components
        .list_catalogues(None, auth.actor(), org_id, pagination)
        .await?;

    Ok(ResponseList::page(catalogues))
}

/// Return a catalogue within the org.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/components/{components_id}",
        tag = "Components",
        operation_id = "getComponents",
        summary = "Get a catalogue",
        description = "Returns a components catalogue by id.",
        params(
            OrgHeaderParam,
            ("components_id" = String, Path, description = "The catalogue id (UUID).")
        ),
        responses(
            (status = 200, description = "The catalogue", body = DataResponse<Components>),
            (status = 404, description = "Components not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_components(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
) -> HandlerResult<Components> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsRead])
        .await?;

    let components = match services
        .components
        .get_catalogue(None, auth.actor(), org_id, components_id)
        .await
    {
        Ok(Some(components)) => components,

        Ok(None) => {
            return Ok(Response::error(
                StatusCode::NOT_FOUND,
                "components not found",
                Some(json!({ "org_id": org_id, "components_id": components_id })),
            ));
        }

        Err(err) => return Err(err.into()),
    };

    Ok(Response::Success(StatusCode::OK, components))
}

/// Soft-delete a catalogue within the org. Catalogues bound to live apps are
/// blocked (409).
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        delete,
        path = "/components/{components_id}",
        tag = "Components",
        operation_id = "deleteComponents",
        summary = "Delete a catalogue",
        description = "Deletes the catalogue once no app is bound to it.",
        params(
            OrgHeaderParam,
            ("components_id" = String, Path, description = "The catalogue id (UUID).")
        ),
        responses(
            (status = 200, description = "The catalogue was deleted", body = DataResponse<StatusResponse>),
            (status = 404, description = "Components not found", body = ErrorResponse),
            (status = 409, description = "Components is bound to live apps", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn delete_components(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsWrite])
        .await?;

    match services
        .components
        .delete_catalogue(None, auth.actor(), org_id, components_id)
        .await
    {
        Ok(()) => Ok(Response::Success(
            StatusCode::OK,
            json!({ "status": "deleted" }),
        )),

        Err(ComponentsError::NotFound) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "components not found",
            Some(json!({ "org_id": org_id, "components_id": components_id })),
        )),

        Err(ComponentsError::Bound) => Ok(Response::error(
            StatusCode::CONFLICT,
            "components is bound to live apps",
            Some(json!({ "components_id": components_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Update a catalogue's mutable fields. `404` when it does not exist; `409`
/// when another catalogue already carries the name.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        patch,
        path = "/components/{components_id}",
        tag = "Components",
        operation_id = "updateComponents",
        summary = "Rename a catalogue",
        description = "Renames an existing components catalogue.",
        params(
            OrgHeaderParam,
            ("components_id" = String, Path, description = "The catalogue id (UUID).")
        ),
        request_body = UpdateComponents,
        responses(
            (status = 200, description = "The updated catalogue", body = DataResponse<Components>),
            (status = 404, description = "Components not found", body = ErrorResponse),
            (status = 409, description = "A catalogue with that name already exists", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn update_components(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
    ValidJson(body): ValidJson<UpdateComponents>,
) -> HandlerResult<Components> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsWrite])
        .await?;

    match services
        .components
        .update_catalogue(None, auth.actor(), org_id, components_id, body.name)
        .await
    {
        Ok(components) => Ok(Response::Success(StatusCode::OK, components)),

        Err(ComponentsError::NotFound) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "components not found",
            Some(json!({ "org_id": org_id, "components_id": components_id })),
        )),

        Err(ComponentsError::NameConflict) => Ok(Response::error(
            StatusCode::CONFLICT,
            "a components catalogue with that name already exists",
            Some(json!({ "components_id": components_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Append a version to an existing catalogue.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/components/{components_id}/versions",
        tag = "Components",
        operation_id = "createComponentsVersion",
        summary = "Add a catalogue version",
        description = "Appends a new version to an existing catalogue.",
        params(
            OrgHeaderParam,
            ("components_id" = String, Path, description = "The catalogue id (UUID).")
        ),
        request_body = CreateComponentsVersion,
        responses(
            (status = 201, description = "The appended version", body = DataResponse<ComponentsVersion>),
            (status = 400, description = "Invalid components catalogue", body = ErrorResponse),
            (status = 404, description = "Components not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn create_version(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
    ValidJson(body): ValidJson<CreateComponentsVersion>,
) -> HandlerResult<ComponentsVersion> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsWrite])
        .await?;

    match services
        .components
        .append_version(None, auth.actor(), org_id, components_id, body.catalogue)
        .await
    {
        Ok(version) => Ok(Response::Success(StatusCode::CREATED, version)),

        Err(ComponentsError::InvalidCatalogue(error)) => Ok(Response::error(
            StatusCode::BAD_REQUEST,
            "invalid components catalogue",
            Some(json!({ "detail": error.detail() })),
        )),

        Err(ComponentsError::NotFound) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "components not found",
            Some(json!({ "components_id": components_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// List a catalogue's versions, newest first.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/components/{components_id}/versions",
        tag = "Components",
        operation_id = "listComponentsVersions",
        summary = "List catalogue versions",
        description = "Returns a catalogue's versions, newest first.",
        params(
            OrgHeaderParam,
            PaginationParams,
            ("components_id" = String, Path, description = "The catalogue id (UUID).")
        ),
        responses(
            (status = 200, description = "A page of versions, newest first", body = ListResponse<ComponentsVersion>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn list_versions(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
    ValidQuery(pagination): ValidQuery<Pagination<ComponentsVersionId>>,
) -> HandlerListResult<ComponentsVersion> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsRead])
        .await?;

    let versions = services
        .components
        .list_versions(None, auth.actor(), org_id, components_id, pagination)
        .await?;

    Ok(ResponseList::page(versions))
}

/// Return a catalogue version by its per-catalogue number.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/components/{components_id}/versions/{version}",
        tag = "Components",
        operation_id = "getComponentsVersion",
        summary = "Get a catalogue version",
        description = "Returns one version of a catalogue.",
        params(
            OrgHeaderParam,
            ("components_id" = String, Path, description = "The catalogue id (UUID)."),
            ("version" = u32, Path, minimum = 1, description = "The per-catalogue version number (1-based).")
        ),
        responses(
            (status = 200, description = "The catalogue version", body = DataResponse<ComponentsVersion>),
            (status = 404, description = "Components version not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_version(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((components_id, version)): ValidPath<(ComponentsId, Version)>,
) -> HandlerResult<ComponentsVersion> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsRead])
        .await?;

    match services
        .components
        .get_version(None, auth.actor(), org_id, components_id, version)
        .await
    {
        Ok(Some(version)) => Ok(Response::Success(StatusCode::OK, version)),

        Ok(None) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "components version not found",
            Some(json!({ "components_id": components_id, "version": version })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Soft-delete a catalogue version. Versions pinned by a live view layout are
/// blocked (409).
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        delete,
        path = "/components/{components_id}/versions/{version}",
        tag = "Components",
        operation_id = "deleteComponentsVersion",
        summary = "Delete a catalogue version",
        description = "Deletes a catalogue version unless a view pins it or it is the catalogue's only version.",
        params(
            OrgHeaderParam,
            ("components_id" = String, Path, description = "The catalogue id (UUID)."),
            ("version" = u32, Path, minimum = 1, description = "The per-catalogue version number (1-based).")
        ),
        responses(
            (status = 200, description = "The version was deleted", body = DataResponse<StatusResponse>),
            (status = 404, description = "Components version not found", body = ErrorResponse),
            (status = 409, description = "The version is pinned by a live view, or is the catalogue's last version", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn delete_version(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((components_id, version)): ValidPath<(ComponentsId, Version)>,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::ComponentsWrite])
        .await?;

    match services
        .components
        .delete_version(None, auth.actor(), org_id, components_id, version)
        .await
    {
        Ok(()) => Ok(Response::Success(
            StatusCode::OK,
            json!({ "status": "deleted" }),
        )),

        Err(ComponentsError::VersionNotFound) => Ok(Response::error(
            StatusCode::NOT_FOUND,
            "components version not found",
            Some(json!({ "components_id": components_id, "version": version })),
        )),

        Err(ComponentsError::VersionPinned) => Ok(Response::error(
            StatusCode::CONFLICT,
            "components version is pinned by a live view",
            Some(json!({ "components_id": components_id, "version": version })),
        )),

        Err(ComponentsError::LastVersion) => Ok(Response::error(
            StatusCode::CONFLICT,
            "a catalogue must keep at least one version",
            Some(json!({ "components_id": components_id, "version": version })),
        )),

        Err(err) => Err(err.into()),
    }
}
