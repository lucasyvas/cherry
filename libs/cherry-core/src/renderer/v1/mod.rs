// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Renderer v1: the render service, its repository, and the boot-env engine
//! construction.
//!
//! [`RendererService::prepare_render`] resolves a view's prompt, database,
//! catalogue version, and app model once; [`RendererService::run_render`] then
//! runs the engine and returns the winning query. [`RendererService::materialize`]
//! runs a stored layout's query fresh against the catalogue version it was
//! pinned to; the layout is never stored.

pub mod error;
pub mod repository;
pub mod service;

pub use error::RendererError;
pub use repository::RendererRepository;
pub use service::{Materialized, RenderJob, RendererService};

use cherry_render::{AiConfig, Cherry};

/// Build the stateless render engine over the optional boot-env provider
/// default and retry budget (sync). No provider or database connection is made
/// here; a render without a tenant model or boot default fails at render time.
pub fn build_cherry(ai: Option<AiConfig>, max_attempts: Option<u8>) -> Cherry {
    let mut builder = Cherry::builder();

    if let Some(ai) = ai {
        builder = builder.ai(ai);
    }

    if let Some(max_attempts) = max_attempts {
        builder = builder.max_attempts(max_attempts);
    }

    builder.build()
}
