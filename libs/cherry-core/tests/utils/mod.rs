// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shared integration support: a [`Harness`] owns the app-role pool and the
//! wired v1 services; a [`Session`] bundles the harness's seeded org with a
//! scoped transaction that is never committed. Fixtures on the session build
//! resource chains with auto-generated names, so tests only name an entity when
//! the assertion is about that name.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration harness and fixtures are infallible in practice"
)]
#![allow(
    dead_code,
    reason = "the shared harness is compiled into each integration test binary, which uses a subset"
)]
#![allow(
    unused_imports,
    reason = "the shared utils module is compiled into each test binary, which uses a subset"
)]

mod apps;
mod components;
mod databases;
mod fixtures;
mod harness;
mod models;
mod session;
mod views;

pub use fixtures::{ViewFixture, catalogue_document, surface_layout};
pub use harness::Harness;
pub use session::Session;
