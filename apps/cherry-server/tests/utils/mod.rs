// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shared e2e support: [`Harness`] owns the app-role pool, the real router, and
//! the orgs it has minted; [`Session`] is a [`Client`] scoped to one fresh org,
//! with the subdomain endpoints as properties. Teardown tombstones the tracked
//! orgs on drop.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "e2e harness and fixtures are infallible in practice"
)]
#![allow(
    dead_code,
    reason = "the shared harness is compiled into each test binary, which uses a subset"
)]
#![allow(
    unused_imports,
    reason = "the shared utils module is compiled into each test binary, which uses a subset"
)]

mod client;
mod fixtures;
mod harness;
mod purge;

pub mod auth;

pub use auth::{TestPrincipal, Zitadel};
pub use client::{Client, RequestBuilder, Response};

pub use fixtures::{
    app, catalogue, catalogue_document, database, model, reachable_database, surface_layout, view,
};

pub use harness::{Harness, HarnessPrincipal, Session};
