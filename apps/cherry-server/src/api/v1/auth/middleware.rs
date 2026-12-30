// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `/v1` authentication middleware and request identity extractor.

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cherry_core::OrgId;
use cherry_core::auth::{AccessDenied, AuthenticatedPrincipal, Scope};
use cherry_core::db::Actor;
use serde_json::json;
use std::sync::Arc;

use super::{AuthState, VerifyError};

use crate::api::v1::responses::{ResponseError, error_response};

/// The authenticated caller for a request: synchronous identity derived from
/// the resolved principal only. Organization authorization is explicit and
/// loaded lazily by the auth service for the target organization.
#[derive(Debug, Clone)]
pub struct AuthContext {
    principal: AuthenticatedPrincipal,
}

impl AuthContext {
    /// The resolved Cherry principal.
    pub fn principal(&self) -> &AuthenticatedPrincipal {
        &self.principal
    }

    /// The internal Cherry principal id.
    pub fn id(&self) -> cherry_core::auth::PrincipalId {
        self.principal.id()
    }

    /// The transaction actor for this request's principal.
    pub fn actor(&self) -> Actor {
        Actor::Principal(self.principal.id())
    }

    /// Whether the principal holds the global admin claim.
    pub fn is_admin(&self) -> bool {
        self.principal.is_admin()
    }
}

/// A principal-only extractor: succeeds for any authenticated principal,
/// needs no organization header, and performs no database lookup.
impl<S> FromRequestParts<S> for AuthContext
where
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self {
            principal: principal_from_parts(parts)?,
        })
    }
}

/// A `403` authorization denial for a missing scope or missing org access.
#[derive(Debug, Clone)]
pub struct ScopeDenied {
    org_id: OrgId,
    required: Vec<Scope>,
    current: Vec<Scope>,
}

impl From<AccessDenied> for ScopeDenied {
    fn from(denied: AccessDenied) -> Self {
        Self {
            org_id: denied.org_id,
            required: denied.required_scopes,
            current: denied.current_scopes,
        }
    }
}

impl IntoResponse for ScopeDenied {
    fn into_response(self) -> Response {
        error_response(
            StatusCode::FORBIDDEN,
            ResponseError {
                message: "required scopes are missing for the organization".to_string(),
                context: Some(json!({
                    "org_id": self.org_id,
                    "required_scopes": self.required,
                    "current_scopes": self.current,
                })),
            },
        )
    }
}

/// Extract the principal inserted by [`require_auth`].
fn principal_from_parts(parts: &Parts) -> Result<AuthenticatedPrincipal, Response> {
    parts
        .extensions
        .get::<AuthenticatedPrincipal>()
        .cloned()
        .ok_or_else(|| unauthorized("authentication is required"))
}

/// Middleware requiring a valid bearer token on every `/v1` request. On
/// success it inserts the resolved [`AuthenticatedPrincipal`] extension and
/// continues; otherwise it returns a `401` (or `503` when the JWKS cannot be
/// reached) envelope.
pub async fn require_auth(
    State(auth): State<Arc<AuthState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer_token(&request) else {
        return unauthorized("missing bearer token");
    };

    let subject = match auth.verifier.verify(token).await {
        Ok(subject) => subject,

        Err(VerifyError::Invalid) => return unauthorized("invalid bearer token"),

        Err(VerifyError::Unavailable(error)) => {
            tracing::error!(%error, "token verification keys unavailable");

            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                ResponseError {
                    message: "authentication is temporarily unavailable".to_string(),
                    context: None,
                },
            );
        }
    };

    let principal = match auth.service.resolve(Actor::System, &subject).await {
        Ok(principal) => principal,

        Err(error) => {
            tracing::error!(%error, "resolving authenticated principal failed");

            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                ResponseError {
                    message: "An unexpected error occurred.".to_string(),
                    context: None,
                },
            );
        }
    };

    request.extensions_mut().insert(principal);

    next.run(request).await
}

/// Extract the raw bearer token from `Authorization`. Scheme matching is
/// case-insensitive; an empty token is treated as absent.
fn bearer_token(request: &Request) -> Option<&str> {
    let value = request.headers().get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;

    if scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty() {
        Some(token.trim())
    } else {
        None
    }
}

