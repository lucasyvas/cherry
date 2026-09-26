// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shared utilities.
//!
//! The `time` module re-exports a `time`-crate `serde::format_description`
//! implementation for [`OffsetDateTime`](::time::OffsetDateTime) — RFC 3339 with
//! a four-digit year — used as `#[serde(with = "crate::utils::time::serde")]`.
//! The nested module keeps bare `time::...` paths resolving to the external
//! `time` crate, not to this module.
//!
//! [`string`] and [`uuid`] hold the validated newtype families: per-column
//! string types (`Name`, `Schema`, ...) and per-entity id types (`AppId`,
//! `ModelId`, ...).

mod serde;

pub mod string;
pub mod uuid;

pub use serde::time;
