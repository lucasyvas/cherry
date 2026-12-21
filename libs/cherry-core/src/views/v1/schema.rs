// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views schema: the `vw_views` and `vw_view_layouts` views' Idens and row
//! structs. A view is an app-owned intent (`app_id`, `prompt`, `database_id`)
//! that inherits its app's components catalogue; its compiled artifacts are
//! `view_layouts` rows, one per pinned catalogue version.

use sea_query::Iden;
use time::OffsetDateTime;

use cherry_a2ui::SurfaceLayout;

use crate::OrgId;
use crate::apps::AppId;
use crate::components::{ComponentsId, ComponentsVersionId};
use crate::databases::DatabaseId;
use crate::pagination::Keyset;
use crate::utils::string;
use crate::utils::uuid;

string::newtype! {
    /// A view's intent prompt — `views.prompt` is `varchar(16384)`.
    #[cfg_attr(
        feature = "openapi",
        schema(description = "The intent prompt the view is generated from (at most 16384 characters).")
    )]
    PromptText, 16384
}

uuid::newtype! {
    /// A view's stable identifier.
    ViewId
}

impl Keyset for ViewId {
    const KIND: &'static str = "views.by_id";
}

uuid::newtype! {
    /// A view layout's stable identifier.
    ViewLayoutId
}

/// A saved view row: the app it belongs to, the components catalogue it
/// inherits, the intent prompt it was rendered from, and the database its query
/// runs against. A rendered view is one with at least one [`ViewLayout`]. The
/// representation lives in [`crate::views::v1::model`].
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct View {
    /// Owning organization.
    pub org_id: OrgId,
    /// The view's stable identifier.
    pub id: ViewId,
    /// The app the view belongs to.
    pub app_id: AppId,
    /// The components catalogue the view inherits from its app.
    pub components_id: ComponentsId,
    /// The intent prompt the view was rendered from.
    pub prompt: PromptText,
    /// The database the view's query runs against.
    pub database_id: DatabaseId,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

/// The `vw_views` columns, exposed for reuse by external query builders.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Views {
    #[iden = "vw_views"]
    Table,
    OrgId,
    Id,
    AppId,
    ComponentsId,
    Prompt,
    DatabaseId,
    CreatedAt,
    UpdatedAt,
}

/// The `views` read columns, in row order.
pub(crate) const VIEWS_COLUMNS: [Views; 8] = [
    Views::OrgId,
    Views::Id,
    Views::AppId,
    Views::ComponentsId,
    Views::Prompt,
    Views::DatabaseId,
    Views::CreatedAt,
    Views::UpdatedAt,
];

/// The `views` insert columns (`created_at` defaults).
pub(crate) const VIEWS_INSERT_COLUMNS: [Views; 6] = [
    Views::OrgId,
    Views::Id,
    Views::AppId,
    Views::ComponentsId,
    Views::Prompt,
    Views::DatabaseId,
];

/// A view's compiled layout: the winning read-only query paired with the
/// components catalogue version it was generated and validated against. There
/// is one per `(view, components version)`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ViewLayout {
    /// Owning organization.
    pub org_id: OrgId,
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
    /// The validated A2UI surface layout (component graph and static defaults).
    pub layout: sqlx::types::Json<SurfaceLayout>,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

#[derive(Iden)]
pub(crate) enum ViewLayouts {
    #[iden = "vw_view_layouts"]
    Table,
    OrgId,
    Id,
    ViewId,
    ComponentsId,
    ComponentsVersionId,
    Query,
    Layout,
    CreatedAt,
    UpdatedAt,
}

/// The `view_layouts` read columns, in row order.
pub(crate) const VIEW_LAYOUTS_COLUMNS: [ViewLayouts; 9] = [
    ViewLayouts::OrgId,
    ViewLayouts::Id,
    ViewLayouts::ViewId,
    ViewLayouts::ComponentsId,
    ViewLayouts::ComponentsVersionId,
    ViewLayouts::Query,
    ViewLayouts::Layout,
    ViewLayouts::CreatedAt,
    ViewLayouts::UpdatedAt,
];

/// The `view_layouts` insert columns (`created_at` defaults).
pub(crate) const VIEW_LAYOUTS_INSERT_COLUMNS: [ViewLayouts; 7] = [
    ViewLayouts::OrgId,
    ViewLayouts::Id,
    ViewLayouts::ViewId,
    ViewLayouts::ComponentsId,
    ViewLayouts::ComponentsVersionId,
    ViewLayouts::Query,
    ViewLayouts::Layout,
];
