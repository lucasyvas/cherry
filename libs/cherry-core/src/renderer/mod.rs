// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Renderer domain: the view-id-driven render orchestration. The renderer
//! carries a repository (a pool holder — no rows of its own to model), the
//! service, and the error.

pub mod v1;

pub use v1::{
    Materialized, RenderJob, RendererError, RendererRepository, RendererService, build_cherry,
};
