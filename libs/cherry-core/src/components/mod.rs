// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components domain: an org's consumer-defined UI catalogues, each a stable,
//! named identity with an append-only chain of versions.

pub mod v1;

pub use cherry_sdui::Catalogue;

pub use v1::{
    Components, ComponentsError, ComponentsId, ComponentsService, ComponentsVersion,
    ComponentsVersionId, InvalidVersion, Name, Version,
};
