// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets v1: schema, model, repository, service, and error.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::SecretsError;
pub use model::{Secret, SecretValue};
pub use schema::{Name, SecretId};
pub use service::SecretsService;
