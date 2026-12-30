// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The e2e harness: a live app-role pool, the real router wrapped in a
//! [`Client`], and every org and dynamic Zitadel machine user the harness has
//! minted. A [`Session`] is a client scoped to one freshly created org.
//! Cleanup tombstones each tracked org's subtree and deletes the dynamic
//! Zitadel machine users on drop.

use cherry_core::db::{Actor, default_org_id};

use cherry_core::{
    ComponentsId, OrgId, ServicesArgs, V1Services, Version, ViewId, create_services,
    views::ViewLayout,
};

use cherry_render::AiConfig;
use cherry_server::api::v1::auth::AuthState;
use cherry_server::state::AppState;
use secrecy::ExposeSecret;
use serde_json::json;
use sqlx::PgPool;
use std::cell::RefCell;
use std::ops::Deref;
use std::sync::Arc;
use uuid::Uuid;

use super::auth::Zitadel;
use super::client::Client;
use super::fixtures::surface_layout;
use super::purge;

/// A dynamically provisioned non-admin principal plus its org-less client.
pub struct HarnessPrincipal {
    /// The org-less client authenticated as this principal.
    pub client: Client,
    /// The external subject (Zitadel machine user id) for grants/assertions.
    pub subject: String,
}

/// A live app-role pool, the composed state, and the orgs and Zitadel machine
/// users it minted.
pub struct Harness {
    /// The app-role pool.
    pub pool: PgPool,
    /// The seeded `cherry` organization id.
    pub org: OrgId,
    /// The app-role connection URL, so a test can register a reachable tenant
    /// database.
    pub app_database_url: String,
    /// The composed services, so a test can seed rows the background render
    /// would otherwise write.
    pub services: V1Services,
    /// The shared auth state.
    pub auth: Arc<AuthState>,
    base_client: Client,
    zitadel: Zitadel,
    admin_token: String,
    non_admin_token: String,
    admin_subject: String,
    non_admin_subject: String,
    created: RefCell<Vec<OrgId>>,
    created_zitadel_users: RefCell<Vec<String>>,
}

impl Harness {
    /// Build the pool, services, real local JWKS auth state, router, and two
    /// dynamic Zitadel identities (admin and non-admin principal).
    ///
    /// Requires `mise run auth:up` (local Zitadel + PAT) and a seeded local
    /// Cherry database.
    pub async fn new() -> Self {
        let config = cherry_server::settings::load().expect("server settings");
        let settings = config.core;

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

        services
            .auth
            .seed_admin(Actor::System, &config.auth.admin_subject)
            .await
            .expect("seed configured admin");

        let auth = AuthState::new(&config.auth, services.auth.clone())
            .await
            .expect("auth state; run 'mise run auth:up' for a reachable local JWKS");

        let zitadel = Zitadel::connect(&config.auth.api_url, &config.auth.audience)
            .expect("local Zitadel fixture; run 'mise run auth:up'");

        let admin = zitadel
            .create_machine_user("test-admin")
            .await
            .expect("provision dynamic admin machine user");

        let admin_subject_value = admin.subject.clone();

        let admin_subject = cherry_core::auth::Subject::try_from(admin_subject_value.as_str())
            .expect("valid dynamic admin subject");

        services
            .auth
            .seed_admin(Actor::System, &admin_subject)
            .await
            .expect("seed dynamic admin");

        let non_admin = zitadel
            .create_machine_user("test-principal")
            .await
            .expect("provision dynamic non-admin machine user");

        let base_client = Client::new(cherry_server::router(AppState {
            services: services.clone(),
            auth: auth.clone(),
        }));

        Self {
            pool,
            org,
            app_database_url: settings.database_url().expose_secret().to_string(),
            services,
            auth,
            base_client,
            zitadel,
            admin_token: admin.token,
            non_admin_token: non_admin.token,
            admin_subject: admin.subject,
            non_admin_subject: non_admin.subject.clone(),
            created: RefCell::new(Vec::new()),
            created_zitadel_users: RefCell::new(vec![admin_subject_value, non_admin.subject]),
        }
    }

    /// An org-less client authenticated as the dynamic admin principal.
    pub fn admin_client(&self) -> Client {
        self.base_client.with_bearer(self.admin_token.clone())
    }

    /// An org-less client authenticated as the dynamic non-admin principal.
    pub fn non_admin_client(&self) -> Client {
        self.base_client.with_bearer(self.non_admin_token.clone())
    }

