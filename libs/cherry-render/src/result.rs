// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Library result alias.

use crate::error::Error;

/// A [`Result`](std::result::Result) carrying this library's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
