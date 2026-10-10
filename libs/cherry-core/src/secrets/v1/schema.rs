// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets schema: the `vw_secrets` view. Secrets attach to entities
//! directly — `vw_databases.secret_id` and `vw_models.open_ai_key`
//! reference them.

use sea_query::Iden;
use secrecy::SecretString;
use time::OffsetDateTime;

use crate::utils::string;
use crate::utils::uuid;

string::newtype! {
    /// A secret's name (e.g. `database_url`) — `secrets.name` is
    /// `varchar(64)`.
    Name, 64
}

uuid::newtype! {
    /// A secret's stable identifier.
    SecretId
}

/// A secret value that must not leak into logs: `Debug`/`Display` redact it
/// and the buffer is zeroized on drop.
pub type SecretValue = SecretString;

/// A stored secret. Reads decrypt in admin scope, so the row entity carries
/// the plaintext wrapped in a [`SecretValue`] — writes hand the same value
/// back to the repository to encrypt, exactly like every other row entity.
///
/// The `FromRow` impl is manual because the decrypted column arrives as a
/// plain `String` and is wrapped into a [`SecretValue`] at decode time.
#[derive(Debug)]
pub struct Secret {
    /// The secret's stable identifier.
    pub id: SecretId,
    /// A name identifying the secret.
    pub name: Name,
    /// The plaintext (redacted from `Debug`/`Display`).
    pub value: SecretValue,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for Secret {
    fn from_row(row: &'r sqlx::postgres::PgRow) -> std::result::Result<Self, sqlx::Error> {
        use sqlx::Row;

        Ok(Secret {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            value: row.try_get::<String, _>("value")?.into(),
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

/// The `vw_secrets` columns, exposed for reuse by external query builders.
#[allow(missing_docs, reason = "Iden variants name the mapped columns")]
#[derive(Iden)]
pub enum Secrets {
    #[iden = "vw_secrets"]
    Table,
    Id,
    Name,
    EncryptedValue,
    CreatedAt,
    UpdatedAt,
}

/// The `secrets` columns written by the repository, in row order.
pub(crate) const SECRETS_COLUMNS: [Secrets; 3] =
    [Secrets::Id, Secrets::Name, Secrets::EncryptedValue];