    /// An org-less client without any Authorization header.
    pub fn anonymous_client(&self) -> Client {
        self.base_client.without_bearer()
    }

    /// The seeded configured admin subject.
    pub fn configured_admin_subject(&self) -> &str {
        self.admin_subject.as_str()
    }

    /// The dynamic non-admin principal's subject.
    pub fn non_admin_subject(&self) -> &str {
        self.non_admin_subject.as_str()
    }

    /// Provision another dynamic non-admin principal and return its client and
    /// subject. Tracked for cleanup on drop.
    pub async fn new_principal(&self) -> HarnessPrincipal {
        let principal = self
            .zitadel
            .create_machine_user("test-principal")
            .await
            .expect("provision dynamic non-admin machine user");

        let subject = principal.subject.clone();

        self.created_zitadel_users
            .borrow_mut()
            .push(subject.clone());

        HarnessPrincipal {
            client: self.base_client.with_bearer(principal.token),
            subject,
        }
    }

    /// Grant `scopes` to the principal for `subject` in `org`, provisioning
    /// the principal when needed.
    pub async fn grant(&self, subject: &str, org: OrgId, scopes: &[cherry_core::Scope]) {
        let subject = cherry_core::auth::Subject::try_from(subject).expect("valid test subject");

        let principal = self
            .services
            .auth
            .resolve(Actor::System, &subject)
            .await
            .expect("resolve principal");

        let scopes: std::collections::HashSet<_> = scopes.iter().copied().collect();

        self.services
            .auth
            .grant_scopes(Actor::System, principal.id(), org, &scopes)
            .await
            .expect("grant scopes");
    }

    /// Create a fresh organization as the admin and track it for cleanup.
    pub async fn admin_create_org(&self) -> OrgId {
        self.admin_create_org_named(&unique("org")).await
    }

    /// Create an organization with an explicit name as the admin and track it
    /// for cleanup.
    pub async fn admin_create_org_named(&self, name: &str) -> OrgId {
        let response = self
            .admin_client()
            .organizations
            .create(&json!({ "name": name }))
            .send()
            .await;

        let id: OrgId = response.created("id");
        self.created.borrow_mut().push(id);

        id
    }

    /// An admin client scoped to a freshly created organization. Use this for
    /// the admin-only organization routes; resource tests should use
    /// [`Self::tenant_session`] so normal scoped grants are exercised.
    pub async fn admin_session(&self) -> Session {
        let org = self.admin_create_org().await;

        Session {
            client: self.admin_client().with_org(org),
            org,
        }
    }

    /// A non-admin client with all scopes granted for `org`. Use this for
    /// tenant-scoped resource operations instead of the super-admin bypass.
    pub async fn tenant_client(&self, org: OrgId) -> Client {
        let scopes: Vec<cherry_core::Scope> = cherry_core::Scope::ALL.into_iter().collect();
        self.grant(self.non_admin_subject(), org, &scopes).await;
        self.non_admin_client().with_org(org)
    }

    /// A tenant-scoped non-admin session for a freshly created organization,
    /// with all scopes granted to its non-admin principal.
    pub async fn tenant_session(&self) -> Session {
        let org = self.admin_create_org().await;
        let client = self.tenant_client(org).await;

        Session { client, org }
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
            .get_version(None, Actor::System, org, components_id, Version::new(1)?)
            .await?
            .expect("a fresh catalogue has a first version");

        self.services
            .views
            .upsert_layout(
                None,
                Actor::System,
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

    /// Tombstone every tracked org and delete every dynamic Zitadel machine
    /// user. Drop
    /// cannot await, so teardown blocks the current worker via
    /// [`tokio::task::block_in_place`] and drives the async deletes on the
    /// same runtime (the tests use the multi-thread flavor, which
    /// `block_in_place` requires).
    fn cleanup(&self) {
        let ids: Vec<OrgId> = self.created.borrow().clone();
        let zitadel_users: Vec<String> = self.created_zitadel_users.borrow().clone();

        if ids.is_empty() && zitadel_users.is_empty() {
            return;
        }

        let pool = self.pool.clone();
        let zitadel = self.zitadel.clone();

        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                if !ids.is_empty()
                    && let Err(error) = purge::purge(&pool, &ids).await
                {
                    eprintln!("harness cleanup failed: {error:#}");
                }

                for user_id in zitadel_users {
                    if let Err(error) = zitadel.delete_machine_user(&user_id).await {
                        eprintln!("harness Zitadel cleanup failed for {user_id}: {error:#}");
                    }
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
