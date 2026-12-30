// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth domain errors.

use std::error::Error as StdError;
use thiserror::Error;

use crate::OrgId;
use crate::auth::v1::model::PolicyDocumentError;
use crate::auth::v1::schema::Scope;
use crate::utils::string::NonEmptyStringError;

/// Errors produced by the auth domain.
#[derive(Debug, Error)]
pub enum AuthError {
    /// A client creation conflicted with a live name or external subject.
    #[error("a client with that name or subject already exists")]
    Conflict,

    /// A client creation request supplied an empty or duplicate scope set.
    #[error("invalid scopes")]
    InvalidScopes,

    /// A stored client's managed policy is not a valid `scopes` document.
    #[error("the stored client policy is invalid")]
    InvalidClientPolicy,

    /// An unexpected database, transaction, or stored-scope failure.
    #[error("an unexpected authentication error occurred")]
    Unexpected(#[source] Box<dyn StdError + Send + Sync>),
}

/// A denied organization authorization check: the caller lacks one or more
/// required scopes for the target organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessDenied {
    /// The organization the check targeted.
    pub org_id: OrgId,
    /// The sorted, deduplicated scopes that were required.
    pub required_scopes: Vec<Scope>,
    /// The sorted effective scopes the caller holds in the organization.
    pub current_scopes: Vec<Scope>,
}

/// Errors produced by [`crate::auth::AuthService::authorize`].
#[derive(Debug, Error)]
pub enum AuthorizationError {
    /// The caller does not hold all required scopes in the organization.
    #[error("required scopes are missing for the organization")]
    Denied(AccessDenied),

    /// An unexpected database or access-evaluation failure.
    #[error(transparent)]
    Unexpected(#[from] AuthError),
}

impl From<PolicyDocumentError> for AuthError {
    fn from(err: PolicyDocumentError) -> Self {
        Self::Unexpected(Box::new(err))
    }
}

impl From<sqlx::Error> for AuthError {
    fn from(err: sqlx::Error) -> Self {
        Self::Unexpected(Box::new(err))
    }
}

impl From<crate::db::Error> for AuthError {
    fn from(err: crate::db::Error) -> Self {
        Self::Unexpected(Box::new(err))
    }
}

impl From<NonEmptyStringError> for AuthError {
    fn from(err: NonEmptyStringError) -> Self {
        Self::Unexpected(Box::new(err))
    }
}

impl From<strum::ParseError> for AuthError {
    fn from(err: strum::ParseError) -> Self {
        Self::Unexpected(Box::new(err))
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn converts_every_source_and_renders_a_stable_message() {
        let errors = [
            AuthError::from(sqlx::Error::RowNotFound),
            AuthError::from(crate::db::Error::from(sqlx::Error::RowNotFound)),
            AuthError::from(NonEmptyStringError::Empty {
                property: "Subject",
            }),
            AuthError::from("bad".parse::<crate::auth::Scope>().unwrap_err()),
        ];

        for error in errors {
            assert_eq!(
                error.to_string(),
                "an unexpected authentication error occurred"
            );

            assert!(std::error::Error::source(&error).is_some());
        }
    }
}
