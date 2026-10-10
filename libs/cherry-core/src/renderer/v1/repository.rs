// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Renderer repository: the render path's pool holder. The renderer models no
//! rows of its own — its repository exists so a render can begin a single
//! shared transaction and hand it to every composed domain service (instead
//! of each opening its own connection).

use sqlx::PgPool;

/// The renderer domain repository.
#[derive(Clone)]
pub struct RendererRepository {
    pool: PgPool,
}

impl RendererRepository {
    /// Connect the repository to the app database.
    pub(crate) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The app database pool (the render path begins its shared transaction
    /// from it).
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}
