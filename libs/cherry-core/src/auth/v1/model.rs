// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth models: typed claims, policy documents, clients, org access, and the
//! resolved authenticated principal.

use serde::Deserialize;
use std::collections::HashSet;
use thiserror::Error;
use time::OffsetDateTime;

use crate::OrgId;

use crate::auth::v1::schema::{
    ClientId, ClientName, POLICY_DOCUMENT_FIELD_SCOPES, POLICY_DOCUMENT_FIELD_TYPE,
    POLICY_DOCUMENT_FIELD_VERSION, POLICY_DOCUMENT_TYPE_ORG_ADMIN, POLICY_DOCUMENT_TYPE_SCOPES,
    POLICY_DOCUMENT_VERSION, PrincipalId, Scope, Subject,
};

/// A versioned policy document.
///
/// The first version supports exactly two shapes: an explicit list of
/// org-scoped `scopes`, or `org_admin` (full access within the policy's
/// owning organization). Documents are validated strictly on write and fail
/// closed when an unsupported/invalid document is encountered on read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDocument {
    /// An explicit, non-empty, duplicate-free list of org scopes.
    Scopes(Vec<Scope>),
    /// Full access inside the policy's owning organization only.
    OrgAdmin,
}

impl PolicyDocument {
    /// Build a validated `scopes` document, sorting scopes deterministically.
    ///
    /// # Errors
    ///
    /// Returns an error when the scope list is empty or contains duplicates.
    pub fn scopes(mut scopes: Vec<Scope>) -> Result<Self, PolicyDocumentError> {
        if scopes.is_empty() {
            return Err(PolicyDocumentError::EmptyScopes);
        }

        let mut seen = HashSet::with_capacity(scopes.len());

        for scope in &scopes {
            if !scope.is_org_scope() {
                return Err(PolicyDocumentError::NonOrgScope(*scope));
            }

            if !seen.insert(*scope) {
                return Err(PolicyDocumentError::DuplicateScope(*scope));
            }
        }

        scopes.sort();

        Ok(Self::Scopes(scopes))
    }

    /// The system-managed `org_admin` document.
    pub fn org_admin() -> Self {
        Self::OrgAdmin
    }

    /// Whether this is the system `org_admin` wildcard.
    pub fn is_org_admin(&self) -> bool {
        matches!(self, Self::OrgAdmin)
    }

    /// Serialize the document to its strict JSON representation.
    pub fn to_json(&self) -> serde_json::Value {
        let mut document = serde_json::Map::new();

        document.insert(
            POLICY_DOCUMENT_FIELD_VERSION.to_owned(),
            serde_json::json!(POLICY_DOCUMENT_VERSION),
        );

        match self {
            Self::Scopes(scopes) => {
                document.insert(
                    POLICY_DOCUMENT_FIELD_TYPE.to_owned(),
                    serde_json::json!(POLICY_DOCUMENT_TYPE_SCOPES),
                );
                document.insert(
                    POLICY_DOCUMENT_FIELD_SCOPES.to_owned(),
                    serde_json::json!(scopes),
                );
            }

            Self::OrgAdmin => {
                document.insert(
                    POLICY_DOCUMENT_FIELD_TYPE.to_owned(),
                    serde_json::json!(POLICY_DOCUMENT_TYPE_ORG_ADMIN),
                );
            }
        }

        serde_json::Value::Object(document)
    }

    /// Parse and strictly validate a stored JSON document.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed JSON, an unsupported version/type, an
    /// unknown field, scopes on `org_admin`, or an invalid scope list.
    pub fn from_json(value: &serde_json::Value) -> Result<Self, PolicyDocumentError> {
        let raw: RawPolicyDocument = serde_json::from_value(value.clone())
            .map_err(|error| PolicyDocumentError::Malformed(error.to_string()))?;

        if raw.version != POLICY_DOCUMENT_VERSION {
            return Err(PolicyDocumentError::UnsupportedVersion(raw.version));
        }

        match raw.kind.as_str() {
            POLICY_DOCUMENT_TYPE_SCOPES => {
                let scopes = raw.scopes.ok_or(PolicyDocumentError::MissingScopes)?;
                Self::scopes(scopes)
            }

            POLICY_DOCUMENT_TYPE_ORG_ADMIN => {
                if raw.scopes.is_some() {
                    return Err(PolicyDocumentError::UnexpectedScopes);
                }

                Ok(Self::OrgAdmin)
            }

            other => Err(PolicyDocumentError::UnknownType(other.to_owned())),
        }
    }
}

/// The wire shape used to validate stored policy documents strictly.
///
/// Field names are fixed by serde attributes; the corresponding public
/// constants in `schema` are used when writing documents.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPolicyDocument {
    #[serde(rename = "version")]
    version: u32,
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "scopes", default)]
    scopes: Option<Vec<Scope>>,
}

