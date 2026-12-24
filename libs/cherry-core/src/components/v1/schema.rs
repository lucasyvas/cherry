// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components schema: the `vw_components` (catalogue) and
//! `vw_components_versions` views' Idens and row structs. A catalogue is a
//! stable, named identity; its definitions are append-only versions.

use sea_query::Iden;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use sqlx::postgres::{PgTypeInfo, PgValueRef};
use sqlx::{Decode, Postgres, Type};
use std::fmt;
use std::num::NonZeroU32;
use time::OffsetDateTime;

use crate::OrgId;
use crate::error::Error;
use crate::pagination::Keyset;
use crate::utils::string;
use crate::utils::uuid;

string::newtype! {
    /// A components catalogue's display name — `components.name` is `varchar(64)`.
    #[cfg_attr(
        feature = "openapi",
        schema(description = "The catalogue's display name (unique per organization, at most 64 characters).")
    )]
    Name, 64
}

uuid::newtype! {
    /// A components catalogue's stable identifier.
    ComponentsId
}

impl Keyset for ComponentsId {
    const KIND: &'static str = "components.by_id";
}

uuid::newtype! {
    /// A components catalogue version's stable identifier.
    ComponentsVersionId
}

impl Keyset for ComponentsVersionId {
    const KIND: &'static str = "components.versions.by_id";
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

/// The `vw_components` columns, exposed for reuse by external query builders.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum ComponentsIden {
    #[iden = "vw_components"]
    Table,
    OrgId,
    Id,
    Name,
    CreatedAt,
    UpdatedAt,
    CreatedBy,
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

/// A catalogue's per-catalogue version number: a positive `u32`. The base
/// trigger numbers versions from 1, so zero is unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(value_type = u32, minimum = 1))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "The catalogue's version number, starting at 1.")
)]
pub struct Version(NonZeroU32);

impl Version {
    /// Wrap a `u32`, rejecting zero.
    pub fn new(value: u32) -> Result<Self, InvalidVersion> {
        NonZeroU32::new(value)
            .map(Self)
            .ok_or(InvalidVersion(i64::from(value)))
    }

    /// The wrapped `u32` (always at least 1).
    pub fn get(self) -> u32 {
        self.0.get()
    }
}

impl TryFrom<u32> for Version {
    type Error = InvalidVersion;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl TryFrom<i64> for Version {
    type Error = InvalidVersion;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        u32::try_from(value)
            .map_err(|_| InvalidVersion(value))
            .and_then(Self::new)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl Serialize for Version {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_u32(self.get())
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = u32::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

impl Type<Postgres> for Version {
    fn type_info() -> PgTypeInfo {
        <i64 as Type<Postgres>>::type_info()
    }
}

impl<'r> Decode<'r, Postgres> for Version {
    fn decode(value: PgValueRef<'r>) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let value = <i64 as Decode<'r, Postgres>>::decode(value)?;
        Self::try_from(value).map_err(Into::into)
    }
}

/// A value was not a valid catalogue version (must be a positive `u32`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("`{0}` is not a valid version")]
pub struct InvalidVersion(i64);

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
    pub version: Version,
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

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn version_displays_its_number() {
        assert_eq!(Version::new(7).unwrap().to_string(), "7");
        assert!(Version::new(0).is_err());
    }

    #[test]
    fn version_conversions_reject_values_outside_the_positive_u32_range() {
        assert_eq!(Version::try_from(-1_i64), Err(InvalidVersion(-1)));
        assert!(serde_json::from_str::<Version>("-1").is_err());
        assert!(serde_json::from_str::<Version>("0").is_err());
    }
}
