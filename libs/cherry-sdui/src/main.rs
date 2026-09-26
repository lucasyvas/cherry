// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `cherry-sdui catalogue validate <path>`: validate a catalogue document
//! against the embedded catalogue JSON Schema.

use cherry_sdui::Catalogue;
use clap::{Parser, Subcommand};
use std::path::Path;
use std::process::ExitCode;

/// The SDUI schema tool.
#[derive(Debug, Parser)]
#[command(name = "cherry-sdui", version, about)]
struct Cli {
    /// The command to run.
    #[command(subcommand)]
    command: Command,
}

/// Top-level commands.
#[derive(Debug, Subcommand)]
enum Command {
    /// Catalogue commands.
    #[command(subcommand)]
    Catalogue(CatalogueCommand),
}

/// Catalogue commands.
#[derive(Debug, Subcommand)]
enum CatalogueCommand {
    /// Fail when a catalogue document violates the embedded catalogue schema.
    Validate {
        /// Path to the catalogue JSON.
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
        Command::Catalogue(CatalogueCommand::Validate { path }) => validate(&path).await,
    }
}

/// Validate a catalogue file, logging the precise detail on failure.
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

    match Catalogue::parse(&value) {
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
