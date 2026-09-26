// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

use axum::Json;
use axum::Router;
use serde_json::{Value, json};
use tower::Layer;
use tower_http::normalize_path::{NormalizePath, NormalizePathLayer};

use crate::api;
use crate::middleware;
use crate::state::AppState;

pub fn router(state: AppState) -> NormalizePath<Router> {
    let AppState { services } = state;

    let router = Router::new()
        .route("/health", axum::routing::get(health))
        .merge(api::router(services));

    NormalizePathLayer::trim_trailing_slash().layer(middleware::trace(router))
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}
