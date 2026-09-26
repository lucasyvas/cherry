// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components schema: the `vw_components` (catalogue) and
//! `vw_components_versions` views' Idens and row structs. A catalogue is a
//! stable, named identity; its definitions are append-only versions.

use sea_query::Iden;
use serde_json::Value;
use time::OffsetDateTime;

use crate::OrgId;
use crate::utils::string;
use crate::utils::uuid;

string::newtype! {
    /// A components catalogue's display name — `components.name` is `varchar(64)`.
    Name, 64
}

uuid::newtype! {
    /// A components catalogue's stable identifier.
    ComponentsId
}

uuid::newtype! {
    /// A components catalogue version's stable identifier.
    ComponentsVersionId
}

/// A components catalogue row: the stable, named identity. Its definitions are
/// immutable [`ComponentsVersion`] snapshots.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Components {
    /// Owning organization.
    pub org_id: OrgId,
    /// The catalogue's stable identifier.
    pub id: ComponentsId,
    /// Display name (unique per org).
    pub name: Name,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

#[derive(Iden)]
pub(crate) enum ComponentsIden {
    #[iden = "vw_components"]
    Table,
    OrgId,
    Id,
    Name,
    CreatedAt,
    UpdatedAt,
}

/// The `components` read columns, in row order.
pub(crate) const COMPONENTS_COLUMNS: [ComponentsIden; 5] = [
    ComponentsIden::OrgId,
    ComponentsIden::Id,
    ComponentsIden::Name,
    ComponentsIden::CreatedAt,
    ComponentsIden::UpdatedAt,
];

/// The `components` insert columns (`created_at` defaults).
pub(crate) const COMPONENTS_INSERT_COLUMNS: [ComponentsIden; 3] = [
    ComponentsIden::OrgId,
    ComponentsIden::Id,
    ComponentsIden::Name,
];

/// A components catalogue version row: an immutable snapshot of the catalogue's
/// definitions, numbered per catalogue.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ComponentsVersion {
    /// Owning organization.
    pub org_id: OrgId,
    /// The version's stable identifier.
    pub id: ComponentsVersionId,
    /// The catalogue the version belongs to.
    pub components_id: ComponentsId,
    /// The catalogue's per-catalogue version number (1-based, monotonic).
    pub version: i32,
    /// The components definitions: a `<slug>: <definition object>` map.
    pub catalogue: Value,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

#[derive(Iden)]
pub(crate) enum ComponentsVersions {
    #[iden = "vw_components_versions"]
    Table,
    OrgId,
    Id,
    ComponentsId,
    Version,
    Catalogue,
    CreatedAt,
    UpdatedAt,
}

/// The `components_versions` read columns, in row order.
pub(crate) const COMPONENTS_VERSIONS_COLUMNS: [ComponentsVersions; 7] = [
    ComponentsVersions::OrgId,
    ComponentsVersions::Id,
    ComponentsVersions::ComponentsId,
    ComponentsVersions::Version,
    ComponentsVersions::Catalogue,
    ComponentsVersions::CreatedAt,
    ComponentsVersions::UpdatedAt,
];

/// The `components_versions` insert columns (`version` is assigned by the base
/// trigger; `created_at` defaults).
pub(crate) const COMPONENTS_VERSIONS_INSERT_COLUMNS: [ComponentsVersions; 4] = [
    ComponentsVersions::OrgId,
    ComponentsVersions::Id,
    ComponentsVersions::ComponentsId,
    ComponentsVersions::Catalogue,
];
