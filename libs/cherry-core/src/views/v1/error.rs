// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views domain errors.

use std::error::Error as StdError;

use crate::apps::AppId;
use crate::databases::Name;
use crate::db::is_fk_violation;
use crate::error::Error;

/// Errors produced by the views domain.
#[derive(Debug, Error)]
pub enum ViewsError {
    /// The view does not exist in the org.
    #[error("view not found")]
    NotFound,

    /// The app the view belongs to does not exist in the org.
    #[error("app not found")]
    AppNotFound(AppId),

    /// The database named by a view-creation request is not registered.
    #[error("database not found")]
    DatabaseNotFound(Name),

    /// The databases domain failed.
    #[error(transparent)]
    Databases(#[from] crate::databases::DatabasesError),

    /// The apps domain failed.
    #[error(transparent)]
    Apps(#[from] crate::apps::AppsError),

    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Error(#[source] Box<dyn StdError + Send + Sync>),
}

impl From<sqlx::Error> for ViewsError {
    fn from(err: sqlx::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<serde_json::Error> for ViewsError {
    fn from(err: serde_json::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<(sqlx::Error, AppId)> for ViewsError {
    fn from((err, app_id): (sqlx::Error, AppId)) -> Self {
        if is_fk_violation(&err) {
            Self::AppNotFound(app_id)
        } else {
            Self::Error(Box::new(err))
        }
    }
}

impl From<crate::db::Error> for ViewsError {
    fn from(err: crate::db::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::pagination::CursorError> for ViewsError {
    fn from(err: crate::pagination::CursorError) -> Self {
        Self::Error(Box::new(err))
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use crate::db::mocks::driver::{no_sqlstate, sqlstate};
    use crate::db::mocks::tx;

    #[test]
    fn every_source_wraps_into_unexpected() {
        assert!(matches!(
            ViewsError::from(no_sqlstate()),
            ViewsError::Error(_)
        ));

        assert!(matches!(ViewsError::from(tx()), ViewsError::Error(_)));

        assert!(matches!(
            ViewsError::from(crate::pagination::CursorError::Malformed),
            ViewsError::Error(_)
        ));

        assert!(matches!(
            ViewsError::from(serde_json::from_str::<serde_json::Value>("{").unwrap_err()),
            ViewsError::Error(_)
        ));
    }

    #[test]
    fn a_foreign_key_failure_names_the_missing_app() {
        let app = AppId::new();

        assert!(matches!(
            ViewsError::from((sqlstate("23503"), app)),
            ViewsError::AppNotFound(id) if id == app
        ));

        assert!(matches!(
            ViewsError::from((no_sqlstate(), app)),
            ViewsError::Error(_)
        ));
    }
}
