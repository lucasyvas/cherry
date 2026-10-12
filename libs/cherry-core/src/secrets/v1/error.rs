// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets domain errors.

use std::error::Error as StdError;

use crate::error::Error;

/// Errors produced by the secrets domain.
#[derive(Debug, Error)]
pub enum SecretsError {
    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Error(#[source] Box<dyn StdError + Send + Sync>),
}

impl From<sqlx::Error> for SecretsError {
    fn from(err: sqlx::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

impl From<crate::db::Error> for SecretsError {
    fn from(err: crate::db::Error) -> Self {
        Self::Error(Box::new(err))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::mocks::driver::no_sqlstate;
    use crate::db::mocks::tx;

    #[test]
    fn every_source_wraps_into_unexpected() {
        assert!(matches!(
            SecretsError::from(no_sqlstate()),
            SecretsError::Error(_)
        ));
        assert!(matches!(SecretsError::from(tx()), SecretsError::Error(_)));
    }
}
