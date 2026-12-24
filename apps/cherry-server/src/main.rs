// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! cherry-server: the intent-to-A2UI HTTP app.
//!
//! The composition root: loads config, connects the pool, builds the domain
//! services via `create_services`, and serves the router with the services
//! retained in axum state. The `migrate` subcommand is a separate admin
//! invocation (never at boot) that surfaces cherry-core's migration CLI.

use axum::ServiceExt;
use axum::extract::Request;
use cherry_core::db::Actor;
use cherry_core::{ServicesArgs, create_services};
use cherry_render::AiConfig;
use cherry_server::api::v1::auth::AuthState;
use cherry_server::error::Context;
use cherry_server::result::Result;
use cherry_server::router;
use cherry_server::settings;
use cherry_server::state::AppState;
use clap::{Parser, Subcommand};
use secrecy::ExposeSecret;

/// cherry-server.
#[derive(Debug, Parser)]
#[command(name = "cherry-server", version, about)]
struct Cli {
    /// The command to run; serves when omitted.
    #[command(subcommand)]
    command: Option<Command>,
}

/// Top-level commands; serving is the default when none is given.
#[derive(Debug, Subcommand)]
enum Command {
    /// Apply or revert database migrations as the admin role.
    Migrate {
        /// The migration command.
        #[command(subcommand)]
        command: cherry_core::cli::MigrateCommand,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    match Cli::parse().command {
        Some(Command::Migrate { command }) => {
            cherry_core::cli::run(command).await.map_err(Into::into)
        }

        None => run().await,
    }
}

/// Serve the HTTP API.
async fn run() -> Result<()> {
    let config = settings::load()?;

    let pool = sqlx::PgPool::connect(config.core.database_url().expose_secret())
        .await
        .context("database connect failed")?;

    let services = create_services(
        ServicesArgs {
            encryption_key: config.core.encryption_key,
            ai: AiConfig {
                base_url: config.core.ai_base_url,
                api_key: config.core.ai_api_key,
                model: config.core.ai_model,
                provider_name: "cherry-server".into(),
            },
            max_attempts: config.core.ai_max_attempts,
        },
        pool,
    )?;

    services
        .v1
        .auth
        .seed_admin(Actor::System, &config.auth.admin_subject)
        .await
        .context("seeding the admin subject failed")?;

    let auth = AuthState::new(&config.auth, services.v1.auth.clone()).await?;

    let state = AppState {
        services: services.v1,
        auth,
    };

    let app = router(state);
    let listener = tokio::net::TcpListener::bind((config.host, config.port)).await?;

    tracing::info!(addr = %listener.local_addr()?, "cherry listening");

    axum::serve(listener, ServiceExt::<Request>::into_make_service(app))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

/// Resolve when the process receives SIGINT or SIGTERM.
async fn shutdown_signal() {
    let ctrl_c = async {
        match tokio::signal::ctrl_c().await {
            Ok(()) => {}
            Err(error) => {
                tracing::error!(%error, "failed to listen for ctrl-c");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                let _ = signal.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "failed to listen for sigterm");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }

    tracing::info!("shutdown signal received");
}
