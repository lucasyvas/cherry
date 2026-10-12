// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The SQL dialect a render targets: it selects the system prompt's dialect
//! hints and the form of the bound query placeholders.

/// The SQL dialect supported by sqlx (the `Any` driver).
///
/// `Display` is the canonical SCREAMING_SNAKE form persisted in the databases
/// table (`POSTGRES` — enforced by a CHECK constraint); parsing requires that
/// exact canonical form.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    strum::Display,
    strum::EnumString,
    serde::Serialize,
    serde::Deserialize,
)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(rename_all = "UPPERCASE")]
#[cfg_attr(
    feature = "openapi",
    derive(utoipa::ToSchema),
    schema(rename_all = "UPPERCASE", description = "The SQL dialect.")
)]
pub enum Dialect {
    /// PostgreSQL.
    Postgres,
}

impl Dialect {
    /// The dialect's display name, used in the system prompt.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Dialect::Postgres => "PostgreSQL",
        }
    }

    /// How the query should return the layout as a JSON text column.
    pub(crate) fn json_text_hint(self) -> &'static str {
        match self {
            Dialect::Postgres => {
                "return the layout as a single JSON text column, e.g. json_build_object(...)::text"
            }
        }
    }
}

impl sqlx::Type<sqlx::Postgres> for Dialect {
    fn type_info() -> sqlx::postgres::PgTypeInfo {
        <String as sqlx::Type<sqlx::Postgres>>::type_info()
    }

    fn compatible(ty: &sqlx::postgres::PgTypeInfo) -> bool {
        <String as sqlx::Type<sqlx::Postgres>>::compatible(ty)
    }
}

impl<'r> sqlx::Decode<'r, sqlx::Postgres> for Dialect {
    fn decode(
        value: sqlx::postgres::PgValueRef<'r>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let value = <String as sqlx::Decode<'r, sqlx::Postgres>>::decode(value)?;
        Ok(value.parse()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Postgres, Type};

    #[test]
    fn a_dialect_is_a_postgres_text() {
        let info = <Dialect as Type<Postgres>>::type_info();
        assert!(<Dialect as Type<Postgres>>::compatible(&info));
    }
}
