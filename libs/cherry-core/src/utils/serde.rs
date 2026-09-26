// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The generated `time_format` module (serialize/deserialize + `option`) and
//! the `time::serde` facade re-exporting it. [`crate::utils::time::serde`] is
//! the public `#[serde(with = ...)]` module.
#![allow(missing_docs, reason = "macro-generated time_format items")]

use ::time::format_description::well_known::{Iso8601, iso8601};
use ::time::serde::format_description as format_time_description;

const ISO8601_CONFIG: iso8601::EncodedConfig = iso8601::Config::DEFAULT
    .set_year_is_six_digits(false)
    .encode();

const ISO8601_FORMAT: Iso8601<ISO8601_CONFIG> = Iso8601::<ISO8601_CONFIG>;

format_time_description!(time_format, OffsetDateTime, ISO8601_FORMAT);

/// Timestamp (de)serialization for API models.
pub mod time {
    /// The `#[serde(with = ...)]` module for
    /// [`OffsetDateTime`](time::OffsetDateTime) fields.
    pub mod serde {
        pub use super::super::time_format::*;

        /// For `Option<OffsetDateTime>` fields.
        pub mod option {
            pub use super::super::super::time_format::option::*;
        }
    }
}
