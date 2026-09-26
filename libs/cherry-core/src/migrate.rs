// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Programmatic migrations over the embedded `migrations/` directory.
//!
//! The initial migration is reversible: sqlx pairs
//! `<version>_<name>.up.sql` with `<version>_<name>.down.sql`, so [`up`] /
//! [`up_to`] use [`Migrator::run`] / [`Migrator::run_to`] and [`down_to`] uses
//! [`Migrator::undo`]. No `sqlx-cli` is required at runtime.

use sea_query::{Alias, Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::migrate::{MigrateError, Migrator};
use sqlx::{AssertSqlSafe, PgPool};
use std::collections::BTreeSet;

/// The migrations embedded at compile time from `cherry-core/migrations/`.
static MIGRATOR: Migrator = sqlx::migrate!();

/// Apply every pending migration.
///
/// # Errors
///
/// Returns the migration error if a migration fails or a previously applied
/// migration changed.
pub async fn up(pool: &PgPool) -> Result<(), MigrateError> {
    MIGRATOR.run(pool).await
}

/// Apply pending migrations up to and including `target`.
///
/// # Errors
///
/// Returns the migration error if a migration fails or a previously applied
/// migration changed.
pub async fn up_to(pool: &PgPool, target: i64) -> Result<(), MigrateError> {
    MIGRATOR.run_to(target, pool).await
}

/// Revert applied migrations down to (but not including) `target`; `0` reverts
/// everything.
///
/// # Errors
///
/// Returns the migration error if a down migration fails.
pub async fn down_to(pool: &PgPool, target: i64) -> Result<(), MigrateError> {
    MIGRATOR.undo(pool, target).await
}

/// The version to revert to when undoing `steps` migrations: the newest
/// migration that should remain applied, or `0` to revert everything.
///
/// # Errors
///
/// Returns the migration error if the applied set cannot be read.
pub async fn down_target(pool: &PgPool, steps: u32) -> Result<i64, MigrateError> {
    let applied = applied_versions(pool).await?;

    Ok(if steps as usize >= applied.len() {
        0
    } else {
        applied[steps as usize]
    })
}

/// One migration and whether it is currently applied.
#[derive(Debug, Clone)]
pub struct MigrationStatus {
    /// The migration's version, taken from its filename.
    pub version: i64,
    /// The migration's description, taken from its filename.
    pub description: String,
    /// Whether the migration is recorded as applied.
    pub applied: bool,
}

/// List the up migrations in version order with their applied state.
///
/// # Errors
///
/// Returns the migration error if the applied set cannot be read.
pub async fn status(pool: &PgPool) -> Result<Vec<MigrationStatus>, MigrateError> {
    let applied: BTreeSet<i64> = applied_versions(pool).await?.into_iter().collect();

    Ok(MIGRATOR
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
        .map(|migration| MigrationStatus {
            version: migration.version,
            description: migration.description.to_string(),
            applied: applied.contains(&migration.version),
        })
        .collect())
}

/// The versions currently recorded as applied, newest first. An absent
/// `_sqlx_migrations` table means nothing has been applied yet.
async fn applied_versions(pool: &PgPool) -> Result<Vec<i64>, MigrateError> {
    let (sql, values) = Query::select()
        .expr(
            Func::cust("to_regclass")
                .args([Expr::val("_sqlx_migrations")])
                .is_not_null(),
        )
        .build_sqlx(PostgresQueryBuilder);

    let initialized: bool = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
        .fetch_one(pool)
        .await?;

    if !initialized {
        return Ok(Vec::new());
    }

    let (sql, values) = Query::select()
        .column(Alias::new("version"))
        .from(Alias::new("_sqlx_migrations"))
        .order_by(Alias::new("version"), Order::Desc)
        .build_sqlx(PostgresQueryBuilder);

    let versions: Vec<i64> = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
        .fetch_all(pool)
        .await?;

    Ok(versions)
}
