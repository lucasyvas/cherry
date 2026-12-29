// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `/v1` authentication middleware and request-scoped auth extractors.

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cherry_core::OrgId;
use cherry_core::V1Services;
use cherry_core::auth::{AuthenticatedPrincipal, OrgAccess, PrincipalClaims, Scope};
use cherry_core::db::Actor;
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;

use super::{AuthState, VerifyError};
use crate::api::v1::extractors::OrgId as OrgIdExtractor;
use crate::api::v1::responses::{ResponseError, error_response};

/// An authenticated admin context: a principal holding the global `admin`
/// claim. Admins bypass org-scoped grant checks and need no per-tenant grants.
#[derive(Debug, Clone)]
pub struct AdminContext {
    principal: AuthenticatedPrincipal,
}

impl AdminContext {
    fn new(principal: AuthenticatedPrincipal) -> Self {
        Self { principal }
    }

    /// The resolved Cherry principal.
    pub fn principal(&self) -> &AuthenticatedPrincipal {
        &self.principal
    }

    /// The transaction actor for this request's principal.
    pub fn actor(&self) -> Actor {
        Actor::Principal(self.principal.id())
    }

    /// Whether the principal holds the global admin claim (always true here).
    pub fn is_admin(&self) -> bool {
        true
    }

    /// The database-backed claims.
    pub fn claims(&self) -> &PrincipalClaims {
        self.principal.claims()
    }
}

/// An org-scoped authenticated context: a non-admin principal and the
/// effective access loaded for the request's `x-cherry-org-id` organization.
/// Other organizations are not loaded, so checks against them are denied.
#[derive(Debug, Clone)]
pub struct ScopedContext {
    principal: AuthenticatedPrincipal,
    org_id: OrgId,
    access: Option<OrgAccess>,
}

impl ScopedContext {
    /// The resolved Cherry principal.
    pub fn principal(&self) -> &AuthenticatedPrincipal {
        &self.principal
    }

    /// The transaction actor for this request's principal.
    pub fn actor(&self) -> Actor {
        Actor::Principal(self.principal.id())
    }

    /// The request organization this context was loaded for.
    pub fn org_id(&self) -> OrgId {
        self.org_id
    }

    /// The effective access loaded for the request organization, if any.
    pub fn access(&self) -> Option<&OrgAccess> {
        self.access.as_ref()
    }

    /// Whether this context is the global admin branch (always false here).
    pub fn is_admin(&self) -> bool {
        false
    }

    /// The database-backed claims.
    pub fn claims(&self) -> &PrincipalClaims {
        self.principal.claims()
    }

    fn access_for(&self, org_id: OrgId) -> Option<&OrgAccess> {
        (org_id == self.org_id)
            .then_some(self.access.as_ref())
            .flatten()
    }

    /// Whether the principal holds `scope` for `org_id` (org admins satisfy
    /// every org scope in their organization).
    pub fn has_scope(&self, org_id: OrgId, scope: Scope) -> bool {
        self.access_for(org_id)
            .is_some_and(|access| access.has_scope(scope))
    }

    /// Require every scope in `scopes` for `org_id`, returning a
    /// machine-readable denial when any grant is missing.
    pub fn authorize(&self, org_id: OrgId, scopes: impl AsRef<[Scope]>) -> Result<(), ScopeDenied> {
        let required = scopes.as_ref();

        match self.access_for(org_id) {
            Some(access) if required.iter().all(|scope| access.has_scope(*scope)) => Ok(()),

            Some(access) => Err(ScopeDenied::new(
                org_id,
                required.iter().copied(),
                &access.scopes,
            )),

            None => Err(ScopeDenied::new(
                org_id,
                required.iter().copied(),
                &HashSet::new(),
            )),
        }
    }
}

/// The handler-facing authorization context, an enum over the admin and
/// org-scoped branches. Use [`AdminContext`] when only admins are allowed,
/// [`ScopedContext`] when only a scoped non-admin grant is allowed, and this
/// enum when either branch is acceptable.
#[derive(Debug, Clone)]
pub enum AuthContext {
    /// The principal holds the global admin claim.
    Admin(AdminContext),
    /// The principal has an org-scoped grant context.
    Scoped(ScopedContext),
}

impl AuthContext {
    /// The resolved Cherry principal.
    pub fn principal(&self) -> &AuthenticatedPrincipal {
        match self {
            Self::Admin(context) => context.principal(),
            Self::Scoped(context) => context.principal(),
        }
    }

    /// The transaction actor for this request's principal.
    pub fn actor(&self) -> Actor {
        match self {
            Self::Admin(context) => context.actor(),
            Self::Scoped(context) => context.actor(),
        }
    }

    /// Whether the principal holds the global admin claim.
    pub fn is_admin(&self) -> bool {
        matches!(self, Self::Admin(_))
    }

