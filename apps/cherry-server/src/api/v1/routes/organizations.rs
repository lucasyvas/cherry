// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations routes: creation and the organization's own lifecycle. These
//! endpoints are tenant roots, so they carry no `x-cherry-org-id` header and
//! are addressed purely by id.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::OrgId;
use cherry_core::Page;
use cherry_core::Pagination;
use cherry_core::Scope;
use cherry_core::V1Services;
use cherry_core::organizations::{Name, Organization, OrganizationsError};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::v1::auth::AuthContext;
use crate::api::v1::extractors::{ValidJson, ValidPath, ValidQuery};

#[cfg(feature = "openapi")]
use crate::api::v1::extractors::PaginationParams;
#[cfg(feature = "openapi")]
use crate::api::v1::responses::{DataResponse, ErrorResponse, ListResponse, StatusResponse};

use crate::api::v1::responses::{HandlerListResult, HandlerResult, Response, ResponseList};

/// An organization's name.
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

/// Create an organization.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/organizations",
        tag = "Organizations",
        operation_id = "createOrganization",
        summary = "Create an organization",
        description = "Creates an organization and makes the caller its organization admin. Allowed for global admins and non-client user principals; client principals cannot create organizations. Organization creation is not governed by org-scoped scopes.",
        request_body = OrganizationPayload,
        responses(
            (status = 201, description = "The created organization", body = DataResponse<Organization>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse),
            (status = 403, description = "Organization creation is not allowed", body = ErrorResponse),
            (status = 409, description = "The organization already exists", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn create_organization(
    auth: AuthContext,
    State(services): State<V1Services>,
    ValidJson(body): ValidJson<OrganizationPayload>,
) -> HandlerResult<Organization> {
    if !services
        .auth
        .can_create_organization(auth.actor(), auth.principal())
        .await?
    {
        return Ok(Response::error(
            StatusCode::FORBIDDEN,
            "organization creation is not allowed",
            None,
        ));
    }

    match services
        .organizations
        .create(None, auth.actor(), auth.id(), body.name)
        .await
    {
        Ok(organization) => Ok(Response::Success(StatusCode::CREATED, organization)),

        Err(OrganizationsError::AlreadyExists) => Ok(Response::error(
            StatusCode::CONFLICT,
            "organization already exists",
            None,
        )),

        Err(err) => Err(err.into()),
    }
}

/// List the organizations the caller can access, newest first.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/organizations",
        tag = "Organizations",
        operation_id = "listOrganizations",
        summary = "List organizations",
        description = "Returns organizations where the caller has `organization_read` (org admins satisfy this through their wildcard), newest first. Global admins receive every organization.",
        params(PaginationParams),
        responses(
            (status = 200, description = "A page of accessible organizations, newest first", body = ListResponse<Organization>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn list_organizations(
    auth: AuthContext,
    State(services): State<V1Services>,
    ValidQuery(pagination): ValidQuery<Pagination<OrgId>>,
) -> HandlerListResult<Organization> {
    // An empty filter means "all organizations" and is reserved for global
    // admins. Non-admins without grants must get an empty page, not the
    // unfiltered listing.
    let filter = if auth.is_admin() {
        Vec::new()
    } else {
        let accessible = services
            .auth
            .accessible_organizations(auth.actor(), auth.principal())
            .await?;

        let ids: Vec<OrgId> = accessible
            .into_iter()
            .filter(|organization| {
                organization.org_admin || organization.scopes.contains(&Scope::OrganizationRead)
            })
            .map(|organization| organization.organization_id)
            .collect();

        if ids.is_empty() {
            return Ok(ResponseList::page(Page::empty()));
        }

        ids
    };

    let found = services
        .organizations
        .list(None, auth.actor(), &filter, pagination)
        .await?;

    Ok(ResponseList::page(found))
}

/// Return an organization by id.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/organizations/{organization_id}",
        tag = "Organizations",
        operation_id = "getOrganization",
        summary = "Get an organization",
        description = "Returns an organization by id. Non-admins need `organization_read` in the organization (org admins satisfy this through their wildcard).",
        params(("organization_id" = String, Path, description = "The organization id (UUID).")),
        responses(
            (status = 200, description = "The organization", body = DataResponse<Organization>),
            (status = 403, description = "Required organization scope is missing", body = ErrorResponse),
            (status = 404, description = "Organization not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_organization(
    auth: AuthContext,
    State(services): State<V1Services>,
    ValidPath(organization_id): ValidPath<OrgId>,
) -> HandlerResult<Organization> {
    services
        .auth
        .authorize(
            auth.principal(),
            organization_id,
            &[Scope::OrganizationRead],
        )
        .await?;

    match services
        .organizations
        .get(None, auth.actor(), organization_id)
        .await?
    {
        Some(organization) => Ok(Response::Success(StatusCode::OK, organization)),
        None => Ok(organization_not_found(organization_id)),
    }
}

/// Rename an organization.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        patch,
        path = "/organizations/{organization_id}",
        tag = "Organizations",
        operation_id = "updateOrganization",
        summary = "Rename an organization",
        description = "Renames an organization by id. Non-admins need `organization_write` in the organization (org admins satisfy this through their wildcard).",
        params(("organization_id" = String, Path, description = "The organization id (UUID).")),
        request_body = OrganizationPayload,
        responses(
            (status = 200, description = "The renamed organization", body = DataResponse<Organization>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse),
            (status = 403, description = "Required organization scope is missing", body = ErrorResponse),
            (status = 404, description = "Organization not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn update_organization(
    auth: AuthContext,
    State(services): State<V1Services>,
    ValidPath(organization_id): ValidPath<OrgId>,
    ValidJson(body): ValidJson<OrganizationPayload>,
) -> HandlerResult<Organization> {
    services
        .auth
        .authorize(
            auth.principal(),
            organization_id,
            &[Scope::OrganizationWrite],
        )
        .await?;

    match services
        .organizations
        .update(None, auth.actor(), organization_id, body.name)
        .await
    {
        Ok(organization) => Ok(Response::Success(StatusCode::OK, organization)),
        Err(OrganizationsError::NotFound) => Ok(organization_not_found(organization_id)),
        Err(err) => Err(err.into()),
    }
}

/// Soft-delete an organization.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        delete,
        path = "/organizations/{organization_id}",
        tag = "Organizations",
        operation_id = "deleteOrganization",
        summary = "Delete an organization",
        description = "Deletes an organization by id once it has no remaining resources. Non-admins need `organization_write` in the organization (org admins satisfy this through their wildcard).",
        params(("organization_id" = String, Path, description = "The organization id (UUID).")),
        responses(
            (status = 200, description = "The organization was deleted", body = DataResponse<StatusResponse>),
            (status = 403, description = "Required organization scope is missing", body = ErrorResponse),
            (status = 404, description = "Organization not found", body = ErrorResponse),
            (status = 409, description = "Organization still has live dependents", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn delete_organization(
    auth: AuthContext,
    State(services): State<V1Services>,
    ValidPath(organization_id): ValidPath<OrgId>,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(
            auth.principal(),
            organization_id,
            &[Scope::OrganizationWrite],
        )
        .await?;

    match services
        .organizations
        .delete(None, auth.actor(), organization_id)
        .await
    {
        Ok(()) => Ok(Response::Success(
            StatusCode::OK,
            json!({ "status": "deleted" }),
        )),

        Err(OrganizationsError::NotFound) => Ok(organization_not_found(organization_id)),

        Err(OrganizationsError::HasDependents) => Ok(Response::error(
            StatusCode::CONFLICT,
            "organization still has live dependents",
            Some(json!({ "organization_id": organization_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// A 404 for a missing organization.
fn organization_not_found<T: serde::Serialize>(organization_id: OrgId) -> Response<T> {
    Response::error(
        StatusCode::NOT_FOUND,
        "organization not found",
        Some(json!({ "organization_id": organization_id })),
    )
}
