// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations v1: schema, model, error, repository, and service.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::OrganizationsError;
pub use model::Organization;
pub use schema::Name;
pub use service::OrganizationsService;
