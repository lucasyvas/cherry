// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! SDK error type.

pub use thiserror::Error;

/// An error parsing a catalogue or a layout tree.
#[derive(Debug, Error)]
pub enum Error {
    /// The input was not valid JSON.
    #[error(transparent)]
    Json(#[from] serde_json::Error),

    /// The catalogue or tree did not satisfy the SDUI schema.
    #[error(transparent)]
    Sdui(#[from] cherry_sdui::Error),
}
