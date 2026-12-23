// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth domain errors.

use std::error::Error as StdError;
use thiserror::Error;

use crate::utils::string::NonEmptyStringError;

/// Errors produced by the auth domain.
#[derive(Debug, Error)]
pub enum AuthError {
    /// An unexpected database, transaction, or stored-scope failure.
    #[error("an unexpected authentication error occurred")]
    Unexpected(#[source] Box<dyn StdError + Send + Sync>),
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
