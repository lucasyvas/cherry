// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models domain errors.

use std::error::Error as StdError;

use crate::db::is_restrict_violation;
use crate::error::Error;

/// Errors produced by the models domain.
#[derive(Debug, Error)]
pub enum ModelsError {
    /// The model does not exist in the org.
    #[error("model not found")]
    NotFound,

    /// The model's api key secret is missing or unreadable.
    #[error("model has no api key")]
    ApiKeyMissing,

    /// The model is still bound to a live app.
    #[error("model still bound to a live app")]
    Bound,

    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Error(#[source] Box<dyn StdError + Send + Sync>),
}

impl ModelsError {
    /// Map a driver error from soft-deleting a model: the live-app guard
    /// becomes `Bound`.
    pub(crate) fn from_delete(err: sqlx::Error) -> Self {
        if is_restrict_violation(&err) {
            Self::Bound
        } else {
            Self::Error(Box::new(err))
        }
    }
}

impl From<sqlx::Error> for ModelsError {
    fn from(err: sqlx::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::db::Error> for ModelsError {
    fn from(err: crate::db::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::secrets::SecretsError> for ModelsError {
    fn from(err: crate::secrets::SecretsError) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::pagination::CursorError> for ModelsError {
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
            ModelsError::from(no_sqlstate()),
            ModelsError::Error(_)
        ));
        assert!(matches!(ModelsError::from(tx()), ModelsError::Error(_)));
        assert!(matches!(
            ModelsError::from(crate::secrets::SecretsError::from(no_sqlstate())),
            ModelsError::Error(_)
        ));
        assert!(matches!(
            ModelsError::from(crate::pagination::CursorError::Malformed),
            ModelsError::Error(_)
        ));
    }

    #[test]
    fn the_live_app_guard_maps_to_bound() {
        assert!(matches!(
            ModelsError::from_delete(sqlstate("23001")),
            ModelsError::Bound
        ));
        assert!(matches!(
            ModelsError::from_delete(no_sqlstate()),
            ModelsError::Error(_)
        ));
    }
}
