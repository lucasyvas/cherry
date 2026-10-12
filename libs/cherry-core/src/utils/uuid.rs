// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! A uuid v7: the schema's `cherry.is_uuid_v7` CHECK on every id column. The
//! `uuid` crate has no distinct v7 type, so the version is enforced here, and
//! `newtype!` wraps [`UuidV7`] into semantic per-entity id types.

use crate::error::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sqlx::postgres::{PgTypeInfo, PgValueRef};
use sqlx::{Decode, Postgres, Type};
use std::fmt;
use std::ops::Deref;
use std::str::FromStr;
use uuid::Uuid;

/// A uuid v7 (RFC 4122 version 7, variant 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UuidV7(Uuid);

impl UuidV7 {
    /// A fresh uuid v7.
    pub fn now() -> Self {
        Self(Uuid::now_v7())
    }

    /// The wrapped [`Uuid`].
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }

    /// Unwrap into the inner [`Uuid`].
    pub fn into_inner(self) -> Uuid {
        self.0
    }
}

impl TryFrom<Uuid> for UuidV7 {
    type Error = NotUuidV7;

    fn try_from(uuid: Uuid) -> std::result::Result<Self, Self::Error> {
        if is_uuid_v7(uuid) {
            Ok(Self(uuid))
        } else {
            Err(NotUuidV7(uuid.to_string()))
        }
    }
}

impl FromStr for UuidV7 {
    type Err = NotUuidV7;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let uuid = Uuid::parse_str(value).map_err(|_| NotUuidV7(value.to_string()))?;
        Self::try_from(uuid)
    }
}

impl Deref for UuidV7 {
    type Target = Uuid;

    fn deref(&self) -> &Uuid {
        &self.0
    }
}

impl fmt::Display for UuidV7 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.to_string())
    }
}

impl PartialEq<Uuid> for UuidV7 {
    fn eq(&self, other: &Uuid) -> bool {
        self.0 == *other
    }
}

impl Serialize for UuidV7 {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for UuidV7 {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::from_str(&value).map_err(serde::de::Error::custom)
    }
}

impl Type<Postgres> for UuidV7 {
    fn type_info() -> PgTypeInfo {
        <Uuid as Type<Postgres>>::type_info()
    }
}

impl<'r> Decode<'r, Postgres> for UuidV7 {
    fn decode(
        value: PgValueRef<'r>,
    ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let value = <Uuid as Decode<'r, Postgres>>::decode(value)?;
        Self::try_from(value).map_err(Into::into)
    }
}

/// A value was expected to be a uuid v7.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("`{0}` is not a uuid v7")]
pub struct NotUuidV7(String);

/// A named id newtype wrapping [`UuidV7`]: one semantic type per id column
/// (e.g. `AppId`, `ComponentsId`), so ids of different entities cannot be
/// mixed and every id is v7 by construction.
macro_rules! newtype {
    ($(#[$attr:meta])* $name:ident) => {
        $(#[$attr])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        #[cfg_attr(feature = "openapi", schema(value_type = String, format = "uuid"))]
        pub struct $name(crate::utils::uuid::UuidV7);

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl $name {
            /// A fresh id of this kind (v7).
            pub fn new() -> Self {
                Self(crate::utils::uuid::UuidV7::now())
            }

            /// The wrapped [`::uuid::Uuid`].
            pub fn as_uuid(&self) -> ::uuid::Uuid {
                self.0.as_uuid()
            }

            /// Unwrap into the wrapped [`UuidV7`](crate::utils::uuid::UuidV7).
            pub fn into_inner(self) -> crate::utils::uuid::UuidV7 {
                self.0
            }
        }

        impl From<crate::utils::uuid::UuidV7> for $name {
            fn from(uuid: crate::utils::uuid::UuidV7) -> Self {
                Self(uuid)
            }
        }

        impl std::convert::TryFrom<::uuid::Uuid> for $name {
            type Error = crate::utils::uuid::NotUuidV7;

            fn try_from(uuid: ::uuid::Uuid) -> std::result::Result<Self, Self::Error> {
                Ok(Self(crate::utils::uuid::UuidV7::try_from(uuid)?))
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::utils::uuid::NotUuidV7;

            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                Ok(Self(crate::utils::uuid::UuidV7::from_str(value)?))
            }
        }

        impl std::convert::TryFrom<&str> for $name {
            type Error = crate::utils::uuid::NotUuidV7;

            fn try_from(value: &str) -> std::result::Result<Self, Self::Error> {
                <Self as std::str::FromStr>::from_str(value)
            }
        }

        impl std::convert::TryFrom<String> for $name {
            type Error = crate::utils::uuid::NotUuidV7;

            fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
                <Self as std::str::FromStr>::from_str(&value)
            }
        }

        impl std::ops::Deref for $name {
            type Target = crate::utils::uuid::UuidV7;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0.to_string())
            }
        }

        impl std::cmp::PartialEq<::uuid::Uuid> for $name {
            fn eq(&self, other: &::uuid::Uuid) -> bool {
                self.0 == *other
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
                where
                    S: serde::Serializer,
            {
                serializer.serialize_str(&self.0.to_string())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
                where
                    D: serde::Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                <Self as std::str::FromStr>::from_str(&value).map_err(serde::de::Error::custom)
            }
        }

        impl sqlx::Type<sqlx::Postgres> for $name {
            fn type_info() -> sqlx::postgres::PgTypeInfo {
                <crate::utils::uuid::UuidV7 as sqlx::Type<sqlx::Postgres>>::type_info()
            }
        }

        impl<'r> sqlx::Decode<'r, sqlx::Postgres> for $name {
            fn decode(
                value: sqlx::postgres::PgValueRef<'r>,
            ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
                let uuid = <crate::utils::uuid::UuidV7 as sqlx::Decode<'r, sqlx::Postgres>>::decode(
                    value,
                )?;
                Ok(Self(uuid))
            }
        }
    };
}

