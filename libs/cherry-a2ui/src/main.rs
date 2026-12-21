// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `cherry-a2ui catalog validate <path>`: validate an A2UI catalog document
//! and Cherry's extension metadata.

use cherry_a2ui::Catalog;
use clap::{Parser, Subcommand};
use std::path::Path;
use std::process::ExitCode;

/// The Cherry A2UI tool.
#[derive(Debug, Parser)]
#[command(name = "cherry-a2ui", version, about)]
struct Cli {
    /// The command to run.
    #[command(subcommand)]
    command: Command,
}

/// Top-level commands.
#[derive(Debug, Subcommand)]
enum Command {
    /// Catalog commands.
    #[command(subcommand)]
    Catalog(CatalogCommand),
}

/// Catalog commands.
#[derive(Debug, Subcommand)]
enum CatalogCommand {
    /// Fail when a document violates the A2UI v1.0 catalog contract.
    Validate {
        /// Path to the catalog JSON.
        path: std::path::PathBuf,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    match Cli::parse().command {
        Command::Catalog(CatalogCommand::Validate { path }) => validate(&path).await,
    }
}

async fn validate(path: &Path) -> ExitCode {
    let raw = match tokio::fs::read_to_string(path).await {
        Ok(raw) => raw,

        Err(err) => {
            tracing::error!("failed to read {}: {err}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let value: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(value) => value,

        Err(err) => {
            tracing::error!("{} is not valid JSON: {err}", path.display());
            return ExitCode::FAILURE;
        }
    };

    match Catalog::parse(&value) {
        Ok(_) => {
            tracing::info!("{} is valid", path.display());
            ExitCode::SUCCESS
        }

        Err(err) => {
            tracing::error!("{} is invalid: {}", path.display(), err.detail());
            ExitCode::FAILURE
        }
    }
}
