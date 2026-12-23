// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Authentication identity: maps a verified external subject to a Cherry
//! principal, loads the principal's global claims, and stores org-scoped
//! authorization grants and policies.

#[cfg(feature = "cli")]
pub mod bootstrap;
pub mod v1;

pub use v1::{
    AuthError, AuthService, AuthenticatedPrincipal, MAX_SUBJECT_LEN, PolicyId, PrincipalClaims,
    PrincipalId, Scope, Subject,
};
