// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views v1: schema, model, error, repository, and service.

pub mod error;
pub mod model;
pub mod repository;
pub mod schema;
pub mod service;

pub use error::ViewsError;
pub use model::{View, ViewLayout};
pub use schema::{PromptText, ViewId, ViewLayoutId};
pub use service::ViewsService;
