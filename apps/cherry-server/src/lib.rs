// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! cherry-server: the intent-to-SDUI HTTP app.
//!
//! The library exposes the composition (`router`, [`state::AppState`], and the
//! server settings) so the `cherry-server` binary and its integration tests
//! share one build; the binary is a thin CLI and composition root over it.

mod api;
mod app;
#[cfg(feature = "openapi")]
mod docs;
mod extractors;
mod middleware;

pub mod error;
pub mod result;
pub mod settings;
pub mod state;

pub use app::router;
