// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases routes: manage an org's database definitions — org-scoped (the
//! org arrives via the header). A definition is registered once by name and
//! re-used by the org's views.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use cherry_core::Pagination;
use cherry_core::Scope;
use cherry_core::V1Services;
use cherry_core::databases::{ConnectionUrl, Database, DatabaseId, DatabasesError, Name, Schema};
use cherry_render::Dialect;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::v1::auth::AuthContext;
use crate::api::v1::extractors::{OrgId, ValidJson, ValidPath, ValidQuery};

#[cfg(feature = "openapi")]
use crate::api::v1::extractors::{OrgHeaderParam, PaginationParams};

#[cfg(feature = "openapi")]
use crate::api::v1::responses::{DataResponse, ErrorResponse, ListResponse, StatusResponse};
use crate::api::v1::responses::{HandlerListResult, HandlerResult, Response, ResponseList};

/// A database definition to register or update.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A database definition to register or update.")
)]
pub struct RegisterDatabase {
    /// The database's name (unique per organization).
    pub name: Name,
    /// The database connection string.
    #[cfg_attr(feature = "openapi", schema(value_type = String, write_only = true))]
    pub url: ConnectionUrl,
    /// The database schema that queries are generated against.
    pub schema: Schema,
    /// The SQL dialect.
    pub dialect: Dialect,
}

/// A database patch; `None` leaves a field unchanged. A `url`, when present,
/// is re-encrypted into the definition's existing secret.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A database patch. Fields that are omitted are left unchanged.")
)]
pub struct UpdateDatabase {
    /// The database's new name (unique per organization).
    pub name: Option<Name>,
    /// The database's new connection string.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>, write_only = true))]
    pub url: Option<ConnectionUrl>,
    /// The database schema that queries are generated against.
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
/// by name. Changing `schema` or `dialect` after a view has rendered is `409`.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        post,
        path = "/databases",
        tag = "Databases",
        operation_id = "registerDatabase",
        summary = "Register a database",
        description = "Registers a database definition, or updates the existing definition with the same name. The schema and dialect cannot change after a view has rendered.",
        params(OrgHeaderParam),
        request_body = RegisterDatabase,
        responses(
            (status = 201, description = "The registered database definition", body = DataResponse<Database>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse),
            (status = 409, description = "The database has rendered views and its schema or dialect differs", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn register_database(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidJson(body): ValidJson<RegisterDatabase>,
) -> HandlerResult<Database> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::DatabasesWrite])
        .await?;

    match services
        .databases
        .register(
            None,
            auth.actor(),
            org_id,
            body.name,
            body.url,
            body.schema,
            body.dialect,
        )
        .await
    {
        Ok(database) => Ok(Response::Success(StatusCode::CREATED, database)),

        Err(DatabasesError::HasRenderedViews(database_id)) => {
            Ok(database_schema_locked(database_id))
        }

        Err(err) => Err(err.into()),
    }
}

/// The org's database definitions, newest first.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/databases",
        tag = "Databases",
        operation_id = "listDatabases",
        summary = "List databases",
        description = "Returns the organization's database definitions, newest first.",
        params(OrgHeaderParam, PaginationParams),
        responses(
            (status = 200, description = "A page of database definitions, newest first", body = ListResponse<Database>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn list_databases(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidQuery(pagination): ValidQuery<Pagination<DatabaseId>>,
) -> HandlerListResult<Database> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::DatabasesRead])
        .await?;

    let databases = services
        .databases
        .list(None, auth.actor(), org_id, pagination)
        .await?;

    Ok(ResponseList::page(databases))
}

/// Return a database definition by id.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        get,
        path = "/databases/{database_id}",
        tag = "Databases",
        operation_id = "getDatabase",
        summary = "Get a database",
        description = "Returns a database definition by id.",
        params(
            OrgHeaderParam,
            ("database_id" = String, Path, description = "The database definition id (UUID).")
        ),
        responses(
            (status = 200, description = "The database definition", body = DataResponse<Database>),
            (status = 404, description = "Database not found", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn get_database(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(database_id): ValidPath<DatabaseId>,
) -> HandlerResult<Database> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::DatabasesRead])
        .await?;

    match services
        .databases
        .get(None, auth.actor(), org_id, database_id)
        .await?
    {
        Some(database) => Ok(Response::Success(StatusCode::OK, database)),
        None => Ok(database_not_found(database_id)),
    }
}

/// Update a database definition by id. `404` when it does not exist; `409`
/// when another definition already carries the name, or when changing `schema`
/// or `dialect` after a view has rendered.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        patch,
        path = "/databases/{database_id}",
        tag = "Databases",
        operation_id = "updateDatabase",
        summary = "Update a database",
        description = "Updates the database definition's name, connection, schema, or dialect. The schema and dialect cannot change after a view has rendered.",
        params(
            OrgHeaderParam,
            ("database_id" = String, Path, description = "The database definition id (UUID).")
        ),
        request_body = UpdateDatabase,
        responses(
            (status = 200, description = "The updated database definition", body = DataResponse<Database>),
            (status = 400, description = "Invalid, missing, or malformed input", body = ErrorResponse),
            (status = 404, description = "Database not found", body = ErrorResponse),
            (status = 409, description = "A database with that name already exists, or the database has rendered views and its schema or dialect differs", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn update_database(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(database_id): ValidPath<DatabaseId>,
    ValidJson(body): ValidJson<UpdateDatabase>,
) -> HandlerResult<Database> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::DatabasesWrite])
        .await?;

    match services
        .databases
        .update(
            None,
            auth.actor(),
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

        Err(DatabasesError::HasRenderedViews(database_id)) => {
            Ok(database_schema_locked(database_id))
        }

        Err(err) => Err(err.into()),
    }
}

/// Soft-delete a database definition. `404` when it does not exist; `409`
/// while live views reference it.
#[cfg_attr(
    feature = "openapi",
    utoipa::path(
        delete,
        path = "/databases/{database_id}",
        tag = "Databases",
        operation_id = "deleteDatabase",
        summary = "Delete a database",
        description = "Deletes the database definition once no view uses it.",
        params(
            OrgHeaderParam,
            ("database_id" = String, Path, description = "The database definition id (UUID).")
        ),
        responses(
            (status = 200, description = "The database was deleted", body = DataResponse<StatusResponse>),
            (status = 404, description = "Database not found", body = ErrorResponse),
            (status = 409, description = "Database still referenced by live views", body = ErrorResponse)
        )
    )
)]
pub(crate) async fn delete_database(
    auth: AuthContext,
    State(services): State<V1Services>,
    OrgId(org_id): OrgId,
    ValidPath(database_id): ValidPath<DatabaseId>,
) -> HandlerResult<Value> {
    services
        .auth
        .authorize(auth.principal(), org_id, &[Scope::DatabasesWrite])
        .await?;

    match services
        .databases
        .delete(None, auth.actor(), org_id, database_id)
        .await
    {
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

/// The `409` envelope for changing a database definition's schema or dialect
/// after one of its views has a rendered layout.
fn database_schema_locked<T>(database_id: DatabaseId) -> Response<T>
where
    T: serde::Serialize,
{
    Response::error(
        StatusCode::CONFLICT,
        "database schema or dialect cannot change after a view has been rendered",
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
