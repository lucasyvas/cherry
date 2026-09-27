// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases domain errors.

use std::error::Error as StdError;

use crate::db::{is_restrict_violation, is_unique_violation};
use crate::error::Error;

/// Errors produced by the databases domain.
#[derive(Debug, Error)]
pub enum DatabasesError {
    /// The named or identified database is not registered for the org.
    #[error("database not found")]
    NotFound,

    /// The org already has a database with that name.
    #[error("a database with that name already exists")]
    NameConflict,

    /// The database is still referenced by live views.
    #[error("database still referenced by live views")]
    HasViews,

    /// The requested dialect is not a supported form (the value is carried as
    /// context, not interpolated into the message).
    #[error("invalid dialect")]
    InvalidDialect(String),

    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Error(#[source] Box<dyn StdError + Send + Sync>),
}

impl DatabasesError {
    /// Map a driver error from writing a database definition: a unique-name
    /// collision becomes `NameConflict`.
    pub(crate) fn from_write(err: sqlx::Error) -> Self {
        if is_unique_violation(&err) {
            Self::NameConflict
        } else {
            Self::Error(Box::new(err))
        }
    }

    /// Map a driver error from soft-deleting a database: the live-views guard
    /// becomes `HasViews`.
    pub(crate) fn from_delete(err: sqlx::Error) -> Self {
        if is_restrict_violation(&err) {
            Self::HasViews
        } else {
            Self::Error(Box::new(err))
        }
    }
}

impl From<sqlx::Error> for DatabasesError {
    fn from(err: sqlx::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::db::Error> for DatabasesError {
    fn from(err: crate::db::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::secrets::SecretsError> for DatabasesError {
    fn from(err: crate::secrets::SecretsError) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::pagination::CursorError> for DatabasesError {
    fn from(err: crate::pagination::CursorError) -> Self {
        Self::Error(Box::new(err))
    }
}
