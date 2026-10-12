// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps domain errors.

use std::error::Error as StdError;

use crate::apps::AppId;
use crate::components::ComponentsId;
use crate::db::{is_fk_violation, is_restrict_violation};
use crate::error::Error;
use crate::models::ModelId;

/// Errors produced by the apps domain.
#[derive(Debug, Error)]
pub enum AppsError {
    /// The app does not exist in the org.
    #[error("app not found")]
    AppNotFound(AppId),

    /// The components catalogue the app was to be bound to does not exist.
    #[error("components not found")]
    ComponentsNotFound(ComponentsId),

    /// The model the app was to be bound to does not exist.
    #[error("model not found")]
    ModelNotFound(ModelId),

    /// The app still owns live views.
    #[error("app still owns live views")]
    HasViews,

    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Error(#[source] Box<dyn StdError + Send + Sync>),
}

impl From<sqlx::Error> for AppsError {
    fn from(err: sqlx::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<(sqlx::Error, ComponentsId)> for AppsError {
    fn from((err, components_id): (sqlx::Error, ComponentsId)) -> Self {
        if is_fk_violation(&err) {
            Self::ComponentsNotFound(components_id)
        } else {
            Self::Error(Box::new(err))
        }
    }
}

impl From<(sqlx::Error, ModelId)> for AppsError {
    fn from((err, model_id): (sqlx::Error, ModelId)) -> Self {
        if is_fk_violation(&err) {
            Self::ModelNotFound(model_id)
        } else {
            Self::Error(Box::new(err))
        }
    }
}

impl AppsError {
    /// Map a driver error from soft-deleting an app: the live-views guard
    /// becomes `HasViews`.
    pub(crate) fn from_delete(err: sqlx::Error) -> Self {
        if is_restrict_violation(&err) {
            Self::HasViews
        } else {
            Self::Error(Box::new(err))
        }
    }
}

impl From<crate::db::Error> for AppsError {
    fn from(err: crate::db::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::components::ComponentsError> for AppsError {
    fn from(err: crate::components::ComponentsError) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::pagination::CursorError> for AppsError {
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
            AppsError::from(no_sqlstate()),
            AppsError::Error(_)
        ));
        assert!(matches!(AppsError::from(tx()), AppsError::Error(_)));
        assert!(matches!(
            AppsError::from(crate::components::ComponentsError::from(no_sqlstate())),
            AppsError::Error(_)
        ));
        assert!(matches!(
            AppsError::from(crate::pagination::CursorError::Malformed),
            AppsError::Error(_)
        ));
    }

    #[test]
    fn foreign_key_failures_name_the_missing_row() {
        let components = ComponentsId::new();
        assert!(matches!(
            AppsError::from((sqlstate("23503"), components)),
            AppsError::ComponentsNotFound(id) if id == components
        ));
        assert!(matches!(
            AppsError::from((no_sqlstate(), components)),
            AppsError::Error(_)
        ));

        let model = ModelId::new();
        assert!(matches!(
            AppsError::from((sqlstate("23503"), model)),
            AppsError::ModelNotFound(id) if id == model
        ));
        assert!(matches!(
            AppsError::from((no_sqlstate(), model)),
            AppsError::Error(_)
        ));
    }

    #[test]
    fn the_live_views_guard_maps_to_has_views() {
        assert!(matches!(
            AppsError::from_delete(sqlstate("23001")),
            AppsError::HasViews
        ));
        assert!(matches!(
            AppsError::from_delete(no_sqlstate()),
            AppsError::Error(_)
        ));
    }
}
