// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models schema: the `vw_models` view's Idens and row struct.

use sea_query::Iden;
use time::OffsetDateTime;
use url::Url;

use crate::OrgId;
use crate::error::Error;
use crate::pagination::Keyset;
use crate::secrets::SecretId;
use crate::utils::string::{self, LengthExceeded};
use crate::utils::uuid;

string::newtype! {
    /// The provider model identifier — `models.model` is `varchar(128)`.
    #[cfg_attr(
        feature = "openapi",
        schema(description = "The provider's model identifier (at most 128 characters).")
    )]
    ModelName, 128
}

uuid::newtype! {
    /// A model's stable identifier.
    ModelId
}

impl Keyset for ModelId {
    const KIND: &'static str = "models.by_id";
}

/// The `models.open_ai_url` column bound (`varchar(2048)`), shared by the
/// length validation and the [`LengthExceeded`] it produces.
pub const OPEN_AI_URL_MAX_LEN: usize = 2048;

/// A parsed `http(s)` endpoint URL for `models.open_ai_url` (a
/// [`OPEN_AI_URL_MAX_LEN`]-bounded string).
#[derive(Debug, Clone)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(value_type = String))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "The OpenAI-compatible endpoint base URL (at most 2048 characters).")
)]
pub struct OpenAiUrl(Url);

impl OpenAiUrl {
    /// The canonical URL string.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Unwrap into the URL's string form.
    pub fn into_inner(self) -> String {
        self.0.to_string()
    }
}

impl std::convert::TryFrom<&str> for OpenAiUrl {
    type Error = OpenAiUrlError;

    /// Parse and validate a URL string for the `open_ai_url` column.
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let len = value.chars().count();

        if len > OPEN_AI_URL_MAX_LEN {
            return Err(OpenAiUrlError::TooLong(LengthExceeded {
                max: OPEN_AI_URL_MAX_LEN,
                len,
                property: "OpenAiUrl",
            }));
        }

        let url = Url::parse(value).map_err(|err| OpenAiUrlError::Parse(err.to_string()))?;

        match url.scheme() {
            "http" | "https" => Ok(Self(url)),
            other => Err(OpenAiUrlError::Scheme(other.to_string())),
        }
    }
}

impl std::str::FromStr for OpenAiUrl {
    type Err = OpenAiUrlError;

    /// Parse and validate a URL string for the `open_ai_url` column.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

impl std::convert::TryFrom<String> for OpenAiUrl {
    type Error = OpenAiUrlError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_from(value.as_str())
    }
}

/// A value could not be accepted as an `open_ai_url`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OpenAiUrlError {
    /// The value is not a well-formed URL.
    #[error("invalid URL: {0}")]
    Parse(String),
    /// Only `http`/`https` endpoints are supported.
    #[error("unsupported scheme `{0}` — expected `http` or `https`")]
    Scheme(String),
    /// The URL exceeds the [`OPEN_AI_URL_MAX_LEN`] bound.
    #[error(transparent)]
    TooLong(LengthExceeded),
}

impl serde::Serialize for OpenAiUrl {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.0.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for OpenAiUrl {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        <OpenAiUrl as std::convert::TryFrom<&str>>::try_from(&value)
            .map_err(serde::de::Error::custom)
    }
}

impl sqlx::Type<sqlx::Postgres> for OpenAiUrl {
    fn type_info() -> sqlx::postgres::PgTypeInfo {
        <String as sqlx::Type<sqlx::Postgres>>::type_info()
    }

    fn compatible(ty: &sqlx::postgres::PgTypeInfo) -> bool {
        <String as sqlx::Type<sqlx::Postgres>>::compatible(ty)
    }
}

impl<'r> sqlx::Decode<'r, sqlx::Postgres> for OpenAiUrl {
    fn decode(
        value: sqlx::postgres::PgValueRef<'r>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let value = <String as sqlx::Decode<'r, sqlx::Postgres>>::decode(value)?;
        Ok(<OpenAiUrl as std::convert::TryFrom<&str>>::try_from(
            &value,
        )?)
    }
}

/// A model row: an org's AI provider binding. The api key lives encrypted in
/// the secrets store, referenced by [`Model::open_ai_key`].
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Model {
    /// Owning organization.
    pub org_id: OrgId,
    /// The model's stable identifier.
    pub id: ModelId,
    /// The provider model identifier.
    pub model: ModelName,
    /// The OpenAI-compatible endpoint base URL.
    pub open_ai_url: OpenAiUrl,
    /// The secret holding the encrypted api key.
    pub open_ai_key: SecretId,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

/// The `vw_models` columns, exposed for reuse by external query builders.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Models {
    #[iden = "vw_models"]
    Table,
    OrgId,
    Id,
    Model,
    OpenAiUrl,
    OpenAiKey,
    CreatedAt,
    UpdatedAt,
}

/// The `models` columns read back by the repository, in row order.
pub(crate) const MODELS_COLUMNS: [Models; 7] = [
    Models::OrgId,
    Models::Id,
    Models::Model,
    Models::OpenAiUrl,
    Models::OpenAiKey,
    Models::CreatedAt,
    Models::UpdatedAt,
];

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn a_valid_url_is_parsed() {
        let url = OpenAiUrl::try_from("https://api.example.com/v1").unwrap();

        assert_eq!(url.as_str(), "https://api.example.com/v1");
        assert_eq!(url.into_inner(), "https://api.example.com/v1");

        assert_eq!(
            "https://api.example.com/v1"
                .parse::<OpenAiUrl>()
                .unwrap()
                .as_str(),
            "https://api.example.com/v1"
        );
    }

    #[test]
    fn a_url_is_validated() {
        assert!(matches!(
            OpenAiUrl::try_from("not a url"),
            Err(OpenAiUrlError::Parse(_))
        ));
        assert!(matches!(
            OpenAiUrl::try_from("ftp://example.com"),
            Err(OpenAiUrlError::Scheme(scheme)) if scheme == "ftp"
        ));

        let long = format!("https://example.com/{}", "a".repeat(OPEN_AI_URL_MAX_LEN));

        assert!(matches!(
            OpenAiUrl::try_from(long.as_str()),
            Err(OpenAiUrlError::TooLong(_))
        ));
        assert!(matches!(
            OpenAiUrl::try_from(long),
            Err(OpenAiUrlError::TooLong(_))
        ));
    }

    #[test]
    fn a_url_round_trips_through_json() {
        let url = OpenAiUrl::try_from("https://api.example.com").unwrap();
        let json = serde_json::to_string(&url).unwrap();

        assert_eq!(
            serde_json::from_str::<OpenAiUrl>(&json).unwrap().as_str(),
            url.as_str()
        );
    }

    #[test]
    fn a_url_is_a_postgres_text() {
        use sqlx::{Postgres, Type};

        let info = <OpenAiUrl as Type<Postgres>>::type_info();
        assert!(<OpenAiUrl as Type<Postgres>>::compatible(&info));
    }
}
