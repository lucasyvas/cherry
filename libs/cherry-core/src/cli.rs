// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The migration CLI, defined once here and surfaced by cherry-core's optional
//! `cli` bin; an app can re-surface it on its own bin. Commands are `up`,
//! `down`, and `info`; `up`/`down` take `--target-version` and `--dry-run`.
//!
//! Migrations run as the admin role and never at boot; the app's role password
//! is synced from config after an `up` so the running app never needs admin
//! credentials.

use clap::Subcommand;
use sea_query::{Expr, Func, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use secrecy::ExposeSecret;
use sqlx::{AssertSqlSafe, PgPool};
use std::error::Error as StdError;

use crate::config::{self, AdminSettings};
use crate::error::Error;

/// Migrate the database up or down, or inspect the applied state.
#[derive(Debug, Subcommand)]
pub enum MigrateCommand {
    /// Apply pending migrations, optionally up to a target version.
    Up {
        /// Apply up to and including this version (all pending by default).
        #[arg(long)]
        target_version: Option<i64>,
        /// Log what would be applied without touching the database.
        #[arg(long)]
        dry_run: bool,
    },
    /// Revert the most recently applied migrations.
    Down {
        /// How many migrations to revert (ignored with `--target-version`).
        #[arg(long, default_value_t = 1)]
        steps: u32,
        /// Keep this version applied and revert everything after it
        /// (0 reverts all).
        #[arg(long)]
        target_version: Option<i64>,
        /// Log what would be reverted without touching the database.
        #[arg(long)]
        dry_run: bool,
    },
    /// List migrations and whether each is applied.
    Info,
}

/// Run a migration command as the admin role, then sync the app role password.
///
/// # Errors
///
/// Returns [`Error`] if configuration cannot be loaded, the admin connection
/// fails, or the migration itself fails.
pub async fn run(command: MigrateCommand) -> Result<(), Error> {
    let admin = config::admin_settings()?;

    let pool = PgPool::connect(admin.database_url().expose_secret())
        .await
        .map_err(database_error)?;

    match command {
        MigrateCommand::Up {
            target_version,
            dry_run,
        } => run_up(&pool, &admin, target_version, dry_run).await?,

        MigrateCommand::Down {
            steps,
            target_version,
            dry_run,
        } => run_down(&pool, steps, target_version, dry_run).await?,

        MigrateCommand::Info => run_info(&pool).await?,
    }

    Ok(())
}

/// Apply migrations (or log the plan for `dry_run`), then sync the app role.
async fn run_up(
    pool: &PgPool,
    admin: &AdminSettings,
    target_version: Option<i64>,
    dry_run: bool,
) -> Result<(), Error> {
    if dry_run {
        report_pending(pool, target_version).await?;
        return Ok(());
    }

    match target_version {
        Some(target) => crate::migrate::up_to(pool, target).await?,
        None => crate::migrate::up(pool).await?,
    }

    sync_role_password(pool, admin).await
}

/// Revert migrations (or log the plan for `dry_run`).
async fn run_down(
    pool: &PgPool,
    steps: u32,
    target_version: Option<i64>,
    dry_run: bool,
) -> Result<(), Error> {
    let target = match target_version {
        Some(target) => target,
        None => crate::migrate::down_target(pool, steps).await?,
    };

    if dry_run {
        report_reverting(pool, target).await?;
        return Ok(());
    }

    crate::migrate::down_to(pool, target).await?;

    Ok(())
}

/// Log every migration and its applied state.
async fn run_info(pool: &PgPool) -> Result<(), Error> {
    for migration in crate::migrate::status(pool).await? {
        let state = if migration.applied {
            "applied"
        } else {
            "pending"
        };

        tracing::info!("{} {} {}", migration.version, state, migration.description);
    }

    Ok(())
}

/// Log the migrations `up` would apply, without touching the database.
async fn report_pending(pool: &PgPool, target_version: Option<i64>) -> Result<(), Error> {
    let pending: Vec<_> = crate::migrate::status(pool)
        .await?
        .into_iter()
        .filter(|migration| {
            !migration.applied && target_version.is_none_or(|target| migration.version <= target)
        })
        .collect();

    if pending.is_empty() {
        tracing::info!("nothing to apply");
    }

    for migration in pending {
        tracing::info!("can apply {} {}", migration.version, migration.description);
    }

    Ok(())
}

/// Log the migrations `down` would revert, without touching the database.
async fn report_reverting(pool: &PgPool, target: i64) -> Result<(), Error> {
    let reverting: Vec<_> = crate::migrate::status(pool)
        .await?
        .into_iter()
        .filter(|migration| migration.applied && migration.version > target)
        .rev()
        .collect();

    if reverting.is_empty() {
        tracing::info!("nothing to revert");
    }

    for migration in reverting {
        tracing::info!("can revert {} {}", migration.version, migration.description);
    }

    Ok(())
}

/// Set the app role's password from config. `ALTER ROLE` is DDL sea-query
/// cannot model, so the `format(%I, %L)` result runs verbatim.
async fn sync_role_password(pool: &PgPool, admin: &AdminSettings) -> Result<(), Error> {
    let (sql, values) = Query::select()
        .expr(Func::cust("format").args([
            Expr::val("ALTER ROLE %I WITH PASSWORD %L"),
            Expr::val(admin.pg_username.as_str()),
            Expr::val(admin.pg_password.expose_secret()),
        ]))
        .build_sqlx(PostgresQueryBuilder);

    let statement: String = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
        .fetch_one(pool)
        .await
        .map_err(database_error)?;

    sqlx::query(AssertSqlSafe(statement.as_str()))
        .execute(pool)
        .await
        .map_err(database_error)?;

    Ok(())
}

/// Wrap a driver error as a boxed unexpected failure.
fn database_error(err: sqlx::Error) -> Error {
    Error::Database(Box::new(err))
}

/// Migration CLI errors.
#[derive(Debug, Error)]
pub enum Error {
    /// Configuration could not be loaded.
    #[error(transparent)]
    Config(#[from] config::Error),

    /// A database operation failed.
    #[error("database operation failed")]
    Database(#[source] Box<dyn StdError + Send + Sync>),

    /// A migration failed.
    #[error(transparent)]
    Migrate(#[from] sqlx::migrate::MigrateError),
}
