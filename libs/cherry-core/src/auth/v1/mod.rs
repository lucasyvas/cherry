// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth v1: schema, model, error, repository, and service.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::AuthError;
pub use model::{AuthenticatedPrincipal, PrincipalClaims};
pub use schema::{MAX_SUBJECT_LEN, PolicyId, PrincipalId, Scope, Subject};
pub use service::AuthService;
