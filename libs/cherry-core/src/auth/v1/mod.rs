// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth v1: schema, model, error, repository, and service.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::{AccessDenied, AuthError, AuthorizationError};

pub use model::{
    AccessibleOrganization, AuthenticatedPrincipal, Client, OrgAccess, PolicyDocument,
    PrincipalClaims,
};

pub use schema::{
    CLIENT_POLICY_NAME_PREFIX, ClientId, ClientName, MAX_CLIENT_NAME_LEN, MAX_SUBJECT_LEN,
    ORG_ADMIN_POLICY_NAME, POLICY_DOCUMENT_FIELD_SCOPES, POLICY_DOCUMENT_FIELD_TYPE,
    POLICY_DOCUMENT_FIELD_VERSION, POLICY_DOCUMENT_TYPE_ORG_ADMIN, POLICY_DOCUMENT_TYPE_SCOPES,
    POLICY_DOCUMENT_VERSION, PolicyId, PrincipalId, Scope, Subject,
};

pub use service::AuthService;
