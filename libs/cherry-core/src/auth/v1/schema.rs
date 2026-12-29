// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth schema: typed identifiers, scopes, capabilities, and Idens for
//! `principals`, `principal_claims`, `principal_grants`, `principal_scopes`,
//! policies, and clients.

use sea_query::Iden;
use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};
use time::OffsetDateTime;

use crate::OrgId;
use crate::utils::{string, uuid};

uuid::newtype! {
    /// A Cherry principal's stable identifier.
    PrincipalId
}

uuid::newtype! {
    /// An authorization policy's stable identifier.
    PolicyId
}

uuid::newtype! {
    /// A client binding's stable identifier (Cherry's own client id).
    ClientId
}

/// The maximum length of `cherry.principals.subject`, in characters.
pub const MAX_SUBJECT_LEN: usize = 255;

/// The maximum length of `cherry.clients.name`, in characters.
pub const MAX_CLIENT_NAME_LEN: usize = 64;

/// The reserved name of an organization's system-managed `org_admin` policy.
pub const ORG_ADMIN_POLICY_NAME: &str = "org_admin";

/// The only policy document version understood by this build.
pub const POLICY_DOCUMENT_VERSION: u32 = 1;

/// The policy document JSON field holding its version.
pub const POLICY_DOCUMENT_FIELD_VERSION: &str = "version";

/// The policy document JSON field holding its tagged type.
pub const POLICY_DOCUMENT_FIELD_TYPE: &str = "type";

/// The policy document JSON field holding a `scopes` list.
pub const POLICY_DOCUMENT_FIELD_SCOPES: &str = "scopes";

/// The policy document `type` for an explicit list of org scopes.
pub const POLICY_DOCUMENT_TYPE_SCOPES: &str = "scopes";

/// The policy document `type` for full access within the owning organization.
pub const POLICY_DOCUMENT_TYPE_ORG_ADMIN: &str = "org_admin";

/// The name prefix of a client's managed scopes policy.
pub const CLIENT_POLICY_NAME_PREFIX: &str = "client:";

string::newtype! {
    /// An external identity-provider subject. Construction enforces the
    /// non-empty and length bounds once, so downstream code receives a valid
    /// subject without re-validating it.
    Subject, MAX_SUBJECT_LEN, non_empty
}

string::newtype! {
    /// A user-facing client binding name — `clients.name` is `varchar(64)`.
    #[cfg_attr(
        feature = "openapi",
        schema(description = "The client's display name (at most 64 characters).")
    )]
    ClientName, MAX_CLIENT_NAME_LEN, non_empty
}

/// A capability understood by Cherry.
///
/// Organization scopes are stored in `principal_grants` and bundled in policy
/// documents; effective access for an organization is the union of direct
/// grants and assigned live policies. Principal-level capabilities, currently
/// only `organization_create`, have no organization context and are stored in
/// `principal_scopes`; they are never org grants or policy scopes, though they
/// may be selected for a client. The global admin claim bypasses scope checks
/// and therefore never needs per-tenant grants.
#[derive(
    Debug,
    Clone,
    Copy,
    Display,
    EnumString,
    Deserialize,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
    Serialize,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum Scope {
    /// Read an organization's database definitions.
    DatabasesRead,
    /// Create, update, or delete an organization's database definitions.
    DatabasesWrite,
    /// Read an organization's AI model bindings.
    ModelsRead,
    /// Create, update, or delete an organization's AI model bindings.
    ModelsWrite,
    /// Read an organization's components catalogues and versions.
    ComponentsRead,
    /// Create, update, or delete an organization's components catalogues and versions.
    ComponentsWrite,
    /// Read an organization's apps.
    AppsRead,
    /// Create, update, or delete an organization's apps.
    AppsWrite,
    /// Read an organization's views and layouts.
    ViewsRead,
    /// Create, update, render, or delete an organization's views.
    ViewsWrite,
    /// Create organizations without holding the global admin claim.
    OrganizationCreate,
}

impl Scope {
    /// Every capability defined by this version of Cherry, in stable order.
    pub const ALL: [Scope; 11] = [
        Scope::DatabasesRead,
        Scope::DatabasesWrite,
        Scope::ModelsRead,
        Scope::ModelsWrite,
        Scope::ComponentsRead,
        Scope::ComponentsWrite,
        Scope::AppsRead,
        Scope::AppsWrite,
        Scope::ViewsRead,
        Scope::ViewsWrite,
        Scope::OrganizationCreate,
    ];

    /// Every organization-scoped capability, derived from [`Self::ALL`].
    pub fn org_scopes() -> impl Iterator<Item = Scope> {
        Self::ALL.into_iter().filter(|scope| scope.is_org_scope())
    }

    /// Whether this capability is scoped to an organization and may therefore
    /// appear in org grants and policy documents.
    pub fn is_org_scope(self) -> bool {
        !matches!(self, Self::OrganizationCreate)
    }

    /// Whether this capability is tied to a principal rather than an
    /// organization and may therefore appear in `principal_scopes`.
    pub fn is_principal_scope(self) -> bool {
        matches!(self, Self::OrganizationCreate)
    }

