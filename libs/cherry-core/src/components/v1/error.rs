// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components domain errors.

use std::error::Error as StdError;

use crate::db::{is_fk_violation, is_restrict_violation, is_unique_violation};
use crate::error::Error;

/// Errors produced by the components domain.
#[derive(Debug, Error)]
pub enum ComponentsError {
    /// The catalogue does not exist.
    #[error("components not found")]
    NotFound,

    /// The catalogue version does not exist.
    #[error("components version not found")]
    VersionNotFound,

    /// A catalogue with that name already exists in the org.
    #[error("a components catalogue with that name already exists")]
    NameConflict,

    /// The catalogue is still bound to a live app.
    #[error("components is bound to a live app")]
    Bound,

    /// The version is still pinned by a live view layout.
    #[error("components version is pinned by a live view")]
    VersionPinned,

    /// The catalogue's last live version cannot be deleted (a catalogue must
    /// keep at least one version).
    #[error("a catalogue must keep at least one version")]
    LastVersion,

    /// The catalogue is malformed (the underlying SDUI error is carried as the
    /// source, not interpolated into the message).
    #[error("invalid components catalogue")]
    InvalidCatalogue(#[from] cherry_sdui::Error),

    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Error(#[source] Box<dyn StdError + Send + Sync>),
}

impl From<sqlx::Error> for ComponentsError {
    fn from(err: sqlx::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<serde_json::Error> for ComponentsError {
    fn from(err: serde_json::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::db::Error> for ComponentsError {
    fn from(err: crate::db::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::pagination::CursorError> for ComponentsError {
    fn from(err: crate::pagination::CursorError) -> Self {
        Self::Error(Box::new(err))
    }
}

impl ComponentsError {
    /// Map a driver error from writing a catalogue (insert or rename): a
    /// unique-name collision becomes `NameConflict`.
    pub(crate) fn from_components_insert(err: sqlx::Error) -> Self {
        if is_unique_violation(&err) {
            Self::NameConflict
        } else {
            Self::Error(Box::new(err))
        }
    }

    /// Map a driver error from inserting a version: a missing catalogue (FK)
    /// becomes `NotFound`.
    pub(crate) fn from_version_insert(err: sqlx::Error) -> Self {
        if is_fk_violation(&err) {
            Self::NotFound
        } else {
            Self::Error(Box::new(err))
        }
    }

    /// Map a driver error from soft-deleting a catalogue: the live-app guard
    /// becomes `Bound`.
    pub(crate) fn from_delete(err: sqlx::Error) -> Self {
        if is_restrict_violation(&err) {
            Self::Bound
        } else {
            Self::Error(Box::new(err))
        }
    }

    /// Map a driver error from soft-deleting a version: the pinned-layout guard
    /// becomes `VersionPinned`.
    pub(crate) fn from_version_delete(err: sqlx::Error) -> Self {
        if is_restrict_violation(&err) {
            Self::VersionPinned
        } else {
            Self::Error(Box::new(err))
        }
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
            ComponentsError::from(no_sqlstate()),
            ComponentsError::Error(_)
        ));
        assert!(matches!(
            ComponentsError::from(serde_json::from_str::<serde_json::Value>("{").unwrap_err()),
            ComponentsError::Error(_)
        ));
        assert!(matches!(
            ComponentsError::from(tx()),
            ComponentsError::Error(_)
        ));
        assert!(matches!(
            ComponentsError::from(crate::pagination::CursorError::Malformed),
            ComponentsError::Error(_)
        ));
    }

    #[test]
    fn insert_guards_map_their_sqlstates() {
        assert!(matches!(
            ComponentsError::from_components_insert(sqlstate("23505")),
            ComponentsError::NameConflict
        ));
        assert!(matches!(
            ComponentsError::from_components_insert(no_sqlstate()),
            ComponentsError::Error(_)
        ));
        assert!(matches!(
            ComponentsError::from_version_insert(sqlstate("23503")),
            ComponentsError::NotFound
        ));
        assert!(matches!(
            ComponentsError::from_version_insert(no_sqlstate()),
            ComponentsError::Error(_)
        ));
    }

    #[test]
    fn delete_guards_map_their_sqlstates() {
        assert!(matches!(
            ComponentsError::from_delete(sqlstate("23001")),
            ComponentsError::Bound
        ));
        assert!(matches!(
            ComponentsError::from_delete(no_sqlstate()),
            ComponentsError::Error(_)
        ));
        assert!(matches!(
            ComponentsError::from_version_delete(sqlstate("23001")),
            ComponentsError::VersionPinned
        ));
        assert!(matches!(
            ComponentsError::from_version_delete(no_sqlstate()),
            ComponentsError::Error(_)
        ));
    }
}
