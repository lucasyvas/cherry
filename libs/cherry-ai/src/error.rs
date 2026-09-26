// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The facade's error type.

use thiserror::Error;

/// Errors produced by cherry-ai. The `E` parameter is the caller's output
/// parser error, preserved so a failed generation reports the exact schema
/// violation.
#[derive(Debug, Error)]
pub enum Error<E> {
    /// The underlying provider or transport failed.
    #[error("ai provider error: {0}")]
    Provider(String),

    /// A tool could not be built or run.
    #[error("tool error: {0}")]
    Tool(String),

    /// The model never produced output satisfying the requested schema.
    #[error("the model did not produce schema-conformant output after {attempts} attempt(s)")]
    NoOutput {
        /// How many attempts were made.
        attempts: u32,
        /// The last parse failure.
        #[source]
        source: E,
    },
}