pub(crate) use newtype;

/// Whether the uuid is RFC 4122 version 7 (`cherry.is_uuid_v7`).
fn is_uuid_v7(uuid: Uuid) -> bool {
    uuid.get_version() == Some(uuid::Version::SortRand)
        && uuid.get_variant() == uuid::Variant::RFC4122
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    // A concrete id newtype, so every generated accessor has an instantiation.
    newtype!(TestId);

    #[test]
    fn uuid_v7_round_trips_through_its_helpers() {
        let generated = UuidV7::now();
        assert_eq!(generated.into_inner(), generated.as_uuid());

        let uuid = Uuid::now_v7();
        let id = UuidV7::try_from(uuid).unwrap();

        assert_eq!(*id, uuid);
        assert_eq!(id, uuid);
        assert_eq!(id.to_string(), uuid.to_string());

        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<UuidV7>(&json).unwrap(), id);
    }

    #[test]
    fn uuid_v7_rejects_other_versions() {
        assert!(UuidV7::try_from(Uuid::new_v4()).is_err());
        assert!("not-a-uuid".parse::<UuidV7>().is_err());
    }

    #[test]
    fn the_id_newtype_forwards_every_accessor() {
        let id = TestId::new();
        let _default = TestId::default();

        // Deref and `PartialEq<Uuid>`.
        assert_eq!(id, id.as_uuid());
        assert_eq!(*id, id.as_uuid());

        // Display, `FromStr`, and the two string conversions.
        let text = id.to_string();

        assert_eq!(text.parse::<TestId>().unwrap().as_uuid(), id.as_uuid());
        assert_eq!(
            TestId::try_from(text.as_str()).unwrap().as_uuid(),
            id.as_uuid()
        );
        assert_eq!(TestId::try_from(text).unwrap().as_uuid(), id.as_uuid());

        // `TryFrom<Uuid>`, `From<UuidV7>`, and `into_inner`.
        assert_eq!(
            TestId::try_from(id.as_uuid()).unwrap().as_uuid(),
            id.as_uuid()
        );

        let inner = id.into_inner();
        assert_eq!(TestId::from(inner).as_uuid(), id.as_uuid());

        // serde.
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(
            serde_json::from_str::<TestId>(&json).unwrap().as_uuid(),
            id.as_uuid()
        );
    }

    #[test]
    fn the_id_newtype_is_a_postgres_uuid() {
        use sqlx::{Postgres, Type};

        let _ = <UuidV7 as Type<Postgres>>::type_info();
        let info = <TestId as Type<Postgres>>::type_info();
        assert!(<Uuid as Type<Postgres>>::compatible(&info));
    }
}
