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
