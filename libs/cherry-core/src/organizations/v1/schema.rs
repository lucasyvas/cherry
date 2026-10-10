// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations schema: the `vw_organizations` view's Idens and row struct.

use sea_query::Iden;
use time::OffsetDateTime;

use crate::OrgId;
use crate::utils::string;

string::newtype! {
    /// An organization's display name — `organizations.name` is `varchar(64)`.
    #[cfg_attr(
        feature = "openapi",
        schema(description = "The organization's display name (at most 64 characters).")
    )]
    Name, 64
}

/// An organization (a tenant) within the instance.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Organization {
    /// The organization's stable identifier.
    pub id: OrgId,
    /// Display name.
    pub name: Name,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

/// The `vw_organizations` columns, for reuse by callers outside the repository
/// (e.g. test teardown) that build their own queries.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Organizations {
    #[iden = "vw_organizations"]
    Table,
    Id,
    Name,
    CreatedAt,
    UpdatedAt,
}

/// The `organizations` read columns, in row order.
pub(crate) const ORGANIZATIONS_COLUMNS: [Organizations; 4] = [
    Organizations::Id,
    Organizations::Name,
    Organizations::CreatedAt,
    Organizations::UpdatedAt,
];

/// The `organizations` insert columns.
pub(crate) const ORGANIZATIONS_INSERT_COLUMNS: [Organizations; 2] =
    [Organizations::Id, Organizations::Name];
