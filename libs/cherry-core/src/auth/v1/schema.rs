// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth schema: typed identifiers, scopes, and Idens for `principals`,
//! `principal_claims`, `principal_grants`, and policies.

use sea_query::Iden;
use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

use crate::utils::{string, uuid};

uuid::newtype! {
    /// A Cherry principal's stable identifier.
    PrincipalId
}

uuid::newtype! {
    /// An authorization policy's stable identifier.
    PolicyId
}

/// The maximum length of `cherry.principals.subject`, in characters.
pub const MAX_SUBJECT_LEN: usize = 255;

string::newtype! {
    /// An external identity-provider subject. Construction enforces the
    /// non-empty and length bounds once, so downstream code receives a valid
    /// subject without re-validating it.
    Subject, MAX_SUBJECT_LEN, non_empty
}

/// A granular capability granted to a principal within an organization.
///
/// Scopes are stored in `principal_grants`, and bundled in policies; effective
/// access for an organization is the union of direct grants and assigned live
/// policies. The global admin claim bypasses scope checks and therefore never
/// needs per-tenant grants.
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
}

impl Scope {
    /// Every scope defined by this version of Cherry.
    pub const ALL: [Scope; 10] = [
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
    ];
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

/// The live `vw_policies` columns used by auth and teardown.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Policies {
    #[iden = "vw_policies"]
    Table,
    OrgId,
    Id,
    Name,
    IsDefault,
}

/// The `policy_scopes` columns used by auth.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum PolicyScopes {
    #[iden = "vw_policy_scopes"]
    Table,
    OrgId,
    PolicyId,
    Scope,
}

/// The `principal_policies` columns used by auth.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum PrincipalPolicies {
    #[iden = "vw_principal_policies"]
    Table,
    PrincipalId,
    PolicyId,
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
    fn scope_strings_round_trip_and_reject_unknown_values() {
        for scope in Scope::ALL {
            let encoded = scope.to_string();
            assert_eq!(encoded.parse::<Scope>().unwrap(), scope);
        }

        assert_eq!(Scope::ViewsRead.to_string(), "views_read");
        assert!("not_a_scope".parse::<Scope>().is_err());
    }
}
