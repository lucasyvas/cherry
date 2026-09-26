// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases models: the public database representation, converted from
//! the `vw_databases` view's row entities (see [`crate::databases::v1::schema`]).

use cherry_render::Dialect;
use time::OffsetDateTime;

use crate::OrgId;
use crate::databases::v1::schema::{self, DatabaseId, Name, Schema};
use crate::secrets::{SecretId, SecretValue};

/// A registered database definition for an org, converted from its row entity.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A database definition registered to an organization.")
)]
pub struct Database {
    /// Owning organization.
    pub org_id: OrgId,
    /// The definition's stable identifier.
    pub id: DatabaseId,
    /// The database's name (unique per organization).
    pub name: Name,
    /// The database schema that queries are generated against.
    pub schema: Schema,
    /// The SQL dialect of the database.
    pub dialect: Dialect,
    /// The id of the secret the connection URL is encrypted under. Internal —
    /// never serialized over the API.
    #[serde(skip)]
    pub secret_id: SecretId,
    /// When the database definition was created.
    #[serde(with = "crate::utils::time::serde")]
    pub created_at: OffsetDateTime,
    /// When the database definition was last updated.
    #[serde(with = "crate::utils::time::serde")]
    pub updated_at: OffsetDateTime,
}

impl Database {
    /// Build a to-be-registered database: the org, the name and schema, the
    /// dialect, and the secret the URL is encrypted under.
    pub fn new(
        org_id: OrgId,
        name: Name,
        schema: Schema,
        dialect: Dialect,
        secret_id: SecretId,
    ) -> Self {
        let now = OffsetDateTime::now_utc();

        Self {
            org_id,
            id: DatabaseId::new(),
            name,
            schema,
            dialect,
            secret_id,
            created_at: now,
            updated_at: now,
        }
    }
}

impl From<schema::Database> for Database {
    fn from(database: schema::Database) -> Self {
        Self {
            org_id: database.org_id,
            id: database.id,
            name: database.name,
            schema: database.schema,
            dialect: database.dialect,
            secret_id: database.secret_id,
            created_at: database.created_at,
            updated_at: database.updated_at,
        }
    }
}

/// A render-ready connection: what the engine needs to reach a database
/// definition — its dialect, the decrypted URL, and the schema to introspect.
#[derive(Debug, Clone)]
pub struct Connection {
    /// The database's SQL dialect.
    pub dialect: Dialect,
    /// The decrypted connection URL (wrapped until the engine connects).
    pub url: SecretValue,
    /// The schema the agent introspects.
    pub schema: Schema,
}
