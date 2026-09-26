// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components routes: an org's catalogue identities and their append-only
//! versions — org-scoped (the org arrives via the header). Creating a catalogue
//! also writes its first version; appending a version is append-only.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::components::Name;
use cherry_core::{Components, ComponentsError, ComponentsId, ComponentsVersion, V1Services};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath};

use crate::api::v1::responses::{
    HandlerListResult, HandlerResult, ListMeta, Response, ResponseList,
};

/// A new components catalogue: a per-org unique name and its first version's
/// `<slug>: <definition>` map.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateComponents {
    /// The catalogue's display name (unique per org).
    pub name: Name,
    /// The components definitions: a `<slug>: <definition object>` map.
    pub catalogue: Value,
}

/// A new version to append to an existing catalogue.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateComponentsVersion {
    /// The components definitions: a `<slug>: <definition object>` map.
    pub catalogue: Value,
}

/// A catalogue patch; `None` leaves a field unchanged.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateComponents {
    /// The catalogue's new display name (unique per org).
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
async fn create_components(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidJson(body): ValidJson<CreateComponents>,
) -> HandlerResult<ComponentsVersion> {
    match components
        .create_catalogue(None, org_id, ComponentsId::new(), body.name, body.catalogue)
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

/// List the org's catalogues, by name.
async fn list_components(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
) -> HandlerListResult<Components> {
    let catalogues = components.list_catalogues(None, org_id).await?;
    let total = catalogues.len() as u64;

    Ok(ResponseList::Success(
        StatusCode::OK,
        catalogues,
        ListMeta { total },
    ))
}

/// Return a catalogue within the org.
async fn get_components(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
) -> HandlerResult<Components> {
    let components = match components.get_catalogue(None, org_id, components_id).await {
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
async fn delete_components(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
) -> HandlerResult<Value> {
    match components
        .delete_catalogue(None, org_id, components_id)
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
async fn update_components(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
    ValidJson(body): ValidJson<UpdateComponents>,
) -> HandlerResult<Components> {
    match components
        .update_catalogue(None, org_id, components_id, body.name)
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
async fn create_version(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
    ValidJson(body): ValidJson<CreateComponentsVersion>,
) -> HandlerResult<ComponentsVersion> {
    match components
        .append_version(None, org_id, components_id, body.catalogue)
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
async fn list_versions(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(components_id): ValidPath<ComponentsId>,
) -> HandlerListResult<ComponentsVersion> {
    let versions = components
        .list_versions(None, org_id, components_id)
        .await?;

    let total = versions.len() as u64;

    Ok(ResponseList::Success(
        StatusCode::OK,
        versions,
        ListMeta { total },
    ))
}

/// Return a catalogue version by its per-catalogue number.
async fn get_version(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((components_id, version)): ValidPath<(ComponentsId, i32)>,
) -> HandlerResult<ComponentsVersion> {
    match components
        .get_version(None, org_id, components_id, version)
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
async fn delete_version(
    State(V1Services { components, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath((components_id, version)): ValidPath<(ComponentsId, i32)>,
) -> HandlerResult<Value> {
    match components
        .delete_version(None, org_id, components_id, version)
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
