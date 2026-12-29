// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! cherry-core's optional CLI: migrate and configure local development
//! auth/mail.
//!
//! Built only with the `cli` feature (`cargo run -p cherry-core --features cli
//! -- …`). `migrate up|down|info` runs the reversible migrations as the admin role
//! (`--target-version`/`--dry-run` supported); `auth bootstrap` provisions and
//! configures the local Zitadel development service account; `mail bootstrap`
//! points the local Zitadel instance at the Mailpit SMTP catcher.

use cherry_core::cli::{self, MigrateCommand};
use clap::{Parser, Subcommand};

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
    }

    Ok(())
}
