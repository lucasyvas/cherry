// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Authentication identity: maps a verified external subject to a Cherry
//! principal, loads the principal's global claims, and stores org-scoped
//! authorization grants and policies.

#[cfg(feature = "cli")]
pub mod bootstrap;
pub mod v1;

pub use v1::{
    AccessDenied, AccessibleOrganization, AuthError, AuthService, AuthenticatedPrincipal,
    AuthorizationError, CLIENT_POLICY_NAME_PREFIX, Client, ClientId, ClientName,
    MAX_CLIENT_NAME_LEN, MAX_SUBJECT_LEN, ORG_ADMIN_POLICY_NAME, OrgAccess,
    POLICY_DOCUMENT_FIELD_SCOPES, POLICY_DOCUMENT_FIELD_TYPE, POLICY_DOCUMENT_FIELD_VERSION,
    POLICY_DOCUMENT_TYPE_ORG_ADMIN, POLICY_DOCUMENT_TYPE_SCOPES, POLICY_DOCUMENT_VERSION,
    PolicyDocument, PolicyId, PrincipalClaims, PrincipalId, Scope, Subject,
};
