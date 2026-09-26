// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

pub mod v1;

use axum::Router;
use cherry_core::V1Services;
use tower_http::cors::CorsLayer;

pub fn router(services: V1Services) -> Router {
    Router::<V1Services>::new()
        .merge(v1::router())
        .layer(CorsLayer::permissive())
        .with_state(services)
}