    /// The database-backed claims.
    pub fn claims(&self) -> &PrincipalClaims {
        self.principal().claims()
    }

    /// Whether the context may administer `org_id`: global admins always may,
    /// and scoped contexts may when assigned that organization's `org_admin`
    /// policy.
    pub fn can_administer_org(&self, org_id: OrgId) -> bool {
        match self {
            Self::Admin(_) => true,

            Self::Scoped(context) => context
                .access_for(org_id)
                .is_some_and(|access| access.org_admin),
        }
    }

    /// Whether the context satisfies `scope` for `org_id`. Admins satisfy every
    /// scope; scoped contexts check their loaded database grants.
    pub fn has_scope(&self, org_id: OrgId, scope: Scope) -> bool {
        match self {
            Self::Admin(_) => true,
            Self::Scoped(context) => context.has_scope(org_id, scope),
        }
    }

    /// Require every scope in `scopes` for `org_id`. The admin branch always
    /// succeeds without loading grants; the scoped branch checks its
    /// database-loaded scopes.
    pub fn authorize(&self, org_id: OrgId, scopes: impl AsRef<[Scope]>) -> Result<(), ScopeDenied> {
        match self {
            Self::Admin(_) => Ok(()),
            Self::Scoped(context) => context.authorize(org_id, scopes),
        }
    }
}

/// A minimal authenticated context carrying only the resolved principal. Use
/// this for endpoints that need identity without an organization header.
#[derive(Debug, Clone)]
pub struct PrincipalContext {
    principal: AuthenticatedPrincipal,
}

impl PrincipalContext {
    /// The resolved Cherry principal.
    pub fn principal(&self) -> &AuthenticatedPrincipal {
        &self.principal
    }

    /// The internal Cherry principal id.
    pub fn id(&self) -> cherry_core::auth::PrincipalId {
        self.principal.id()
    }

    /// Whether the principal holds the global admin claim.
    pub fn is_admin(&self) -> bool {
        self.principal.is_admin()
    }

    /// The transaction actor for this request's principal.
    pub fn actor(&self) -> Actor {
        Actor::Principal(self.principal.id())
    }
}

/// A principal-only extractor: succeeds for any authenticated principal and
/// needs no organization header.
impl<S> FromRequestParts<S> for PrincipalContext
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

/// A `403` authorization denial for a missing scope or mismatched org.
#[derive(Debug, Clone)]
pub struct ScopeDenied {
    org_id: OrgId,
    required: Vec<Scope>,
    current: Vec<Scope>,
}

impl ScopeDenied {
    fn new(
        org_id: OrgId,
        required: impl IntoIterator<Item = Scope>,
        current: &HashSet<Scope>,
    ) -> Self {
        let mut required: Vec<Scope> = required.into_iter().collect();

        required.sort();
        required.dedup();

        let mut current: Vec<Scope> = current.iter().copied().collect();

        current.sort();

        Self {
            org_id,
            required,
            current,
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

/// An admin-only extractor: succeeds only for the global admin claim, yielding
/// [`AdminContext`]; otherwise `403`.
impl<S> FromRequestParts<S> for AdminContext
where
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let principal = principal_from_parts(parts)?;

        if !principal.is_admin() {
            return Err(forbidden("admin access required"));
        }

        Ok(Self::new(principal))
    }
}

/// A scoped-only extractor: succeeds for a non-admin principal with a valid
/// org header and loads only that organization's effective access. Admins have
/// no scoped branch, so this extractor rejects them with `403`.
impl FromRequestParts<V1Services> for ScopedContext {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &V1Services,
    ) -> Result<Self, Self::Rejection> {
        let principal = principal_from_parts(parts)?;

        if principal.is_admin() {
            return Err(forbidden("scoped access required"));
        }

        let OrgIdExtractor(org_id) = OrgIdExtractor::from_request_parts(parts, state).await?;
        let access = load_request_org_access(state, &principal, org_id).await?;

        Ok(Self {
            principal,
            org_id,
            access,
        })
    }
}

/// The either-branch extractor: admins become [`AuthContext::Admin`] with no
/// organization lookup, and everyone else becomes [`AuthContext::Scoped`] with
/// access loaded only for the request's `x-cherry-org-id` organization.
impl FromRequestParts<V1Services> for AuthContext {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &V1Services,
    ) -> Result<Self, Self::Rejection> {
        let principal = principal_from_parts(parts)?;

        if principal.is_admin() {
            return Ok(Self::Admin(AdminContext::new(principal)));
        }

        let OrgIdExtractor(org_id) = OrgIdExtractor::from_request_parts(parts, state).await?;
        let access = load_request_org_access(state, &principal, org_id).await?;

        Ok(Self::Scoped(ScopedContext {
            principal,
            org_id,
            access,
        }))
    }
}

