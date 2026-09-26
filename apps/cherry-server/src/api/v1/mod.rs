// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

mod extractors;
mod routes;

pub mod responses;

use axum::Router;
use cherry_core::V1Services;

pub fn router() -> Router<V1Services> {
    Router::new().nest(
        "/v1",
        Router::new()
            .merge(routes::apps())
            .merge(routes::databases())
            .merge(routes::components())
            .merge(routes::models())
            .merge(routes::organizations()),
    )
}
