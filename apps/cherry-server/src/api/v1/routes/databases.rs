// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases routes: manage an org's database definitions — org-scoped (the
//! org arrives via the header). A definition is registered once by name and
//! re-used by the org's views.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::V1Services;
use cherry_core::databases::{ConnectionUrl, Database, DatabaseId, DatabasesError, Name, Schema};
use cherry_render::Dialect;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath};

use crate::api::v1::responses::{
    HandlerListResult, HandlerResult, ListMeta, Response, ResponseList,
};

/// A database definition to register or update.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterDatabase {
    /// Database name (unique per org; the registration handle).
    pub name: Name,
    /// The database connection string (parsed and scheme-checked).
    pub url: ConnectionUrl,
    /// The schema the agent introspects for this database.
    pub schema: Schema,
    /// The SQL dialect — the canonical `POSTGRES` enum value (enforced by the
    /// `databases.dialect` CHECK constraint); any other spelling fails
    /// deserialization.
    pub dialect: Dialect,
}

/// A database patch; `None` leaves a field unchanged. A `url`, when present,
/// is re-encrypted into the definition's existing secret.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateDatabase {
    /// The definition's new name (unique per org).
    pub name: Option<Name>,
    /// The database's new connection string (parsed and scheme-checked).
    pub url: Option<ConnectionUrl>,
    /// The schema the agent introspects for this database.
    pub schema: Option<Schema>,
    /// The SQL dialect.
    pub dialect: Option<Dialect>,
}

/// The databases routes: register/list at `/`, and get/update/delete by id.
pub fn router() -> Router<V1Services> {
    Router::new().nest(
        "/databases",
        Router::new()
            .route("/", post(register_database).get(list_databases))
            .route(
                "/{database_id}",
                get(get_database)
                    .patch(update_database)
                    .delete(delete_database),
            ),
    )
}

