// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth models: typed claims and the resolved authenticated principal.

use crate::auth::v1::schema::{PrincipalId, Subject};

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

/// A live `cherry.principals` row needed while resolving or seeding a
/// principal.
#[derive(Debug, Clone)]
pub(crate) struct StoredPrincipal {
    pub(crate) id: ::uuid::Uuid,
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
}