/// A policy document failed strict validation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PolicyDocumentError {
    /// The document is not a valid JSON object or contains unknown fields.
    #[error("invalid policy document: {0}")]
    Malformed(String),
    /// The document version is not supported.
    #[error("unsupported policy document version: {0}")]
    UnsupportedVersion(u32),
    /// The document type is not supported.
    #[error("unsupported policy document type: {0}")]
    UnknownType(String),
    /// A `scopes` document did not contain a scope list.
    #[error("scopes policy document is missing scopes")]
    MissingScopes,
    /// An `org_admin` document contained scopes.
    #[error("org_admin policy document must not contain scopes")]
    UnexpectedScopes,
    /// A `scopes` document contained no scopes.
    #[error("scopes policy document must contain at least one scope")]
    EmptyScopes,
    /// A `scopes` document contained the same scope more than once.
    #[error("scopes policy document contains duplicate scope `{0}`")]
    DuplicateScope(Scope),
    /// A `scopes` document contained a principal capability that cannot
    /// be granted to an organization or client.
    #[error("scope `{0}` is not an organization scope")]
    NonOrgScope(Scope),
}

/// The database-backed authorization claims assembled into the request auth
/// context. These never come from access tokens. The global `admin` claim is
/// separate from org-scoped grants: admins bypass per-tenant scope checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrincipalClaims {
    /// Global superuser access when `Some(true)`.
    pub admin: Option<bool>,
}

impl PrincipalClaims {
    /// Whether the principal has global superuser access.
    pub fn is_admin(&self) -> bool {
        self.admin == Some(true)
    }
}

/// A Cherry principal resolved from a verified external identity.
#[derive(Debug, Clone)]
pub struct AuthenticatedPrincipal {
    id: PrincipalId,
    subject: Subject,
    claims: PrincipalClaims,
}

impl AuthenticatedPrincipal {
    /// Build a resolved principal from its persisted parts.
    pub fn new(id: PrincipalId, subject: Subject, claims: PrincipalClaims) -> Self {
        Self {
            id,
            subject,
            claims,
        }
    }

    /// The internal Cherry principal id (also the audit actor id).
    pub fn id(&self) -> PrincipalId {
        self.id
    }

    /// The external identity-provider subject.
    pub fn subject(&self) -> &Subject {
        &self.subject
    }

    /// The typed authorization claims loaded from the database.
    pub fn claims(&self) -> &PrincipalClaims {
        &self.claims
    }

    /// Whether the database grants the global `admin` claim.
    pub fn is_admin(&self) -> bool {
        self.claims.is_admin()
    }
}

/// A principal's effective access to one organization.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrgAccess {
    /// Whether the principal holds the organization's `org_admin` policy.
    pub org_admin: bool,
    /// Effective org scopes (direct grants ∪ policy scopes; all current scopes
    /// for an org admin).
    pub scopes: HashSet<Scope>,
}

impl OrgAccess {
    /// An org administrator: wildcard access within this organization only.
    pub fn admin() -> Self {
        Self {
            org_admin: true,
            scopes: Scope::org_scopes().collect(),
        }
    }

    /// Whether this access grants the org scope (org admins satisfy every org
    /// scope; principal capabilities are never org access).
    pub fn has_scope(&self, scope: Scope) -> bool {
        scope.is_org_scope() && (self.org_admin || self.scopes.contains(&scope))
    }
}

/// An organization the signed-in principal can access, as exposed by
/// `/v1/auth/me`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "An organization accessible to the signed-in user or client.")
)]
pub struct AccessibleOrganization {
    /// The organization id.
    pub organization_id: OrgId,
    /// The organization's display name.
    pub name: String,
    /// Whether the user or client administers this organization.
    pub org_admin: bool,
    /// Effective scopes in this organization.
    pub scopes: Vec<Scope>,
}

/// A Cherry client binding.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(description = "A Cherry client binding."))]
pub struct Client {
    /// Owning organization.
    pub org_id: OrgId,
    /// Cherry client id.
    pub id: ClientId,
    /// User-facing client name (unique per organization).
    pub name: ClientName,
    /// Cherry principal id for the client.
    pub principal_id: PrincipalId,
    /// External identity-provider subject.
    pub subject: Subject,
    /// Scopes granted to the client.
    pub scopes: Vec<Scope>,
    /// Creation time.
    #[serde(with = "crate::utils::time::serde")]
    pub created_at: OffsetDateTime,
    /// Last-update time.
    #[serde(with = "crate::utils::time::serde")]
    pub updated_at: OffsetDateTime,
}

/// A live `cherry.principals` row needed while resolving or seeding a
/// principal.
#[derive(Debug, Clone)]
pub(crate) struct StoredPrincipal {
    pub(crate) id: PrincipalId,
    pub(crate) subject: Subject,
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn only_some_true_grants_admin() {
        assert!(PrincipalClaims { admin: Some(true) }.is_admin());
        assert!(!PrincipalClaims { admin: Some(false) }.is_admin());
        assert!(!PrincipalClaims { admin: None }.is_admin());
        assert!(!PrincipalClaims::default().is_admin());
    }

