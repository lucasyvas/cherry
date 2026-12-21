// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views models: the public saved-view representation, converted from the
//! `vw_views`/`vw_view_layouts` row entities (see
//! [`crate::views::v1::schema`]).

use cherry_a2ui::SurfaceLayout;
use time::OffsetDateTime;

use crate::apps::AppId;
use crate::components::{ComponentsId, ComponentsVersionId};
use crate::databases::DatabaseId;
use crate::views::v1::schema::{self, PromptText, ViewId, ViewLayoutId};

/// A saved view: its id, app, inherited components catalogue, intent prompt,
/// database, and creation time. The layout is a separate [`ViewLayout`]
/// artifact.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "A saved view: the intent prompt and database it is generated against, within an app."
    )
)]
pub struct View {
    /// The view's stable identifier.
    pub id: ViewId,
    /// The app the view belongs to.
    pub app_id: AppId,
    /// The components catalogue the view inherits from its app.
    pub components_id: ComponentsId,
    /// The intent prompt the view is generated from.
    pub prompt: PromptText,
    /// The database the view's query runs against.
    pub database_id: DatabaseId,
    /// When the view was created.
    #[serde(with = "crate::utils::time::serde")]
    pub created_at: OffsetDateTime,
    /// When the view was last updated.
    #[serde(with = "crate::utils::time::serde")]
    pub updated_at: OffsetDateTime,
}

impl View {
    /// Build a to-be-persisted view: a fresh id for an intent, owned by an app,
    /// inheriting the app's components catalogue, rendered against a database.
    pub fn new(
        app_id: AppId,
        components_id: ComponentsId,
        prompt: PromptText,
        database_id: DatabaseId,
    ) -> Self {
        let now = OffsetDateTime::now_utc();

        Self {
            id: ViewId::new(),
            app_id,
            components_id,
            prompt,
            database_id,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<schema::View> for View {
    fn from(view: schema::View) -> Self {
        Self {
            id: view.id,
            app_id: view.app_id,
            components_id: view.components_id,
            prompt: view.prompt,
            database_id: view.database_id,
            created_at: view.created_at,
            updated_at: view.updated_at,
        }
    }
}

/// A view's compiled layout: the validated A2UI surface layout and the winning
/// data query, paired with the catalogue version they were generated against.
/// A view may hold one per pinned version.
#[derive(Debug, Clone)]
pub struct ViewLayout {
    /// The layout's stable identifier.
    pub id: ViewLayoutId,
    /// The view the layout belongs to.
    pub view_id: ViewId,
    /// The layout's components catalogue (== the view's).
    pub components_id: ComponentsId,
    /// The pinned components version's id.
    pub components_version_id: ComponentsVersionId,
    /// The winning read-only query.
    pub query: String,
    /// The validated A2UI surface layout.
    pub layout: SurfaceLayout,
    /// When the layout was first written.
    pub created_at: OffsetDateTime,
    /// When the layout was last updated.
    pub updated_at: OffsetDateTime,
}

impl ViewLayout {
    /// Build a to-be-persisted layout for a view and components version.
    pub fn new(
        view_id: ViewId,
        components_id: ComponentsId,
        components_version_id: ComponentsVersionId,
        query: String,
        layout: SurfaceLayout,
    ) -> Self {
        let now = OffsetDateTime::now_utc();

        Self {
            id: ViewLayoutId::new(),
            view_id,
            components_id,
            components_version_id,
            query,
            layout,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<schema::ViewLayout> for ViewLayout {
    fn from(layout: schema::ViewLayout) -> Self {
        Self {
            id: layout.id,
            view_id: layout.view_id,
            components_id: layout.components_id,
            components_version_id: layout.components_version_id,
            query: layout.query,
            layout: layout.layout.0,
            created_at: layout.created_at,
            updated_at: layout.updated_at,
        }
    }
}
