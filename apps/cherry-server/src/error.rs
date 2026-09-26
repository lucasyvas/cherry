// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Server error aliases and `anyhow` re-exports (bitcloak-style). The server
//! maps its expected domain failures per route; anything else propagates as
//! [`Error`] and surfaces as a logged 500 via
//! [`crate::api::v1::responses::HandlerError`]. This module is the **only**
//! place the server references `anyhow` — callers import the re-exports.

/// `anyhow`'s context-extension trait, re-exported for ergonomics.
pub use anyhow::Context;

/// The server's error type.
pub type Error = anyhow::Error;
