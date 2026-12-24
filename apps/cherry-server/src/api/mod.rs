// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Versioned HTTP API composition.
//!
//! Each API version owns its router, response envelopes, extractors, and
//! authentication; `/api/docs` stays unversioned and public.

#[cfg(feature = "openapi")]
mod docs;

pub mod v1;

use axum::Router;
use cherry_core::V1Services;
use std::sync::Arc;

use crate::api::v1::auth::AuthState;

/// Build the API router. The v1 router owns its bearer-auth layer; `/api/docs`
/// stays public.
pub fn router(services: V1Services, auth: Arc<AuthState>) -> Router {
    let router = Router::<V1Services>::new()
        .merge(v1::router(auth))
        .with_state(services);

    #[cfg(feature = "openapi")]
    let router = router.merge(docs::router());

    router
}
