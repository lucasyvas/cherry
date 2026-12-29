// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations domain errors.

use std::error::Error as StdError;

use crate::db::{is_restrict_violation, is_unique_violation};
use crate::error::Error;

/// Errors produced by the organizations domain.
#[derive(Debug, Error)]
pub enum OrganizationsError {
    /// The organization does not exist.
    #[error("organization not found")]
    NotFound,

    /// The organization already exists.
    #[error("organization already exists")]
    AlreadyExists,

    /// The organization still has live dependents.
    #[error("organization still has live dependents")]
    HasDependents,

    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Error(#[source] Box<dyn StdError + Send + Sync>),
}

impl From<sqlx::Error> for OrganizationsError {
    fn from(err: sqlx::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl OrganizationsError {
    /// Map a driver error from inserting an organization: an id collision
    /// becomes `AlreadyExists`.
    pub(crate) fn from_insert(err: sqlx::Error) -> Self {
        if is_unique_violation(&err) {
            Self::AlreadyExists
        } else {
            Self::Error(Box::new(err))
        }
    }

    pub(crate) fn from_delete(err: sqlx::Error) -> Self {
        if is_restrict_violation(&err) {
            Self::HasDependents
        } else {
            Self::Error(Box::new(err))
        }
    }
}

impl From<crate::auth::AuthError> for OrganizationsError {
    fn from(err: crate::auth::AuthError) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::db::Error> for OrganizationsError {
    fn from(err: crate::db::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::pagination::CursorError> for OrganizationsError {
    fn from(err: crate::pagination::CursorError) -> Self {
        Self::Error(Box::new(err))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::mocks::driver::{no_sqlstate, sqlstate};
    use crate::db::mocks::tx;

    #[test]
    fn every_source_wraps_into_unexpected() {
        assert!(matches!(
            OrganizationsError::from(no_sqlstate()),
            OrganizationsError::Error(_)
        ));
        assert!(matches!(
            OrganizationsError::from(tx()),
            OrganizationsError::Error(_)
        ));
        assert!(matches!(
            OrganizationsError::from(crate::pagination::CursorError::Malformed),
            OrganizationsError::Error(_)
        ));
    }

    #[test]
    fn insert_maps_a_unique_collision_to_already_exists() {
        assert!(matches!(
            OrganizationsError::from_insert(sqlstate("23505")),
            OrganizationsError::AlreadyExists
        ));
        assert!(matches!(
            OrganizationsError::from_insert(no_sqlstate()),
            OrganizationsError::Error(_)
        ));
    }

    #[test]
    fn delete_maps_a_restrict_to_has_dependents() {
        assert!(matches!(
            OrganizationsError::from_delete(sqlstate("23001")),
            OrganizationsError::HasDependents
        ));
        assert!(matches!(
            OrganizationsError::from_delete(no_sqlstate()),
            OrganizationsError::Error(_)
        ));
    }
}
