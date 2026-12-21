// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The e2e harness: a live app-role pool, the real router wrapped in a
//! [`Client`], and every org the harness has minted. A [`Session`] is a client
//! scoped to one freshly created org. Cleanup tombstones each tracked org's
//! subtree on drop.

use cherry_core::db::default_org_id;

use cherry_core::{
    ComponentsId, OrgId, ServicesArgs, V1Services, Version, ViewId, create_services,
    views::ViewLayout,
};

use cherry_render::AiConfig;
use cherry_server::state::AppState;
use secrecy::ExposeSecret;
use serde_json::json;
use sqlx::PgPool;
use std::cell::RefCell;
use std::ops::Deref;
use uuid::Uuid;

use super::client::Client;
use super::fixtures::surface_layout;
use super::purge;

/// A live app-role pool, the composed state, and the orgs it has minted.
pub struct Harness {
    /// The app-role pool.
    pub pool: PgPool,
    /// The org-less client.
    pub client: Client,
    /// The seeded `cherry` organization id.
    pub org: OrgId,
    /// The app-role connection URL, so a test can register a reachable tenant
    /// database.
    pub app_database_url: String,
    /// The composed services, so a test can seed rows the background render
    /// would otherwise write.
    pub services: V1Services,
    created: RefCell<Vec<OrgId>>,
}

impl Harness {
    /// Build the pool, services, and router from the process environment.
    pub async fn new() -> Self {
        let config = cherry_server::settings::load().expect("settings");

        let pool = PgPool::connect(config.core.database_url().expose_secret())
            .await
            .expect("database connect");

        let services = create_services(
            ServicesArgs {
                encryption_key: config.core.encryption_key.clone(),
                ai: AiConfig {
                    base_url: config.core.ai_base_url.clone(),
                    api_key: config.core.ai_api_key.clone(),
                    model: config.core.ai_model.clone(),
                    provider_name: "cherry-test".into(),
                },
                max_attempts: config.core.ai_max_attempts,
            },
            pool.clone(),
        )
        .expect("services")
        .v1;

        let org = default_org_id(&pool).await.expect("seeded org");

        let client = Client::new(cherry_server::router(AppState {
            services: services.clone(),
        }));

        Self {
            pool,
            client,
            org,
            app_database_url: config.core.database_url().expose_secret().to_string(),
            services,
            created: RefCell::new(Vec::new()),
        }
    }

    /// Create a fresh organization and track it for cleanup on drop.
    pub async fn new_org(&self) -> OrgId {
        self.new_org_named(&unique("org")).await
    }

    /// Create an organization with an explicit name and track it for cleanup.
    pub async fn new_org_named(&self, name: &str) -> OrgId {
        let response = self
            .client
            .organizations
            .create(&json!({ "name": name }))
            .send()
            .await;

        let id: OrgId = response.created("id");
        self.created.borrow_mut().push(id);

        id
    }

    /// A client scoped to a freshly created organization.
    pub async fn session(&self) -> Session {
        let org = self.new_org().await;

        Session {
            client: self.client.with_org(org),
            org,
        }
    }

    /// Seed a stored A2UI layout for `view_id`, pinning `query` and a minimal
    /// root `screen` surface to the catalogue's latest version. Stored layouts
    /// are normally written by the background render; seeding one lets the
    /// read path materialize without a provider.
    pub async fn seed_layout(
        &self,
        org: OrgId,
        view_id: ViewId,
        components_id: ComponentsId,
        query: &str,
    ) -> anyhow::Result<()> {
        let version = self
            .services
            .components
            .get_version(None, org, components_id, Version::new(1)?)
            .await?
            .expect("a fresh catalogue has a first version");

        self.services
            .views
            .upsert_layout(
                None,
                org,
                ViewLayout::new(
                    view_id,
                    components_id,
                    version.id,
                    query.to_owned(),
                    surface_layout(),
                ),
            )
            .await?;

        Ok(())
    }

    /// Tombstone every tracked org. Drop cannot await, so teardown blocks the
    /// current worker via [`tokio::task::block_in_place`] and drives the async
    /// deletes on the same runtime (the tests use the multi-thread flavor,
    /// which `block_in_place` requires).
    fn cleanup(&self) {
        let ids: Vec<OrgId> = self.created.borrow().clone();

        if ids.is_empty() {
            return;
        }

        let pool = self.pool.clone();

        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                if let Err(error) = purge::purge(&pool, &ids).await {
                    eprintln!("harness cleanup failed: {error:#}");
                }
            });
        });
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.cleanup();
    }
}

/// A client scoped to one freshly minted org, with the subdomain endpoints
/// available through [`Deref`] (`session.apps.get(id)`).
pub struct Session {
    /// The org-scoped client.
    pub client: Client,
    /// The session's org id.
    pub org: OrgId,
}

impl Deref for Session {
    type Target = Client;

    fn deref(&self) -> &Client {
        &self.client
    }
}

/// A short, globally unique name suffix so separate tests never collide.
fn unique(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}
