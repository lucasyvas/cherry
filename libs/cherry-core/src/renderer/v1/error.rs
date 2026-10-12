// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Renderer domain errors.

use std::error::Error as StdError;

use crate::apps::AppId;
use crate::components::{ComponentsId, Version};
use crate::error::Error;

/// Errors produced by the renderer domain.
#[derive(Debug, Error)]
pub enum RendererError {
    /// The view does not exist for the app (raced between the request and the
    /// background task, or removed in between).
    #[error("view not found")]
    ViewNotFound,

    /// The view's app does not exist (a foreign-key integrity failure).
    #[error("app not found")]
    AppNotFound(AppId),

    /// A requested components version does not exist for the view's catalogue.
    #[error("components version not found")]
    VersionNotFound(Version),

    /// A request supplied a query parameter the stored query does not bind.
    #[error("unknown query parameter")]
    UnknownParam {
        /// The unknown parameter name.
        param: String,
    },

    /// The app's bound catalogue has no versions: an internal invariant breach
    /// (the last-version delete guard prevents it). Kept because `latest_version`
    /// is an `Option`; surfaces as a `500`, not a client error.
    #[error("the catalogue has no versions")]
    CatalogueEmpty(ComponentsId),

    /// The render engine failed (provider / model), or a stored query could
    /// not be run or parsed against its pinned catalogue.
    #[error("render failed")]
    Render(#[from] cherry_render::Error),

    /// The apps domain failed.
    #[error(transparent)]
    Apps(#[from] crate::apps::AppsError),

    /// The components domain failed.
    #[error(transparent)]
    Components(#[from] crate::components::ComponentsError),

    /// The databases domain failed.
    #[error(transparent)]
    Databases(#[from] crate::databases::DatabasesError),

    /// The models domain failed.
    #[error(transparent)]
    Models(#[from] crate::models::ModelsError),

    /// The views domain failed.
    #[error(transparent)]
    Views(#[from] crate::views::ViewsError),

    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Error(#[source] Box<dyn StdError + Send + Sync>),
}

impl From<crate::db::Error> for RendererError {
    fn from(err: crate::db::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

#[cfg(test)]
mod tests {
    use super::RendererError;
    use crate::db::mocks::tx;

    #[test]
    fn a_transaction_failure_wraps_into_unexpected() {
        assert!(matches!(RendererError::from(tx()), RendererError::Error(_)));
    }
}
