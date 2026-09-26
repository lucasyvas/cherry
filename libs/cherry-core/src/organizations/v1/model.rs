// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations models: the public organization representation.

use time::OffsetDateTime;

use crate::OrgId;
use crate::organizations::v1::schema::{self, Name};

/// An organization's public representation.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "An organization (a tenant) in the instance.")
)]
pub struct Organization {
    /// The organization's stable identifier.
    pub id: OrgId,
    /// Display name.
    pub name: Name,
    /// When the organization was created.
    #[serde(with = "crate::utils::time::serde")]
    pub created_at: OffsetDateTime,
    /// When the organization was last updated.
    #[serde(with = "crate::utils::time::serde")]
    pub updated_at: OffsetDateTime,
}

impl Organization {
    /// Build a to-be-persisted organization.
    pub fn new(id: OrgId, name: Name) -> Self {
        let now = OffsetDateTime::now_utc();

        Self {
            id,
            name,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<schema::Organization> for Organization {
    fn from(organization: schema::Organization) -> Self {
        Self {
            id: organization.id,
            name: organization.name,
            created_at: organization.created_at,
            updated_at: organization.updated_at,
        }
    }
}
