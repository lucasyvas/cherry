// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations routes: the header organization.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::OrgId;
use cherry_core::V1Services;
use cherry_core::organizations::{Name, Organization, OrganizationsError};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::v1::extractors::{OrgId as OrgHeader, ValidJson, ValidPath};

use crate::api::v1::responses::{
    HandlerListResult, HandlerResult, ListMeta, Response, ResponseList,
};

/// An organization's name, for provisioning or renaming.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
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
async fn create_organization(
    State(V1Services { organizations, .. }): State<V1Services>,
    OrgHeader(org_id): OrgHeader,
    ValidJson(body): ValidJson<OrganizationPayload>,
) -> HandlerResult<Organization> {
    let organization = organizations.ensure(None, org_id, body.name).await?;
    Ok(Response::Success(StatusCode::CREATED, organization))
}

/// List the organizations visible to the org.
async fn list_organizations(
    State(V1Services { organizations, .. }): State<V1Services>,
    OrgHeader(org_id): OrgHeader,
) -> HandlerListResult<Organization> {
    let found = organizations.list(None, org_id).await?;
    let total = found.len() as u64;

    Ok(ResponseList::Success(
        StatusCode::OK,
        found,
        ListMeta { total },
    ))
}

/// Return the header organization.
async fn get_organization(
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
async fn update_organization(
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
async fn delete_organization(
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
