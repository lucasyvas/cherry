// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps v1: schema, model, error, repository, and service.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::AppsError;
pub use model::App;
pub use schema::{AppId, Name};
pub use service::AppsService;
