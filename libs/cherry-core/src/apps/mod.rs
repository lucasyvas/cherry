// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps domain: an org's applications, identified by their id (v7).

pub mod v1;

pub use v1::{App, AppId, AppsError, AppsService, Name};