    #[test]
    fn authenticated_principal_exposes_its_parts() {
        let id = PrincipalId::new();
        let subject = Subject::try_from("subject-1").unwrap();
        let claims = PrincipalClaims { admin: Some(true) };
        let principal = AuthenticatedPrincipal::new(id, subject.clone(), claims.clone());

        assert_eq!(principal.id(), id);
        assert_eq!(principal.subject(), &subject);
        assert_eq!(principal.claims(), &claims);
        assert!(principal.is_admin());
    }

    #[test]
    fn policy_documents_round_trip_and_validate_strictly() {
        let scopes = PolicyDocument::scopes(vec![Scope::ViewsRead, Scope::AppsRead]).unwrap();

        assert_eq!(scopes.to_json()[POLICY_DOCUMENT_FIELD_VERSION], 1);
        assert_eq!(scopes.to_json()["type"], POLICY_DOCUMENT_TYPE_SCOPES);

        assert_eq!(
            PolicyDocument::from_json(&scopes.to_json()).unwrap(),
            scopes
        );

        let admin = PolicyDocument::org_admin();

        assert_eq!(
            PolicyDocument::from_json(&admin.to_json()).unwrap(),
            PolicyDocument::OrgAdmin
        );

        assert!(PolicyDocument::scopes(vec![]).is_err());
        assert!(PolicyDocument::scopes(vec![Scope::AppsRead, Scope::AppsRead]).is_err());

        assert_eq!(
            PolicyDocument::scopes(vec![Scope::OrganizationCreate]),
            Err(PolicyDocumentError::NonOrgScope(Scope::OrganizationCreate))
        );

        assert!(
            PolicyDocument::from_json(&serde_json::json!({
                "version": 2,
                "type": POLICY_DOCUMENT_TYPE_ORG_ADMIN
            }))
            .is_err()
        );

        assert!(
            PolicyDocument::from_json(&serde_json::json!({
                "version": 1,
                "type": POLICY_DOCUMENT_TYPE_ORG_ADMIN,
                "scopes": []
            }))
            .is_err()
        );

        assert!(admin.is_org_admin());
        assert!(!scopes.is_org_admin());
    }

    #[test]
    fn policy_documents_reject_every_non_contract_shape() {
        let malformed_cases = [
            serde_json::json!(null),
            serde_json::json!([]),
            serde_json::json!({ "version": 1, "type": POLICY_DOCUMENT_TYPE_ORG_ADMIN, "extra": true }),
            serde_json::json!({ "version": 1, "type": POLICY_DOCUMENT_TYPE_SCOPES, "scopes": ["not_a_scope"] }),
            serde_json::json!({ "version": 1, "type": POLICY_DOCUMENT_TYPE_SCOPES, "scopes": "views_read" }),
        ];

        for document in malformed_cases {
            assert!(
                matches!(
                    PolicyDocument::from_json(&document),
                    Err(PolicyDocumentError::Malformed(_))
                ),
                "expected malformed for {document}"
            );
        }

        assert_eq!(
            PolicyDocument::from_json(&serde_json::json!({
                "version": 1,
                "type": POLICY_DOCUMENT_TYPE_SCOPES
            })),
            Err(PolicyDocumentError::MissingScopes)
        );

        assert_eq!(
            PolicyDocument::from_json(&serde_json::json!({
                "version": 1,
                "type": POLICY_DOCUMENT_TYPE_SCOPES,
                "scopes": []
            })),
            Err(PolicyDocumentError::EmptyScopes)
        );

        assert_eq!(
            PolicyDocument::from_json(&serde_json::json!({
                "version": 1,
                "type": POLICY_DOCUMENT_TYPE_SCOPES,
                "scopes": ["views_read", "views_read"]
            })),
            Err(PolicyDocumentError::DuplicateScope(Scope::ViewsRead))
        );

        assert_eq!(
            PolicyDocument::from_json(&serde_json::json!({
                "version": 1,
                "type": POLICY_DOCUMENT_TYPE_SCOPES,
                "scopes": [Scope::OrganizationCreate]
            })),
            Err(PolicyDocumentError::NonOrgScope(Scope::OrganizationCreate))
        );

        assert_eq!(
            PolicyDocument::from_json(&serde_json::json!({
                "version": 1,
                "type": "future_policy"
            })),
            Err(PolicyDocumentError::UnknownType("future_policy".to_owned()))
        );

        assert_eq!(
            PolicyDocument::from_json(&serde_json::json!({
                "version": 2,
                "type": POLICY_DOCUMENT_TYPE_SCOPES,
                "scopes": ["views_read"]
            })),
            Err(PolicyDocumentError::UnsupportedVersion(2))
        );
    }

    #[test]
    fn org_admins_satisfy_every_org_scope_but_not_principal_capabilities() {
        let admin = OrgAccess::admin();
        assert!(admin.org_admin);

        let org_scopes: Vec<Scope> = Scope::org_scopes().collect();
        assert_eq!(admin.scopes.len(), org_scopes.len());

        for scope in org_scopes {
            assert!(admin.has_scope(scope));
        }

        assert!(!admin.scopes.contains(&Scope::OrganizationCreate));
        assert!(!admin.has_scope(Scope::OrganizationCreate));
    }
}
