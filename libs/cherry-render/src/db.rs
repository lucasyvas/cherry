// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The library's built-in database tools: `get_db_schema` and `query_db`.
//!
//! [`Cherry::generate_text`](crate::Cherry::generate_text) assembles them with
//! the caller-supplied component tools into a
//! [`Toolset`](crate::toolset::Toolset).

use cherry_sdui::ParamDefinition;
use secrecy::{ExposeSecret, SecretString};
use sqlx::any::{AnyPoolOptions, AnyRow};
use sqlx::{AnyPool, Column, Row};
use std::collections::BTreeMap;
use std::time::Duration;

use crate::config::Dialect;
use crate::error::Error;
use crate::params::{self, Params};
use crate::result::Result;
use crate::schema::{Column as DbColumn, DbSchema, ForeignKey, Table};

/// Text column types whose value may carry the layout JSON.
const JSON_TEXT_TYPES: [&str; 3] = ["TEXT", "JSON", "JSONB"];

/// Connect to the database. The URL scheme selects the backend; the wrapped
/// URL is exposed only at the sqlx boundary.
pub(crate) async fn connect(database_url: &SecretString) -> Result<AnyPool> {
    sqlx::any::install_default_drivers();

    AnyPoolOptions::new()
        .acquire_timeout(Duration::from_secs(5))
        .connect(database_url.expose_secret())
        .await
        .map_err(|err| Error::Tool(format!("failed to connect to database: {err}")))
}

/// Introspect a single schema (tables and foreign keys) and serialize it as
/// the database schema JSON.
pub(crate) async fn introspect(
    pool: &AnyPool,
    schema: &str,
) -> std::result::Result<String, String> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text, data_type::text
           FROM information_schema.columns
          WHERE table_schema = $1
          ORDER BY table_name, ordinal_position",
    )
    .bind(schema)
    .fetch_all(pool)
    .await
    .map_err(|err| err.to_string())?;

    let references: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT tc.table_name::text, kcu.column_name::text,
                ccu.table_name::text, ccu.column_name::text
           FROM information_schema.table_constraints AS tc
           JOIN information_schema.referential_constraints AS rc
             ON tc.constraint_name = rc.constraint_name
            AND tc.table_schema = rc.constraint_schema
           JOIN information_schema.key_column_usage AS kcu
             ON kcu.constraint_name = tc.constraint_name
            AND kcu.table_schema = tc.table_schema
           JOIN information_schema.key_column_usage AS ccu
             ON ccu.constraint_name = rc.unique_constraint_name
            AND ccu.table_schema = rc.unique_constraint_schema
            AND ccu.ordinal_position = kcu.ordinal_position
          WHERE tc.constraint_type = 'FOREIGN KEY'
            AND tc.table_schema = $1
          ORDER BY tc.table_name, kcu.ordinal_position",
    )
    .bind(schema)
    .fetch_all(pool)
    .await
    .map_err(|err| err.to_string())?;

    let mut tables: Vec<Table> = Vec::new();

    for (table, column, data_type) in rows {
        let column = DbColumn {
            name: column,
            data_type,
        };

        match tables.last_mut() {
            Some(last) if last.name == table => last.columns.push(column),
            _ => tables.push(Table {
                name: table,
                columns: vec![column],
                foreign_keys: Vec::new(),
            }),
        }
    }

    for (table, column, references_table, references_column) in references {
        if let Some(table) = tables.iter_mut().find(|t| t.name == table) {
            table.foreign_keys.push(ForeignKey {
                column,
                references_table,
                references_column,
            });
        }
    }

    serde_json::to_string(&DbSchema::new(tables)).map_err(|err| err.to_string())
}

/// Run a read-only query and return the layout JSON payload, binding any
/// `{{name}}` query parameters. Shared by the model's `query_db` tool and
/// [`crate::materialize`].
pub(crate) async fn fetch_layout(
    pool: &AnyPool,
    sql: &str,
    dialect: Dialect,
    definitions: &BTreeMap<String, ParamDefinition>,
    request: &Params,
) -> std::result::Result<String, String> {
    validate_select(sql)?;

    let prepared = params::prepare(sql, dialect, definitions, request)?;

    let mut tx = pool.begin().await.map_err(|err| err.to_string())?;

    // Safe for injection: `validate_select` guarantees a single read-only
    // SELECT, and `params::prepare` replaced every `{{name}}` token with a
    // placeholder whose value is bound, never interpolated.
    let rows = prepared
        .query()
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| err.to_string())?;

    tx.rollback().await.map_err(|err| err.to_string())?;

    layout_json(&rows).ok_or_else(|| {
        "query must return exactly one row with one JSON text column containing the layout \
         (e.g. CAST(json_build_object(...) AS TEXT))"
            .to_string()
    })
}

/// Guard: only a single read-only `SELECT` may be executed, keeping the
/// model's output in read-only territory.
fn validate_select(sql: &str) -> std::result::Result<(), String> {
    let trimmed = sql.trim_start();

    if !trimmed.to_ascii_lowercase().starts_with("select") {
        return Err("only SELECT queries are allowed".into());
    }

    let body = trimmed.trim_end_matches(';');

    if body.contains(';') {
        return Err("only a single statement is allowed".into());
    }

    if body.contains('?') {
        return Err("queries must not contain '?' (no bind parameters supported)".into());
    }

    Ok(())
}

/// Extract the layout JSON from a single-row, single-JSON-text-column result.
fn layout_json(rows: &[AnyRow]) -> Option<String> {
    if rows.len() != 1 {
        return None;
    }

    let row = &rows[0];

    if row.columns().len() != 1 {
        return None;
    }

    let column = &row.columns()[0];
    let type_name = sqlx::TypeInfo::name(column.type_info());

    if !JSON_TEXT_TYPES.contains(&type_name) {
        return None;
    }

    let text: String = row.try_get(0).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;

    serde_json::to_string(&value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_select_accepts_one_read_only_statement() {
        assert!(validate_select("SELECT 1").is_ok());
        assert!(validate_select("  select * from t;").is_ok());
    }

    #[test]
    fn validate_select_rejects_non_selects_and_extra_statements() {
        assert!(validate_select("DELETE FROM t").is_err());
        assert!(validate_select("SELECT 1; SELECT 2").is_err());
        assert!(validate_select("SELECT * FROM t WHERE a = ?").is_err());
    }
}
