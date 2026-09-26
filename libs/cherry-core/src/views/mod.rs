// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views domain: the saved intent-to-layout results.

pub mod v1;

pub use v1::{PromptText, View, ViewId, ViewLayout, ViewLayoutId, ViewsError, ViewsService};