/// Register (or update) a database definition for the request's org. The
/// dialect is deserialized as the canonical `POSTGRES` enum value (any other
/// spelling is a 400 envelope via [`ValidJson`]); the definition is upserted
/// by name.
async fn register_database(
    State(V1Services { databases, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidJson(body): ValidJson<RegisterDatabase>,
) -> HandlerResult<Database> {
    let database = databases
        .register(org_id, body.name, body.url, body.schema, body.dialect)
        .await?;

    Ok(Response::Success(StatusCode::CREATED, database))
}

/// The org's database definitions.
async fn list_databases(
    State(V1Services { databases, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
) -> HandlerListResult<Database> {
    let databases = databases.list(None, org_id).await?;
    let total = databases.len() as u64;

    Ok(ResponseList::Success(
        StatusCode::OK,
        databases,
        ListMeta { total },
    ))
}

/// Return a database definition by id.
async fn get_database(
    State(V1Services { databases, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(database_id): ValidPath<DatabaseId>,
) -> HandlerResult<Database> {
    match databases.get(None, org_id, database_id).await? {
        Some(database) => Ok(Response::Success(StatusCode::OK, database)),
        None => Ok(database_not_found(database_id)),
    }
}

/// Update a database definition by id. `404` when it does not exist; `409`
/// when another definition already carries the name.
async fn update_database(
    State(V1Services { databases, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(database_id): ValidPath<DatabaseId>,
    ValidJson(body): ValidJson<UpdateDatabase>,
) -> HandlerResult<Database> {
    match databases
        .update(
            org_id,
            database_id,
            body.name,
            body.url,
            body.schema,
            body.dialect,
        )
        .await
    {
        Ok(database) => Ok(Response::Success(StatusCode::OK, database)),

        Err(DatabasesError::NotFound) => Ok(database_not_found(database_id)),

        Err(DatabasesError::NameConflict) => Ok(Response::error(
            StatusCode::CONFLICT,
            "a database with that name already exists",
            Some(json!({ "database_id": database_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// Soft-delete a database definition. `404` when it does not exist; `409`
/// while live views reference it.
async fn delete_database(
    State(V1Services { databases, .. }): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(database_id): ValidPath<DatabaseId>,
) -> HandlerResult<Value> {
    match databases.delete(None, org_id, database_id).await {
        Ok(()) => Ok(Response::Success(
            StatusCode::OK,
            json!({ "status": "deleted" }),
        )),

        Err(DatabasesError::NotFound) => Ok(database_not_found(database_id)),

        Err(DatabasesError::HasViews) => Ok(Response::error(
            StatusCode::CONFLICT,
            "database still referenced by live views",
            Some(json!({ "database_id": database_id })),
        )),

        Err(err) => Err(err.into()),
    }
}

/// The `404` envelope for a missing database definition.
fn database_not_found<T>(database_id: DatabaseId) -> Response<T>
where
    T: serde::Serialize,
{
    Response::error(
        StatusCode::NOT_FOUND,
        "database not found",
        Some(json!({ "database_id": database_id })),
    )
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn database_requires_schema_and_dialect() {
        let missing: serde_json::Result<RegisterDatabase> =
            serde_json::from_str(r#"{"name":"a","url":"postgres://localhost/db"}"#);

        assert!(missing.is_err());

        let full: RegisterDatabase = serde_json::from_str(
            r#"{"name":"a","url":"postgres://localhost/db","schema":"public","dialect":"POSTGRES"}"#,
        )
        .unwrap();

        assert_eq!(full.schema, "public");
        assert_eq!(full.dialect, Dialect::Postgres);
    }

    #[test]
    fn bounded_database_fields_reject_oversized_values() {
        let long = "x".repeat(65);

        let oversized: serde_json::Result<RegisterDatabase> = serde_json::from_str(&format!(
            r#"{{"name":"{long}","url":"postgres://localhost/db","schema":"public","dialect":"POSTGRES"}}"#
        ));

        assert!(oversized.is_err());

        let at_bound: serde_json::Result<RegisterDatabase> = serde_json::from_str(&format!(
            r#"{{"name":"a","url":"postgres://localhost/db","schema":"{long}","dialect":"POSTGRES"}}"#
        ));

        assert!(at_bound.is_err());
    }

    #[test]
    fn connection_url_parses_and_rejects_bad_schemes() {
        use cherry_core::SecretValue;
        use secrecy::ExposeSecret;

        let parsed: RegisterDatabase = serde_json::from_str(
            r#"{"name":"a","url":"postgres://user@host/db","schema":"public","dialect":"POSTGRES"}"#,
        )
        .unwrap();

        assert_eq!(
            SecretValue::from(parsed.url).expose_secret(),
            "postgres://user@host/db"
        );

        let bad_scheme: serde_json::Result<RegisterDatabase> = serde_json::from_str(
            r#"{"name":"a","url":"ftp://host/db","schema":"public","dialect":"POSTGRES"}"#,
        );

        assert!(bad_scheme.is_err());

        let unsupported_scheme: serde_json::Result<RegisterDatabase> = serde_json::from_str(
            r#"{"name":"a","url":"mysql://user@host/db","schema":"public","dialect":"POSTGRES"}"#,
        );

        assert!(unsupported_scheme.is_err());

        let not_a_url: serde_json::Result<RegisterDatabase> = serde_json::from_str(
            r#"{"name":"a","url":"not a url","schema":"public","dialect":"POSTGRES"}"#,
        );

        assert!(not_a_url.is_err());
    }

    #[test]
    fn dialect_deserializes_only_the_canonical_form() {
        assert_eq!(
            serde_json::from_str::<Dialect>("\"POSTGRES\"").unwrap(),
            Dialect::Postgres
        );

        assert!(serde_json::from_str::<Dialect>("\"postgres\"").is_err());
        assert!(serde_json::from_str::<Dialect>("\"MYSQL\"").is_err());
        assert!(serde_json::from_str::<Dialect>("\"SQLITE\"").is_err());
        assert!(serde_json::from_str::<Dialect>("\"sqlserver\"").is_err());
    }
}
