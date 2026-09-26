// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models models: the public model representation, converted from the
//! `vw_models` view's row entities (see [`crate::models::v1::schema`]). The
//! api key never leaves the secrets store — the model references it by secret
//! id, and nothing here is ever serialized.

use time::OffsetDateTime;

use crate::OrgId;
use crate::models::v1::schema::{self, ModelId, ModelName, OpenAiUrl};
use crate::secrets::SecretId;

/// A model's representation: the org-scoped AI provider binding. The api key
/// secret id is internal and never serialized over the API.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "An AI model binding: the provider and endpoint used to generate layouts. The API key is stored separately and is never returned."
    )
)]
pub struct Model {
    /// Owning organization.
    pub org_id: OrgId,
    /// The model's stable identifier.
    pub id: ModelId,
    /// The provider model identifier.
    pub model: ModelName,
    /// The OpenAI-compatible endpoint base URL.
    pub open_ai_url: OpenAiUrl,
    /// The secret holding the encrypted api key. Internal — never serialized.
    #[serde(skip)]
    pub open_ai_key: SecretId,
    /// When the AI model was created.
    #[serde(with = "crate::utils::time::serde")]
    pub created_at: OffsetDateTime,
    /// When the AI model was last updated.
    #[serde(with = "crate::utils::time::serde")]
    pub updated_at: OffsetDateTime,
}

impl Model {
    /// Build a to-be-persisted model binding: a fresh id, the provider fields,
    /// and the secret the api key is encrypted under.
    pub fn new(
        org_id: OrgId,
        model: ModelName,
        open_ai_url: OpenAiUrl,
        open_ai_key: SecretId,
    ) -> Self {
        let now = OffsetDateTime::now_utc();

        Self {
            org_id,
            id: ModelId::new(),
            model,
            open_ai_url,
            open_ai_key,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<schema::Model> for Model {
    fn from(model: schema::Model) -> Self {
        Self {
            org_id: model.org_id,
            id: model.id,
            model: model.model,
            open_ai_url: model.open_ai_url,
            open_ai_key: model.open_ai_key,
            created_at: model.created_at,
            updated_at: model.updated_at,
        }
    }
}
