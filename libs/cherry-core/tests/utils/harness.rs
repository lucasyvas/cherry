// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The integration harness: a live app-role pool, the v1 services built over
//! it, and the seeded `cherry` org id.

use cherry_core::db::{OrgId, default_org_id};
use cherry_core::{ServicesArgs, V1Services, create_services};
use cherry_render::AiConfig;
use secrecy::ExposeSecret;
use sqlx::PgPool;

use super::session::Session;

/// A live app-role pool, the v1 services, and the seeded org id.
pub struct Harness {
    /// The app-role pool.
    pub pool: PgPool,
    /// The wired v1 services.
    pub services: V1Services,
    /// The seeded `cherry` organization id.
    pub org: OrgId,
}

impl Harness {
    /// Connect and build the services from the process environment.
    pub async fn new() -> Self {
        let settings: cherry_core::Settings = cherry_core::config::settings().expect("settings");

        let pool = PgPool::connect(settings.database_url().expose_secret())
            .await
            .expect("database connect");

        let services = create_services(
            ServicesArgs {
                encryption_key: settings.encryption_key.clone(),
                ai: AiConfig {
                    base_url: settings.ai_base_url.clone(),
                    api_key: settings.ai_api_key.clone(),
                    model: settings.ai_model.clone(),
                    provider_name: "cherry-test".into(),
                },
                max_attempts: settings.ai_max_attempts,
            },
            pool.clone(),
        )
        .expect("services")
        .v1;

        let org = default_org_id(&pool).await.expect("seeded org");

        Self {
            pool,
            services,
            org,
        }
    }

    /// Open a scoped transaction on the seeded org, wrapped with the services.
    pub async fn session(&self) -> Session<'_> {
        Session::begin(self).await
    }
}
