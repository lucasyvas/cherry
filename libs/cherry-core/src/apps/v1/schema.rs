// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps schema: the `vw_apps` view's Idens and row struct. An app's catalogue
//! is a required column (`components_id`), so an app is born bound.

use sea_query::Iden;
use time::OffsetDateTime;

use crate::OrgId;
use crate::components::ComponentsId;
use crate::models::ModelId;
use crate::pagination::Keyset;
use crate::utils::string;
use crate::utils::uuid;

string::newtype! {
    /// An app's display name — `apps.name` is `varchar(64)`.
    Name, 64
}

uuid::newtype! {
    /// An app's stable identifier.
    AppId
}

impl Keyset for AppId {
    const KIND: &'static str = "apps.by_id";
}

/// An application within an organization.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct App {
    /// Owning organization.
    pub org_id: OrgId,
    /// The app's stable identifier.
    pub id: AppId,
    /// Display name.
    pub name: Name,
    /// The model the app is bound to, if any.
    pub model_id: Option<ModelId>,
    /// The components catalogue the app is bound to (required).
    pub components_id: ComponentsId,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

/// The `vw_apps` columns, exposed for reuse by external query builders.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Apps {
    #[iden = "vw_apps"]
    Table,
    OrgId,
    Id,
    Name,
    ModelId,
    ComponentsId,
    CreatedAt,
    UpdatedAt,
}

/// The `apps` read columns, in row order.
pub(crate) const APPS_COLUMNS: [Apps; 7] = [
    Apps::OrgId,
    Apps::Id,
    Apps::Name,
    Apps::ModelId,
    Apps::ComponentsId,
    Apps::CreatedAt,
    Apps::UpdatedAt,
];

/// The `apps` insert columns (`model_id` is set later; `created_at` defaults).
pub(crate) const APPS_INSERT_COLUMNS: [Apps; 4] =
    [Apps::OrgId, Apps::Id, Apps::Name, Apps::ComponentsId];
