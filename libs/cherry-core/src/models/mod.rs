// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models domain: org-scoped AI provider bindings, referenced by apps via
//! `apps.model_id`. The api key is encrypted in the secrets store.

pub mod v1;

pub use v1::{Model, ModelId, ModelName, ModelsError, ModelsService, OpenAiUrl};
