// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations routes: the header organization.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::OrgId;
use cherry_core::Pagination;
use cherry_core::V1Services;
use cherry_core::organizations::{Name, Organization, OrganizationsError};
use serde::Deserialize;
use serde_json::{Value, json};

#[cfg(feature = "openapi")]
use crate::api::v1::extractors::OrgHeaderParam;
use crate::api::v1::extractors::{OrgId as OrgHeader, ValidJson, ValidPath, ValidQuery};

#[cfg(feature = "openapi")]
use crate::api::v1::responses::{DataResponse, ErrorResponse, ListResponse, StatusResponse};
use crate::api::v1::responses::{HandlerListResult, HandlerResult, Response, ResponseList};

/// An organization's name, for provisioning or renaming.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrganizationPayload {
    /// Display name.
    pub name: Name,
}

/// The organizations routes.
pub fn router() -> Router<V1Services> {
    Router::new().nest(
        "/organizations",
        Router::new()
            .route("/", post(create_organization).get(list_organizations))
            .route(
                "/{organization_id}",
                get(get_organization)
                    .patch(update_organization)
                    .delete(delete_organization),
            ),
    )
}

/// Provision the header organization (idempotent).
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/organizations",
        tag = "Organizations",
        operation_id = "createOrganization",
        summary = "Create or fetch an organization",
        description = "Creates the organization identified by the request header, or returns it when it already exists.",
        params(OrgHeaderParam),
        request_body = OrganizationPayload,
        responses(
            (status = 201, description = "The provisioned organization", body = DataResponse<Organization>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn create_organization(
    State(V1Services { organizations, .. }): State<V1Services>,
    OrgHeader(org_id): OrgHeader,
    ValidJson(body): ValidJson<OrganizationPayload>,
) -> HandlerResult<Organization> {
    let organization = organizations.ensure(None, org_id, body.name).await?;
    Ok(Response::Success(StatusCode::CREATED, organization))
}

/// List the organizations visible to the org, newest first.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/organizations",
        tag = "Organizations",
        operation_id = "listOrganizations",
        summary = "List organizations",
        description = "Returns the organizations visible to the caller, newest first.",
        params(OrgHeaderParam, Pagination),
        responses(
            (status = 200, description = "A page of organizations, newest first", body = ListResponse<Organization>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn list_organizations(
    State(V1Services { organizations, .. }): State<V1Services>,
    OrgHeader(org_id): OrgHeader,
    ValidQuery(pagination): ValidQuery<Pagination>,
) -> HandlerListResult<Organization> {
    let found = organizations.list(None, org_id, pagination).await?;
    Ok(ResponseList::page(found))
}

/// Return the header organization.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/organizations/{organization_id}",
        tag = "Organizations",
        operation_id = "getOrganization",
        summary = "Get an organization",
        description = "Returns the organization identified by the path id.",
        params(
            OrgHeaderParam,
            ("organization_id" = String, Path, description = "The organization id (UUID).")
        ),
        responses(
            (status = 200, description = "The organization", body = DataResponse<Organization>),
            (status = 404, description = "Organization not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_organization(
    State(V1Services { organizations, .. }): State<V1Services>,
    OrgHeader(org_id): OrgHeader,
    ValidPath(organization_id): ValidPath<OrgId>,
) -> HandlerResult<Organization> {
    match organizations.get(None, org_id, organization_id).await? {
        Some(organization) => Ok(Response::Success(StatusCode::OK, organization)),
        None => Ok(organization_not_found(org_id, organization_id)),
    }
}

/// Rename the header organization.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        patch,
        path = "/organizations/{organization_id}",
        tag = "Organizations",
        operation_id = "updateOrganization",
        summary = "Rename an organization",
        description = "Renames the organization identified by the path id.",
        params(
            OrgHeaderParam,
            ("organization_id" = String, Path, description = "The organization id (UUID).")
        ),
        request_body = OrganizationPayload,
        responses(
            (status = 200, description = "The renamed organization", body = DataResponse<Organization>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse),
            (status = 404, description = "Organization not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn update_organization(
    State(V1Services { organizations, .. }): State<V1Services>,
    OrgHeader(org_id): OrgHeader,
    ValidPath(organization_id): ValidPath<OrgId>,
    ValidJson(body): ValidJson<OrganizationPayload>,
) -> HandlerResult<Organization> {
    match organizations
        .update(None, org_id, organization_id, body.name)
        .await
    {
        Ok(organization) => Ok(Response::Success(StatusCode::OK, organization)),
        Err(OrganizationsError::NotFound) => Ok(organization_not_found(org_id, organization_id)),
        Err(err) => Err(err.into()),
    }
}

/// Soft-delete the header organization.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        delete,
        path = "/organizations/{organization_id}",
        tag = "Organizations",
        operation_id = "deleteOrganization",
        summary = "Delete an organization",
        description = "Deletes the organization identified by the path id once it has no remaining resources.",
        params(
            OrgHeaderParam,
            ("organization_id" = String, Path, description = "The organization id (UUID).")
        ),
        responses(
            (status = 200, description = "The organization was deleted", body = DataResponse<StatusResponse>),
            (status = 404, description = "Organization not found", body = ErrorResponse),
            (status = 409, description = "Organization still has live dependents", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn delete_organization(
    State(V1Services { organizations, .. }): State<V1Services>,
    OrgHeader(org_id): OrgHeader,
    ValidPath(organization_id): ValidPath<OrgId>,
) -> HandlerResult<Value> {
    match organizations.delete(None, org_id, organization_id).await {
        Ok(()) => Ok(Response::Success(
            StatusCode::OK,
            json!({ "status": "deleted" }),
        )),

        Err(OrganizationsError::NotFound) => Ok(organization_not_found(org_id, organization_id)),

        Err(OrganizationsError::HasDependents) => Ok(Response::error(
            StatusCode::CONFLICT,
            "organization still has live dependents",
            Some(json!({ "organization_id": organization_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// A 404 for an organization the header org does not own.
fn organization_not_found<T: serde::Serialize>(
    org_id: OrgId,
    organization_id: OrgId,
) -> Response<T> {
    Response::error(
        StatusCode::NOT_FOUND,
        "organization not found",
        Some(json!({ "org_id": org_id, "organization_id": organization_id })),
    )
}