async fn load_request_org_access(
    state: &V1Services,
    principal: &AuthenticatedPrincipal,
    org_id: OrgId,
) -> Result<Option<OrgAccess>, Response> {
    match state
        .auth
        .org_access(Actor::System, principal.id(), org_id)
        .await
    {
        Ok(access) => Ok(access),

        Err(error) => {
            tracing::error!(%error, "loading organization access failed");

            Err(error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                ResponseError {
                    message: "An unexpected error occurred.".to_string(),
                    context: None,
                },
            ))
        }
    }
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

/// A `403` envelope.
fn forbidden(message: &str) -> Response {
    error_response(
        StatusCode::FORBIDDEN,
        ResponseError {
            message: message.to_string(),
            context: None,
        },
    )
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use axum::body::Body;
    use axum::http::Request;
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

    fn org_access(scopes: HashSet<Scope>) -> OrgAccess {
        OrgAccess {
            org_admin: false,
            scopes,
        }
    }

    #[test]
    fn admin_context_exposes_the_principal_and_claims() {
        let principal = principal(true);
        let id = principal.id();
        let context = AdminContext::new(principal);

        assert_eq!(context.principal().id(), id);
        assert!(context.is_admin());
        assert!(context.claims().is_admin());
        assert!(actor_matches(context.actor(), id));
    }

    #[test]
    fn scoped_context_checks_org_and_scopes() {
        let principal = principal(false);
        let id = principal.id();
        let org_id = OrgId::new();
        let other_org = OrgId::new();
        let scopes = HashSet::from([Scope::AppsRead, Scope::ViewsRead]);

        let context = ScopedContext {
            principal,
            org_id,
            access: Some(org_access(scopes.clone())),
        };

        assert_eq!(context.principal().id(), id);
        assert_eq!(context.org_id(), org_id);
        assert_eq!(context.access().map(|access| &access.scopes), Some(&scopes));
        assert!(!context.is_admin());
        assert!(!context.claims().is_admin());
        assert!(actor_matches(context.actor(), id));
        assert!(context.has_scope(org_id, Scope::AppsRead));
        assert!(!context.has_scope(other_org, Scope::AppsRead));
        assert!(!context.has_scope(org_id, Scope::ModelsRead));
        assert!(context.authorize(org_id, [Scope::AppsRead]).is_ok());

        assert!(
            context
                .authorize(org_id, [Scope::AppsRead, Scope::ModelsRead])
                .is_err()
        );

        let denied = context.authorize(other_org, [Scope::AppsRead]).unwrap_err();

        assert_eq!(denied.org_id, other_org);
        assert!(denied.current.is_empty());
    }

    #[test]
    fn scoped_context_denies_other_organizations_without_loading_them() {
        let principal = principal(false);
        let org_id = OrgId::new();
        let other_org = OrgId::new();

        let context = ScopedContext {
            principal,
            org_id,
            access: Some(org_access(HashSet::from([Scope::AppsRead]))),
        };

        assert!(context.has_scope(org_id, Scope::AppsRead));
        assert!(!context.has_scope(other_org, Scope::ViewsRead));
        assert!(context.authorize(org_id, [Scope::AppsRead]).is_ok());

        let denied = context
            .authorize(other_org, [Scope::ViewsRead])
            .unwrap_err();

        assert_eq!(denied.org_id, other_org);
        assert!(denied.current.is_empty());
    }

    #[test]
    fn auth_context_dispatches_admin_and_scoped_branches() {
        let org_id = OrgId::new();
        let admin_principal = principal(true);
        let admin_id = admin_principal.id();
        let admin = AuthContext::Admin(AdminContext::new(admin_principal));

        assert_eq!(admin.principal().id(), admin_id);
        assert!(actor_matches(admin.actor(), admin_id));
        assert!(admin.is_admin());
        assert!(admin.claims().is_admin());
        assert!(admin.has_scope(org_id, Scope::AppsRead));
        assert!(admin.authorize(org_id, [Scope::AppsWrite]).is_ok());

        let scoped_principal = principal(false);
        let scoped_id = scoped_principal.id();

        let scoped = AuthContext::Scoped(ScopedContext {
            principal: scoped_principal,
            org_id,
            access: Some(org_access(HashSet::from([Scope::AppsRead]))),
        });

        assert_eq!(scoped.principal().id(), scoped_id);
        assert!(actor_matches(scoped.actor(), scoped_id));
        assert!(!scoped.is_admin());
        assert!(!scoped.claims().is_admin());
        assert!(scoped.has_scope(org_id, Scope::AppsRead));
        assert!(!scoped.has_scope(org_id, Scope::ViewsRead));
        assert!(scoped.authorize(org_id, [Scope::AppsRead]).is_ok());
        assert!(scoped.authorize(org_id, [Scope::ViewsRead]).is_err());
    }

    #[tokio::test]
    async fn scope_denied_response_lists_org_required_and_current_scopes() {
        let org_id = OrgId::new();

        let response = ScopeDenied::new(
            org_id,
            [Scope::ViewsRead, Scope::AppsRead, Scope::AppsRead],
            &HashSet::from([Scope::AppsRead]),
        )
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

    #[tokio::test]
    async fn principal_context_requires_authentication() {
        let resolved = principal(false);
        let id = resolved.id();

        let context = PrincipalContext {
            principal: resolved,
        };

        assert_eq!(context.principal().id(), id);
        assert_eq!(context.id(), id);
        assert!(!context.is_admin());

        let mut parts = parts_with(None);

        assert_eq!(
            PrincipalContext::from_request_parts(&mut parts, &())
                .await
                .unwrap_err()
                .status(),
            StatusCode::UNAUTHORIZED
        );

        let mut parts = parts_with(Some(principal(true)));

        let extracted = PrincipalContext::from_request_parts(&mut parts, &())
            .await
            .unwrap();

        assert!(extracted.is_admin());
    }

    #[tokio::test]
    async fn admin_extractor_rejects_missing_and_non_admin_principals() {
        let mut parts = parts_with(None);

        assert_eq!(
            AdminContext::from_request_parts(&mut parts, &())
                .await
                .unwrap_err()
                .status(),
            StatusCode::UNAUTHORIZED
        );

        let mut parts = parts_with(Some(principal(false)));

        assert_eq!(
            AdminContext::from_request_parts(&mut parts, &())
                .await
                .unwrap_err()
                .status(),
            StatusCode::FORBIDDEN
        );

        let mut parts = parts_with(Some(principal(true)));

        let extracted = AdminContext::from_request_parts(&mut parts, &())
            .await
            .unwrap();

        assert!(extracted.is_admin());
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

#[cfg(test)]
mod more_tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use cherry_core::auth::v1::schema::{PrincipalId, Subject};
    use cherry_core::{ServicesArgs, V1Services, create_services};
    use cherry_render::AiConfig;
    use secrecy::SecretString;
    use std::time::Duration;

    fn principal(admin: bool) -> AuthenticatedPrincipal {
        AuthenticatedPrincipal::new(
            PrincipalId::new(),
            Subject::try_from("test-subject").unwrap(),
            PrincipalClaims { admin: Some(admin) },
        )
    }

    fn services() -> V1Services {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(100))
            .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
            .unwrap();

        create_services(
            ServicesArgs {
                encryption_key: SecretString::from("test-encryption-key"),
                ai: AiConfig {
                    base_url: "http://127.0.0.1:1".to_owned(),
                    api_key: SecretString::from("test-api-key"),
                    model: "test-model".to_owned(),
                    provider_name: "test".to_owned(),
                },
                max_attempts: None,
            },
            pool,
        )
        .unwrap()
        .v1
    }

    fn parts(principal: Option<AuthenticatedPrincipal>, org: Option<OrgId>) -> Parts {
        let mut builder = Request::builder().uri("/v1/test");

        if let Some(org) = org {
            builder = builder.header("x-cherry-org-id", org.to_string());
        }

        let (mut parts, _) = builder.body(Body::empty()).unwrap().into_parts();

        if let Some(principal) = principal {
            parts.extensions.insert(principal);
        }

        parts
    }

    #[tokio::test]
    async fn extractors_dispatch_admin_and_scoped_principals() {
        let state = services();

        let mut admin_parts = parts(Some(principal(true)), None);

        let admin = AuthContext::from_request_parts(&mut admin_parts, &state)
            .await
            .unwrap();

        assert!(admin.is_admin());

        let mut scoped_parts = parts(Some(principal(true)), None);

        assert_eq!(
            ScopedContext::from_request_parts(&mut scoped_parts, &state)
                .await
                .unwrap_err()
                .status(),
            StatusCode::FORBIDDEN
        );

        let mut missing_org = parts(Some(principal(false)), None);

        assert_eq!(
            ScopedContext::from_request_parts(&mut missing_org, &state)
                .await
                .unwrap_err()
                .status(),
            StatusCode::BAD_REQUEST
        );

        assert_eq!(
            AuthContext::from_request_parts(&mut missing_org, &state)
                .await
                .unwrap_err()
                .status(),
            StatusCode::BAD_REQUEST
        );

        let mut failing = parts(Some(principal(false)), Some(OrgId::new()));

        assert_eq!(
            ScopedContext::from_request_parts(&mut failing, &state)
                .await
                .unwrap_err()
                .status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );

        assert_eq!(
            AuthContext::from_request_parts(&mut failing, &state)
                .await
                .unwrap_err()
                .status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );

        let mut missing = parts(None, None);

        assert_eq!(
            AuthContext::from_request_parts(&mut missing, &state)
                .await
                .unwrap_err()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
}
