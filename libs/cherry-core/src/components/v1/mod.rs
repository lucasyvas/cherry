// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components v1: schema, model, error, repository, and service.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::ComponentsError;
pub use model::{Components, ComponentsVersion};
pub use schema::{ComponentsId, ComponentsVersionId, InvalidVersion, Name, Version};
pub use service::ComponentsService;
