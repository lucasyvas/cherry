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

/// Build the stateless render engine over the boot-env config (sync). Fails
/// with [`RendererError::Render`] when the engine cannot be built.
pub fn build_cherry(ai: AiConfig, max_attempts: Option<u8>) -> Result<Cherry, RendererError> {
    let mut builder = Cherry::builder().ai(ai);

    if let Some(max_attempts) = max_attempts {
        builder = builder.max_attempts(max_attempts);
    }

    builder.build().map_err(RendererError::Render)
}
