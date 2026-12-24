// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases schema: the `vw_databases` view's Idens and row struct.
use cherry_render::Dialect;
use sea_query::Iden;
use time::OffsetDateTime;
use url::Url;

use crate::OrgId;
use crate::error::Error;
use crate::pagination::Keyset;
use crate::secrets::{SecretId, SecretValue};
use crate::utils::string::{self, LengthExceeded};
use crate::utils::uuid;

string::newtype! {
    /// A database's name — `databases.name` is `varchar(64)`, unique per org.
    #[cfg_attr(
        feature = "openapi",
        schema(description = "The database's name (unique per organization, at most 64 characters).")
    )]
    Name, 64
}

string::newtype! {
    /// The schema the agent introspects — `databases.schema` is `varchar(64)`.
    #[cfg_attr(
        feature = "openapi",
        schema(description = "The database schema that queries are generated against (at most 64 characters).")
    )]
    Schema, 64
}

uuid::newtype! {
    /// A database definition's stable identifier.
    DatabaseId
}

impl Keyset for DatabaseId {
    const KIND: &'static str = "databases.by_id";
}

/// The connection URL's length bound (a domain decision — the URL is stored
/// encrypted in the secrets store, never in a column, so no mirror exists).
pub const CONNECTION_URL_MAX_LEN: usize = 2048;

/// A parsed connection URL for a registered database (a
/// [`CONNECTION_URL_MAX_LEN`]-bounded string). The value is wrapped in a
/// [`SecretValue`] the moment it is accepted — it is exposed only when it
/// enters the pgcrypto query.
#[derive(Debug, Clone)]
pub struct ConnectionUrl(SecretValue);

impl From<ConnectionUrl> for SecretValue {
    fn from(url: ConnectionUrl) -> Self {
        url.0
    }
}

impl std::convert::TryFrom<&str> for ConnectionUrl {
    type Error = ConnectionUrlError;

    /// Parse, validate, and wrap a connection URL.
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let len = value.chars().count();

        if len > CONNECTION_URL_MAX_LEN {
            return Err(ConnectionUrlError::TooLong(LengthExceeded {
                max: CONNECTION_URL_MAX_LEN,
                len,
                property: "ConnectionUrl",
            }));
        }

        let url = Url::parse(value).map_err(|err| ConnectionUrlError::Parse(err.to_string()))?;

        match url.scheme() {
            "postgres" | "postgresql" => Ok(Self(value.to_owned().into())),
            other => Err(ConnectionUrlError::Scheme(other.to_string())),
        }
    }
}

impl std::str::FromStr for ConnectionUrl {
    type Err = ConnectionUrlError;

    /// Parse, validate, and wrap a connection URL.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

impl std::convert::TryFrom<String> for ConnectionUrl {
    type Error = ConnectionUrlError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_from(value.as_str())
    }
}

/// A value could not be accepted as a connection URL.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConnectionUrlError {
    /// The value is not a well-formed URL.
    #[error("invalid URL: {0}")]
    Parse(String),
    /// The scheme is not a supported database scheme.
    #[error("unsupported scheme `{0}` — expected `postgres` or `postgresql`")]
    Scheme(String),
    /// The URL exceeds the [`CONNECTION_URL_MAX_LEN`] bound.
    #[error(transparent)]
    TooLong(LengthExceeded),
}

impl<'de> serde::Deserialize<'de> for ConnectionUrl {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        <ConnectionUrl as std::convert::TryFrom<&str>>::try_from(&value)
            .map_err(serde::de::Error::custom)
    }
}

/// A registered database definition for an org, re-used by its views.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Database {
    /// Owning organization.
    pub org_id: OrgId,
    /// The definition's stable identifier.
    pub id: DatabaseId,
    /// The database name (unique per org; the registration handle).
    pub name: Name,
    /// The schema the agent introspects for this database.
    pub schema: Schema,
    /// The SQL dialect of the database.
    pub dialect: Dialect,
    /// The id of the secret the connection URL is encrypted under.
    pub secret_id: SecretId,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

/// The `vw_databases` columns, exposed for reuse by external query builders.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Databases {
    #[iden = "vw_databases"]
    Table,
    OrgId,
    Id,
    Name,
    Schema,
    Dialect,
    SecretId,
    CreatedAt,
    UpdatedAt,
}

/// The `databases` columns read back by the repository, in row order.
pub(crate) const DATABASES_COLUMNS: [Databases; 8] = [
    Databases::OrgId,
    Databases::Id,
    Databases::Name,
    Databases::Schema,
    Databases::Dialect,
    Databases::SecretId,
    Databases::CreatedAt,
    Databases::UpdatedAt,
];

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use secrecy::ExposeSecret;

    #[test]
    fn a_valid_connection_url_is_accepted() {
        let url = ConnectionUrl::try_from("postgres://user:pw@db:5432/cherry").unwrap();
        let secret: SecretValue = url.into();

        assert_eq!(secret.expose_secret(), "postgres://user:pw@db:5432/cherry");
        assert!("postgres://db".parse::<ConnectionUrl>().is_ok());
    }

    #[test]
    fn a_connection_url_is_validated() {
        assert!(matches!(
            ConnectionUrl::try_from("nonsense"),
            Err(ConnectionUrlError::Parse(_))
        ));
        assert!(matches!(
            ConnectionUrl::try_from("mysql://db"),
            Err(ConnectionUrlError::Scheme(scheme)) if scheme == "mysql"
        ));

        let long = format!("postgres://db/{}", "a".repeat(CONNECTION_URL_MAX_LEN));

        assert!(matches!(
            ConnectionUrl::try_from(long.as_str()),
            Err(ConnectionUrlError::TooLong(_))
        ));
        assert!(matches!(
            ConnectionUrl::try_from(long),
            Err(ConnectionUrlError::TooLong(_))
        ));
    }

    #[test]
    fn a_connection_url_deserializes() {
        assert!(serde_json::from_str::<ConnectionUrl>("\"postgres://db\"").is_ok());
        assert!(serde_json::from_str::<ConnectionUrl>("\"nonsense\"").is_err());
    }
}
