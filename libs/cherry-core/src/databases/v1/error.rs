// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases domain errors.

use std::error::Error as StdError;

use crate::databases::DatabaseId;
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

    /// The database's schema or dialect would change after a view has a
    /// rendered layout.
    #[error("database schema or dialect cannot change after a view has been rendered")]
    HasRenderedViews(DatabaseId),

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::mocks::driver::{no_sqlstate, sqlstate};
    use crate::db::mocks::tx;

    #[test]
    fn every_source_wraps_into_unexpected() {
        assert!(matches!(
            DatabasesError::from(no_sqlstate()),
            DatabasesError::Error(_)
        ));
        assert!(matches!(
            DatabasesError::from(tx()),
            DatabasesError::Error(_)
        ));
        assert!(matches!(
            DatabasesError::from(crate::secrets::SecretsError::from(no_sqlstate())),
            DatabasesError::Error(_)
        ));
        assert!(matches!(
            DatabasesError::from(crate::pagination::CursorError::Malformed),
            DatabasesError::Error(_)
        ));
    }

    #[test]
    fn write_maps_a_unique_collision_to_name_conflict() {
        assert!(matches!(
            DatabasesError::from_write(sqlstate("23505")),
            DatabasesError::NameConflict
        ));
        assert!(matches!(
            DatabasesError::from_write(no_sqlstate()),
            DatabasesError::Error(_)
        ));
    }

    #[test]
    fn delete_maps_a_restrict_to_has_views() {
        assert!(matches!(
            DatabasesError::from_delete(sqlstate("23001")),
            DatabasesError::HasViews
        ));
        assert!(matches!(
            DatabasesError::from_delete(no_sqlstate()),
            DatabasesError::Error(_)
        ));
    }
}
