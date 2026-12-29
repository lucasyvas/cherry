// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Authentication routes: current principal, scope discovery, and client
//! binding creation.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::auth::PrincipalId;
use cherry_core::auth::{AccessibleOrganization, Client, ClientName, Scope, Subject};
use cherry_core::db::Actor;
use cherry_core::{AuthError, V1Services};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::v1::auth::{AuthContext, PrincipalContext};
use crate::api::v1::extractors::OrgId as OrgHeader;
use crate::api::v1::extractors::ValidJson;
#[cfg(feature = "openapi")]
use crate::api::v1::responses::DataResponse;
use crate::api::v1::responses::{HandlerResult, Response};

/// The signed-in user or client and its accessible organizations.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AuthMeResponse {
    /// Cherry principal id.
    pub principal_id: PrincipalId,
    /// External identity-provider subject.
    pub subject: Subject,
    /// Whether the user or client has global admin access.
    pub admin: bool,
    /// Whether the user or client may create organizations.
    pub can_create_organization: bool,
    /// Organizations the user or client can access.
    pub organizations: Vec<AccessibleOrganization>,
}

/// A scope available for clients.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ScopeInfo {
    /// Scope name.
    pub name: Scope,
    /// Scope description.
    pub description: String,
}

/// Request body for creating a client.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CreateClientRequest {
    /// Client name, unique in the organization.
    pub name: ClientName,
    /// External token subject to bind.
    pub subject: Subject,
    /// Non-empty scopes to grant the client.
    pub scopes: Vec<Scope>,
}

/// The authentication routes.
pub fn router() -> Router<V1Services> {
    Router::new().nest(
        "/auth",
        Router::new()
            .route("/me", get(me))
            .route("/scopes", get(scopes))
            .route("/clients", post(create_client)),
    )
}

/// Return the signed-in user or client, its accessible organizations, and
/// whether it may create organizations. This endpoint has no side effects.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/auth/me",
        tag = "Authentication",
        operation_id = "getCurrentPrincipal",
        summary = "Get the current principal",
        description = "Returns the signed-in user or client, whether it may create organizations, and the organizations it can access.",
        responses(
            (status = 200, description = "The current principal", body = DataResponse<AuthMeResponse>),
            (status = 401, description = "Missing or invalid bearer token")
        )
    )
)]
pub(crate) async fn me(
    State(V1Services { auth, .. }): State<V1Services>,
    principal: PrincipalContext,
) -> HandlerResult<AuthMeResponse> {
    let actor = Actor::System;

    let organizations = auth
        .accessible_organizations(actor, principal.principal())
        .await?;

    let can_create_organization = auth
        .can_create_organization(actor, principal.principal())
        .await?;

    Ok(Response::Success(
        StatusCode::OK,
        AuthMeResponse {
            principal_id: principal.id(),
            subject: principal.principal().subject().clone(),
            admin: principal.is_admin(),
            can_create_organization,
            organizations,
        },
    ))
}

/// Discover the scopes available for clients, in stable order.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/auth/scopes",
        tag = "Authentication",
        operation_id = "listClientScopes",
        summary = "List client-assignable scopes",
        description = "Returns the scopes available for clients, in stable order.",
        responses(
            (status = 200, description = "The client-assignable scopes", body = Vec<ScopeInfo>),
            (status = 401, description = "Missing or invalid bearer token")
        )
    )
)]
pub(crate) async fn scopes(_principal: PrincipalContext) -> HandlerResult<Vec<ScopeInfo>> {
    let scopes = Scope::client_assignable()
        .iter()
        .map(|&scope| ScopeInfo {
            name: scope,
            description: scope.description().to_owned(),
        })
        .collect();

    Ok(Response::Success(StatusCode::OK, scopes))
}

/// Create a client in the organization selected by the request header. Provider
/// client credentials are managed by the caller and never stored by Cherry.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/auth/clients",
        tag = "Authentication",
        operation_id = "createClient",
        summary = "Create a client binding",
        description = "Creates a client with the selected scopes.",
        params(crate::api::v1::extractors::OrgHeaderParam),
        request_body = CreateClientRequest,
        responses(
            (status = 201, description = "The created client binding", body = DataResponse<Client>),
            (status = 400, description = "Invalid input or scopes", body = crate::api::v1::responses::ErrorResponse),
            (status = 403, description = "Not an organization administrator", body = crate::api::v1::responses::ErrorResponse),
            (status = 409, description = "Client name or subject already exists", body = crate::api::v1::responses::ErrorResponse)
        )
    )
)]
pub(crate) async fn create_client(
    auth: AuthContext,
    State(V1Services { auth: service, .. }): State<V1Services>,
    OrgHeader(org_id): OrgHeader,
    ValidJson(body): ValidJson<CreateClientRequest>,
) -> HandlerResult<Client> {
    if !auth.can_administer_org(org_id) {
        return Ok(Response::error(
            StatusCode::FORBIDDEN,
            "organization administrator access required",
            Some(json!({ "organization_id": org_id })),
        ));
    }

    match service
        .create_client(auth.actor(), org_id, body.name, body.subject, body.scopes)
        .await
    {
        Ok(client) => Ok(Response::Success(StatusCode::CREATED, client)),

        Err(AuthError::InvalidScopes) => Ok(Response::error(
            StatusCode::BAD_REQUEST,
            "invalid client scopes",
            None,
        )),

        Err(AuthError::Conflict) => Ok(Response::error(
            StatusCode::CONFLICT,
            "client name or subject already exists",
            None,
        )),

        Err(err) => Err(err.into()),
    }
}
