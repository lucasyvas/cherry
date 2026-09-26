// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components models: the public catalogue and version representations,
//! converted from the `vw_components` / `vw_components_versions` row entities
//! (see [`crate::components::v1::schema`]).

use cherry_sdui::Catalogue;
use time::OffsetDateTime;

use crate::components::v1::error::ComponentsError;
use crate::components::v1::schema::{self, ComponentsId, ComponentsVersionId, Name, Version};

/// A components catalogue: its id, name, and timestamps. Its definitions are
/// separate [`ComponentsVersion`] snapshots.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "A components catalogue: a named set of UI component definitions, versioned as snapshots."
    )
)]
pub struct Components {
    /// The catalogue's stable identifier.
    pub id: ComponentsId,
    /// Display name (unique per organization).
    pub name: Name,
    /// When the catalogue was created.
    #[serde(with = "crate::utils::time::serde")]
    pub created_at: OffsetDateTime,
    /// When the catalogue was last updated.
    #[serde(with = "crate::utils::time::serde")]
    pub updated_at: OffsetDateTime,
}

impl Components {
    /// Build a to-be-persisted catalogue with the given stable id.
    pub fn new(id: ComponentsId, name: Name) -> Self {
        let now = OffsetDateTime::now_utc();

        Self {
            id,
            name,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<schema::Components> for Components {
    fn from(components: schema::Components) -> Self {
        Self {
            id: components.id,
            name: components.name,
            created_at: components.created_at,
            updated_at: components.updated_at,
        }
    }
}

/// A components catalogue version: the version id, the catalogue it belongs
/// to, its per-catalogue version number, and the parsed definitions. The
/// catalogue is stored as jsonb but parsed at the boundary, so an invalid
/// catalogue is rejected on the way in.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "One version of a components catalogue: its version number and the catalogue document."
    )
)]
pub struct ComponentsVersion {
    /// The version's stable identifier.
    pub id: ComponentsVersionId,
    /// The catalogue the version belongs to.
    pub components_id: ComponentsId,
    /// The catalogue's per-catalogue version number (1-based, monotonic).
    pub version: Version,
    /// The components catalogue document.
    #[cfg_attr(feature = "openapi", schema(value_type = cherry_sdui::Catalogue))]
    pub catalogue: Catalogue,
    /// When the version was created.
    #[serde(with = "crate::utils::time::serde")]
    pub created_at: OffsetDateTime,
    /// When the version was last updated.
    #[serde(with = "crate::utils::time::serde")]
    pub updated_at: OffsetDateTime,
}

/// A catalogue version about to be inserted: its stable id, the catalogue it
/// belongs to, and the parsed definitions. The per-catalogue number is assigned
/// by the base trigger, so it is absent.
#[derive(Debug, Clone)]
pub struct NewComponentsVersion {
    /// The version's stable identifier.
    pub id: ComponentsVersionId,
    /// The catalogue the version belongs to.
    pub components_id: ComponentsId,
    /// The parsed components definitions.
    pub catalogue: Catalogue,
}

impl NewComponentsVersion {
    /// Parse a catalogue into a to-be-inserted version.
    pub fn new(
        components_id: ComponentsId,
        catalogue: serde_json::Value,
    ) -> Result<Self, ComponentsError> {
        Ok(Self {
            id: ComponentsVersionId::new(),
            components_id,
            catalogue: Catalogue::parse(&catalogue)?,
        })
    }
}

impl TryFrom<schema::ComponentsVersion> for ComponentsVersion {
    type Error = ComponentsError;

    /// Parse a stored row's jsonb catalogue into the typed model. A row that
    /// does not parse is an error.
    fn try_from(version: schema::ComponentsVersion) -> Result<Self, Self::Error> {
        Ok(Self {
            id: version.id,
            components_id: version.components_id,
            version: version.version,
            catalogue: Catalogue::parse(&version.catalogue)?,
            created_at: version.created_at,
            updated_at: version.updated_at,
        })
    }
}
