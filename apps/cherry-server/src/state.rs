// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shared application state: the built v1 domain services (each held by
//! `Arc`), cloned into every handler.

use cherry_core::V1Services;
use std::sync::Arc;

use crate::api::v1::auth::AuthState;

/// Shared application state, cloned into every handler.
#[derive(Clone)]
pub struct AppState {
    /// The v1 domain services (built in `main` from bootstrap args + pool).
    pub services: V1Services,
    /// The bearer-token verifier and DB-backed principal/auth service.
    pub auth: Arc<AuthState>,
}
