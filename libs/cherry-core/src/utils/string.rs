// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Semantic string newtypes: one named type per `varchar(n)` column, so a
//! value cannot be constructed at the wrong size.

use crate::error::Error;

/// A string exceeded its declared length bound.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("`{property}` of {len} characters exceeds the {max}-character bound")]
pub struct LengthExceeded {
    /// The maximum allowed length.
    pub(crate) max: usize,
    /// The offending length.
    pub(crate) len: usize,
    /// The property's name (for diagnostics).
    pub(crate) property: &'static str,
}

/// A non-empty string failed construction.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NonEmptyStringError {
    /// The value was empty.
    #[error("`{property}` must not be empty")]
    Empty {
        /// The property's name (for diagnostics).
        property: &'static str,
    },
    /// The value exceeded its declared length bound.
    #[error(transparent)]
    TooLong(LengthExceeded),
}

/// A named string newtype mirroring a `varchar($max)` column.
///
/// Add `non_empty` after the bound to also reject empty values.
macro_rules! newtype {
    ($(#[$attr:meta])* $name:ident, $max:expr) => {
        $crate::utils::string::newtype!(@impl $(#[$attr])* $name, $max);

        impl std::convert::TryFrom<&str> for $name {
            type Error = crate::utils::string::LengthExceeded;

            /// Validate the character count and copy into the newtype.
            fn try_from(value: &str) -> std::result::Result<Self, Self::Error> {
                let len = value.chars().count();

                if len <= $max {
                    Ok(Self(value.to_owned()))
                } else {
                    Err(crate::utils::string::LengthExceeded {
                        max: $max,
                        len,
                        property: stringify!($name),
                    })
                }
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::utils::string::LengthExceeded;

            /// Validate the character count and copy into the newtype.
            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                Self::try_from(value)
            }
        }

        impl std::convert::TryFrom<String> for $name {
            type Error = crate::utils::string::LengthExceeded;

            fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
                Self::try_from(value.as_str())
            }
        }
    };
    ($(#[$attr:meta])* $name:ident, $max:expr, non_empty) => {
        $crate::utils::string::newtype!(@impl $(#[$attr])* $name, $max);

        impl std::convert::TryFrom<&str> for $name {
            type Error = crate::utils::string::NonEmptyStringError;

            /// Validate the value is non-empty and within the character bound.
            fn try_from(value: &str) -> std::result::Result<Self, Self::Error> {
                if value.is_empty() {
                    return Err(crate::utils::string::NonEmptyStringError::Empty {
                        property: stringify!($name),
                    });
                }

                let len = value.chars().count();

                if len <= $max {
                    Ok(Self(value.to_owned()))
                } else {
                    Err(crate::utils::string::NonEmptyStringError::TooLong(
                        crate::utils::string::LengthExceeded {
                            max: $max,
                            len,
                            property: stringify!($name),
                        },
                    ))
                }
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::utils::string::NonEmptyStringError;

            /// Validate the value is non-empty and within the character bound.
            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                Self::try_from(value)
            }
        }

        impl std::convert::TryFrom<String> for $name {
            type Error = crate::utils::string::NonEmptyStringError;

            fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
                Self::try_from(value.as_str())
            }
        }
    };
    (@impl $(#[$attr:meta])* $name:ident, $max:expr) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        #[cfg_attr(feature = "openapi", schema(value_type = String))]
        $(#[$attr])*
        pub struct $name(String);

        impl $name {
            /// The wrapped string.
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Unwrap into the inner `String`.
            pub fn into_inner(self) -> String {
                self.0
            }
        }

        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl std::cmp::PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl std::cmp::PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
            where
                S: serde::Serializer,
            {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                <$name as std::convert::TryFrom<&str>>::try_from(&value)
                    .map_err(serde::de::Error::custom)
            }
        }

        impl sqlx::Type<sqlx::Postgres> for $name {
            fn type_info() -> sqlx::postgres::PgTypeInfo {
                <String as sqlx::Type<sqlx::Postgres>>::type_info()
            }

            fn compatible(ty: &sqlx::postgres::PgTypeInfo) -> bool {
                <String as sqlx::Type<sqlx::Postgres>>::compatible(ty)
            }
        }

        impl<'r> sqlx::Decode<'r, sqlx::Postgres> for $name {
            fn decode(
                value: sqlx::postgres::PgValueRef<'r>,
            ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
                let value = <String as sqlx::Decode<'r, sqlx::Postgres>>::decode(value)?;
                Ok(<$name as std::convert::TryFrom<&str>>::try_from(&value)?)
            }
        }
    };
}

pub(crate) use newtype;

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    // Concrete string newtypes, so every generated accessor has an instantiation.
    newtype!(Name, 6);
    newtype!(Handle, 6, non_empty);

    #[test]
    fn a_newtype_forwards_every_accessor() {
        let name = Name::try_from("cherry").unwrap();
        let text = "cherry";

        assert_eq!(name.as_str(), text);
        assert_eq!(&*name, text);
        assert_eq!(name.to_string(), text);
        assert_eq!(name, text);
        assert!(name == *text);
        assert_eq!(name.clone().into_inner(), text.to_owned());
        assert_eq!(Name::try_from(text.to_owned()).unwrap(), name);
        assert_eq!("cherry".parse::<Name>().unwrap(), name);
    }

    #[test]
    fn a_newtype_counts_characters_not_bytes() {
        // Six two-byte characters: within the bound of six characters.
        assert!(Name::try_from("éééééé").is_ok());
        assert!(matches!(
            Name::try_from("cherry!"),
            Err(LengthExceeded { max: 6, len: 7, .. })
        ));
    }

    #[test]
    fn a_non_empty_newtype_rejects_empty_values() {
        assert!(matches!(
            Handle::try_from(""),
            Err(NonEmptyStringError::Empty { property: "Handle" })
        ));

        let handle = Handle::try_from("cherry").unwrap();

        assert_eq!(handle.as_str(), "cherry");
        assert_eq!(handle.clone().into_inner(), "cherry");
        assert_eq!("cherry".parse::<Handle>().unwrap(), handle);

        assert!(matches!(
            Handle::try_from("cherry!"),
            Err(NonEmptyStringError::TooLong(LengthExceeded {
                max: 6,
                len: 7,
                ..
            }))
        ));
    }

    #[test]
    fn a_newtype_round_trips_through_json() {
        let name = Name::try_from("cherry").unwrap();

        let json = serde_json::to_string(&name).unwrap();
        assert_eq!(serde_json::from_str::<Name>(&json).unwrap(), name);
        assert!(serde_json::from_str::<Name>("\"toolong!\"").is_err());
    }

    #[test]
    fn every_domain_newtype_parses_from_str() {
        assert_eq!("app".parse::<crate::apps::Name>().unwrap().as_str(), "app");

        assert_eq!(
            "db".parse::<crate::databases::Name>().unwrap().as_str(),
            "db"
        );

        assert_eq!(
            "public"
                .parse::<crate::databases::Schema>()
                .unwrap()
                .as_str(),
            "public"
        );

        assert_eq!(
            "org"
                .parse::<crate::organizations::Name>()
                .unwrap()
                .as_str(),
            "org"
        );

        assert_eq!(
            "secret".parse::<crate::secrets::Name>().unwrap().as_str(),
            "secret"
        );

        assert_eq!(
            "subject".parse::<crate::auth::Subject>().unwrap().as_str(),
            "subject"
        );

        assert_eq!(
            "prompt"
                .parse::<crate::views::PromptText>()
                .unwrap()
                .as_str(),
            "prompt"
        );

        assert_eq!(
            "model"
                .parse::<crate::models::ModelName>()
                .unwrap()
                .as_str(),
            "model"
        );

        assert_eq!(
            "components"
                .parse::<crate::components::Name>()
                .unwrap()
                .as_str(),
            "components"
        );
    }

    #[test]
    fn a_newtype_is_a_postgres_text() {
        use sqlx::{Postgres, Type};

        let info = <Name as Type<Postgres>>::type_info();
        assert!(<Name as Type<Postgres>>::compatible(&info));
        assert!(<String as Type<Postgres>>::compatible(&info));
    }
}