    /// The scopes a client credential may be granted: every capability defined
    /// by this version of Cherry. Callers select the client's scopes; there are
    /// no implicit client grants.
    pub fn client_assignable() -> &'static [Scope] {
        &Self::ALL
    }

    /// The UI description of the scope.
    pub fn description(self) -> &'static str {
        match self {
            Scope::DatabasesRead => "Read database definitions.",
            Scope::DatabasesWrite => "Create, update, or delete database definitions.",
            Scope::ModelsRead => "Read AI model bindings.",
            Scope::ModelsWrite => "Create, update, or delete AI model bindings.",
            Scope::ComponentsRead => "Read components catalogues and versions.",
            Scope::ComponentsWrite => {
                "Create, update, or delete components catalogues and versions."
            }
            Scope::AppsRead => "Read apps.",
            Scope::AppsWrite => "Create, update, or delete apps.",
            Scope::ViewsRead => "Read views and layouts.",
            Scope::ViewsWrite => "Create, update, render, or delete views.",
            Scope::OrganizationCreate => "Create organizations.",
        }
    }
}

/// The live `vw_principals` columns used by auth.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Principals {
    #[iden = "vw_principals"]
    Table,
    Id,
    Subject,
}

/// The `vw_principal_claims` columns used by auth.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum PrincipalClaims {
    #[iden = "vw_principal_claims"]
    Table,
    PrincipalId,
    Admin,
}

/// The `vw_principal_grants` columns used by auth.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum PrincipalGrants {
    #[iden = "vw_principal_grants"]
    Table,
    PrincipalId,
    OrgId,
    Scope,
}

/// The `vw_principal_scopes` columns used by auth.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum PrincipalScopes {
    #[iden = "vw_principal_scopes"]
    Table,
    PrincipalId,
    Scope,
}

/// The live `vw_policies` columns used by auth and teardown.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Policies {
    #[iden = "vw_policies"]
    Table,
    OrgId,
    Id,
    Name,
    Document,
    CreatedAt,
    UpdatedAt,
}

/// The `vw_principal_policies` columns used by auth.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum PrincipalPolicies {
    #[iden = "vw_principal_policies"]
    Table,
    PrincipalId,
    PolicyId,
}

/// The live `vw_clients` columns used by auth and teardown.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Clients {
    #[iden = "vw_clients"]
    Table,
    OrgId,
    Id,
    Name,
    PrincipalId,
    PolicyId,
    CreatedAt,
    UpdatedAt,
}

/// The joined live-client row: owning org, Cherry client id, name, principal
/// id, external subject, optional managed policy document, and timestamps.
#[derive(Debug, sqlx::FromRow)]
pub(crate) struct ClientRow {
    pub(crate) org_id: OrgId,
    pub(crate) id: ClientId,
    pub(crate) name: ClientName,
    pub(crate) principal_id: PrincipalId,
    pub(crate) subject: Subject,
    pub(crate) document: Option<serde_json::Value>,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) updated_at: OffsetDateTime,
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    use crate::utils::string::NonEmptyStringError;

    #[test]
    fn subject_rejects_empty_and_overlong_values() {
        assert!(matches!(
            Subject::try_from(""),
            Err(NonEmptyStringError::Empty {
                property: "Subject"
            })
        ));

        assert!(Subject::try_from("a".repeat(MAX_SUBJECT_LEN)).is_ok());

        assert!(matches!(
            Subject::try_from("a".repeat(MAX_SUBJECT_LEN + 1)),
            Err(NonEmptyStringError::TooLong(_))
        ));
    }

    #[test]
    fn policy_document_type_constants_are_stable() {
        assert_eq!(POLICY_DOCUMENT_TYPE_SCOPES, "scopes");
        assert_eq!(POLICY_DOCUMENT_TYPE_ORG_ADMIN, "org_admin");
    }

    #[test]
    fn scope_strings_round_trip_and_reject_unknown_values() {
        for scope in Scope::ALL {
            let encoded = scope.to_string();
            assert_eq!(encoded.parse::<Scope>().unwrap(), scope);
        }

        assert_eq!(Scope::ViewsRead.to_string(), "views_read");
        assert_eq!(Scope::OrganizationCreate.to_string(), "organization_create");
        assert!("not_a_scope".parse::<Scope>().is_err());
        assert_eq!(Scope::client_assignable(), &Scope::ALL);

        for scope in Scope::ALL {
            assert!(!scope.description().is_empty());
        }

        for scope in Scope::org_scopes() {
            assert!(scope.is_org_scope());
            assert!(!scope.is_principal_scope());
        }

        assert_eq!(Scope::org_scopes().count() + 1, Scope::ALL.len());
        assert!(!Scope::OrganizationCreate.is_org_scope());
        assert!(Scope::OrganizationCreate.is_principal_scope());
    }

    #[test]
    fn client_names_are_bounded_and_non_empty() {
        assert!(ClientName::try_from("").is_err());
        assert!(ClientName::try_from("a".repeat(MAX_CLIENT_NAME_LEN)).is_ok());
        assert!(ClientName::try_from("a".repeat(MAX_CLIENT_NAME_LEN + 1)).is_err());
    }
}
