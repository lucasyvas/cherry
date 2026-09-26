// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models v1: schema, model, error, repository, and service.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::ModelsError;
pub use model::Model;
pub use schema::{ModelId, ModelName, OpenAiUrl};
pub use service::ModelsService;