/// A `401` envelope carrying a `Bearer` challenge.
fn unauthorized(message: &str) -> Response {
    let mut response = error_response(
        StatusCode::UNAUTHORIZED,
        ResponseError {
            message: message.to_string(),
            context: None,
        },
    );

    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));

    response
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    use axum::body::Body;
    use axum::http::Request;
    use cherry_core::OrgId;
    use cherry_core::auth::PrincipalClaims;
    use cherry_core::auth::v1::schema::{PrincipalId, Subject};

    fn principal(admin: bool) -> AuthenticatedPrincipal {
        let subject = Subject::try_from("test-subject").unwrap();

        AuthenticatedPrincipal::new(
            PrincipalId::new(),
            subject,
            PrincipalClaims { admin: Some(admin) },
        )
    }

    fn parts_with(principal: Option<AuthenticatedPrincipal>) -> Parts {
        let request = Request::builder()
            .uri("/v1/test")
            .body(Body::empty())
            .unwrap();

        let (mut parts, _) = request.into_parts();

        if let Some(principal) = principal {
            parts.extensions.insert(principal);
        }

        parts
    }

    fn actor_matches(actor: Actor, id: PrincipalId) -> bool {
        matches!(actor, Actor::Principal(actor_id) if actor_id == id)
    }

    #[tokio::test]
    async fn auth_context_exposes_synchronous_identity_without_an_org_header() {
        let resolved = principal(false);
        let id = resolved.id();
        let mut parts = parts_with(Some(resolved));

        let context = AuthContext::from_request_parts(&mut parts, &())
            .await
            .unwrap();

        assert_eq!(context.principal().id(), id);
        assert_eq!(context.id(), id);
        assert!(!context.is_admin());
        assert!(actor_matches(context.actor(), id));
    }

    #[tokio::test]
    async fn auth_context_accepts_admins_and_requires_authentication() {
        let mut parts = parts_with(None);

        assert_eq!(
            AuthContext::from_request_parts(&mut parts, &())
                .await
                .unwrap_err()
                .status(),
            StatusCode::UNAUTHORIZED
        );

        let mut parts = parts_with(Some(principal(true)));

        let extracted = AuthContext::from_request_parts(&mut parts, &())
            .await
            .unwrap();

        assert!(extracted.is_admin());
    }

    #[tokio::test]
    async fn scope_denied_response_lists_org_required_and_current_scopes() {
        let org_id = OrgId::new();

        let response = ScopeDenied::from(AccessDenied {
            org_id,
            required_scopes: vec![Scope::AppsRead, Scope::ViewsRead],
            current_scopes: vec![Scope::AppsRead],
        })
        .into_response();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();

        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(
            body["error"]["message"],
            "required scopes are missing for the organization"
        );

        assert_eq!(body["error"]["context"]["org_id"], json!(org_id));

        assert_eq!(
            body["error"]["context"]["required_scopes"],
            json!([Scope::AppsRead, Scope::ViewsRead])
        );

        assert_eq!(
            body["error"]["context"]["current_scopes"],
            json!([Scope::AppsRead])
        );
    }

    #[test]
    fn bearer_token_parses_only_non_empty_case_insensitive_bearer_values() {
        let request = |value: Option<&str>| {
            let mut builder = Request::builder().uri("/");

            if let Some(value) = value {
                builder = builder.header(AUTHORIZATION, value);
            }

            builder.body(Body::empty()).unwrap()
        };

        assert_eq!(
            bearer_token(&request(Some("Bearer token-1"))),
            Some("token-1")
        );

        assert_eq!(
            bearer_token(&request(Some("bearer token-2"))),
            Some("token-2")
        );

        assert_eq!(bearer_token(&request(Some("  Bearer token-3  "))), None);
        assert_eq!(bearer_token(&request(Some("Bearer   "))), None);
        assert_eq!(bearer_token(&request(Some("Basic token"))), None);
        assert_eq!(bearer_token(&request(Some("Bearer"))), None);
        assert_eq!(bearer_token(&request(None)), None);
    }
}
