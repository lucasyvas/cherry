// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Server result alias over [`crate::error::Error`] (see [`crate::error`]).

/// A [`std::result::Result`] with [`crate::error::Error`].
pub type Result<T> = std::result::Result<T, crate::error::Error>;
