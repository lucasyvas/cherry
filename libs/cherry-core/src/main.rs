// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! cherry-core's optional CLI: migrate the database and seed tenant zero.
//!
//! Built only with the `cli` feature (`cargo run -p cherry-core --features cli
//! -- …`). `migrate up|down|info` runs the reversible migrations as the admin role
//! (`--target-version`/`--dry-run` supported); `seed` idempotently provisions
//! tenant zero's catalogue, app, and model; `auth bootstrap` provisions and
//! configures the local Zitadel development service account; `mail bootstrap`
//! points the local Zitadel instance at the Mailpit SMTP catcher.

use cherry_core::apps::Name as AppName;
use cherry_core::cli::{self, MigrateCommand};
use cherry_core::components::Name as ComponentsName;
use cherry_core::models::ModelId;
use cherry_core::secrets::SecretId;
use cherry_core::seed::{self, SeedSpec};
use cherry_core::{AppId, ComponentsId};
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// The cherry-core CLI.
#[derive(Debug, Parser)]
#[command(name = "cherry-core", version, about)]
struct Cli {
    /// The command to run.
    #[command(subcommand)]
    command: Command,
}

/// Top-level commands.
#[derive(Debug, Subcommand)]
enum Command {
    /// Apply or revert database migrations as the admin role.
    Migrate {
        /// The migration command.
        #[command(subcommand)]
        command: MigrateCommand,
    },
    /// Idempotently seed tenant zero's catalogue, app, and model.
    Seed(SeedArgs),
    /// Configure local development authentication.
    Auth {
        /// The auth command.
        #[command(subcommand)]
        command: AuthCommand,
    },
    /// Configure local development mail delivery.
    Mail {
        /// The mail command.
        #[command(subcommand)]
        command: MailCommand,
    },
}

/// Local auth commands.
#[derive(Debug, Subcommand)]
enum AuthCommand {
    /// Bootstrap the local Zitadel instance and update `.env`.
    Bootstrap,
}

/// Local mail commands.
#[derive(Debug, Subcommand)]
enum MailCommand {
    /// Bootstrap the local Zitadel SMTP provider for Mailpit.
    Bootstrap,
}

/// What to seed: the project supplies these from its moon task.
#[derive(Debug, Args)]
struct SeedArgs {
    /// Path to the authored UI catalogue document.
    #[arg(long)]
    catalogue: PathBuf,
    /// Stable id of the seeded app.
    #[arg(long)]
    app_id: AppId,
    /// Display name of the seeded app.
    #[arg(long)]
    app_name: String,
    /// Stable id of the seeded components catalogue.
    #[arg(long)]
    components_id: ComponentsId,
    /// Display name of the seeded components catalogue.
    #[arg(long)]
    components_name: String,
    /// Stable id of the seeded api-key secret.
    #[arg(long)]
    secret_id: SecretId,
    /// Stable id of the seeded model.
    #[arg(long)]
    model_id: ModelId,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    match Cli::parse().command {
        Command::Migrate { command } => cli::run(command).await?,

        Command::Auth {
            command: AuthCommand::Bootstrap,
        } => cherry_core::auth::bootstrap::run().await?,

        Command::Mail {
            command: MailCommand::Bootstrap,
        } => cherry_core::mail::bootstrap::run().await?,

        Command::Seed(args) => {
            seed::run(SeedSpec {
                catalogue: args.catalogue,
                app_id: args.app_id,
                app_name: AppName::try_from(args.app_name.as_str())?,
                components_id: args.components_id,
                components_name: ComponentsName::try_from(args.components_name.as_str())?,
                secret_id: args.secret_id,
                model_id: args.model_id,
            })
            .await?;
        }
    }

    Ok(())
}
