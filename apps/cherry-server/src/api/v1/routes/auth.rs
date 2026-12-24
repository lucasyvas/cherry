// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Authentication routes: resolve the bearer token's Cherry principal.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use cherry_core::V1Services;
use cherry_core::auth::PrincipalId;
use cherry_core::db::Actor;
use serde::Serialize;

use crate::api::v1::auth::PrincipalContext;
#[cfg(feature = "openapi")]
use crate::api::v1::responses::DataResponse;
use crate::api::v1::responses::{HandlerResult, Response};

/// The currently authenticated Cherry principal.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AuthMeResponse {
    /// The internal Cherry principal id.
    pub principal_id: PrincipalId,
    /// Whether the principal holds the global admin claim.
    pub admin: bool,
}

/// The authentication routes.
pub fn router() -> Router<V1Services> {
    Router::new().nest("/auth", Router::new().route("/me", get(me)))
}

/// Return the resolved principal for the bearer token and attach defaults.
///
/// `require_auth` provisions the principal; this handler then explicitly
/// assigns live default policies for non-admin principals. The docs OIDC
/// callback calls this endpoint once per sign-in to establish access.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/auth/me",
        tag = "Authentication",
        operation_id = "getCurrentPrincipal",
        summary = "Get the current principal",
        description = "Resolves the bearer token's Cherry principal, provisioning it and assigning default policies if needed.",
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
    if !principal.is_admin() {
        auth.assign_default_policies(Actor::System, principal.id())
            .await?;
    }

    Ok(Response::Success(
        StatusCode::OK,
        AuthMeResponse {
            principal_id: principal.id(),
            admin: principal.is_admin(),
        },
    ))
}
