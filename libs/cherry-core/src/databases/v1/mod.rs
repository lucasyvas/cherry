// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases v1: schema, model, error, repository, and service.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::DatabasesError;
pub use model::{Connection, Database};
pub use schema::{ConnectionUrl, DatabaseId, Name, Schema};
pub use service::DatabasesService;
