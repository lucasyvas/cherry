// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(feature = "openapi")]
mod docs;

pub mod v1;

use axum::Router;
use cherry_core::V1Services;

pub fn router(services: V1Services) -> Router {
    let router = Router::<V1Services>::new()
        .merge(v1::router())
        .with_state(services);

    #[cfg(feature = "openapi")]
    let router = router.merge(docs::router());

    router
}
