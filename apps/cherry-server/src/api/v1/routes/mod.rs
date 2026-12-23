// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The v1 domain route modules.

pub mod apps;
pub mod auth;
pub mod components;
pub mod databases;
pub mod models;
pub mod organizations;

pub use apps::router as apps;
pub use auth::router as auth;
pub use components::router as components;
pub use databases::router as databases;
pub use models::router as models;
pub use organizations::router as organizations;
