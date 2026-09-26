// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps models: the public app representation, converted from the `apps`
//! view's row entity (see [`crate::apps::v1::schema`]).

use time::OffsetDateTime;

use crate::OrgId;
use crate::apps::v1::schema::{self, AppId, Name};
use crate::components::ComponentsId;
use crate::models::ModelId;

/// An app's public representation, converted from its row entity.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "An app: a named consumer of a components catalogue, optionally bound to an AI model."
    )
)]
pub struct App {
    /// Owning organization.
    pub org_id: OrgId,
    /// The app's stable identifier.
    pub id: AppId,
    /// Display name.
    pub name: Name,
    /// The model the app is bound to, if any.
    pub model_id: Option<ModelId>,
    /// The components catalogue the app is bound to.
    pub components_id: ComponentsId,
    /// When the app was created.
    #[serde(with = "crate::utils::time::serde")]
    pub created_at: OffsetDateTime,
    /// When the app was last updated.
    #[serde(with = "crate::utils::time::serde")]
    pub updated_at: OffsetDateTime,
}

impl App {
    /// Build a to-be-persisted app: an app is born bound to a catalogue.
    pub fn new(org_id: OrgId, id: AppId, name: Name, components_id: ComponentsId) -> Self {
        let now = OffsetDateTime::now_utc();

        Self {
            org_id,
            id,
            name,
            model_id: None,
            components_id,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<schema::App> for App {
    fn from(app: schema::App) -> Self {
        Self {
            org_id: app.org_id,
            id: app.id,
            name: app.name,
            model_id: app.model_id,
            components_id: app.components_id,
            created_at: app.created_at,
            updated_at: app.updated_at,
        }
    }
}
