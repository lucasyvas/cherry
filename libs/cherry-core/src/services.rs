// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The services composition root: `create_services` builds the repositories
//! (each owning a pool) and the domain services over them with bootstrap args,
//! for the consuming app to retain in its axum state (`v1.<domain>` — each
//! service held by `Arc`, so cloning the set is a reference-count bump).

use cherry_render::AiConfig;
use sqlx::PgPool;
use std::sync::Arc;

use crate::apps::v1::repository::AppsRepository;
use crate::apps::v1::service::AppsService;
use crate::auth::AuthService;
use crate::auth::v1::repository::AuthRepository;
use crate::components::v1::repository::ComponentsRepository;
use crate::components::v1::service::ComponentsService;
use crate::databases::v1::repository::DatabasesRepository;
use crate::databases::v1::service::DatabasesService;
use crate::models::v1::repository::ModelsRepository;
use crate::models::v1::service::ModelsService;
use crate::organizations::v1::repository::OrganizationsRepository;
use crate::organizations::v1::service::OrganizationsService;
use crate::renderer::RendererError;
use crate::renderer::build_cherry;
use crate::renderer::v1::repository::RendererRepository;
use crate::renderer::v1::service::RendererService;
use crate::secrets::SecretValue;
use crate::secrets::v1::repository::SecretsRepository;
use crate::secrets::v1::service::SecretsService;
use crate::views::v1::repository::ViewsRepository;
use crate::views::v1::service::ViewsService;

/// Bootstrap arguments the consuming app supplies from its config. Boot-env
/// only: tenant inputs (components, database, schema, model) are resolved
/// per render from the view id.
#[derive(Debug, Clone)]
pub struct ServicesArgs {
    /// Encryption key for the secrets store (wrapped at config parse; the
    /// secrets repository owns it).
    pub encryption_key: SecretValue,
    /// The default AI provider configuration (overridden per render by an
    /// app's bound model).
    pub ai: AiConfig,
    /// Validation retries: max attempts (`None` = single attempt).
    pub max_attempts: Option<u8>,
}

/// The built services: `services.v1.<domain>`.
#[derive(Clone)]
pub struct Services {
    /// The versioned domain services.
    pub v1: V1Services,
}

/// The versioned domain services. Each service is held by `Arc` so the set is
/// never cloned wholesale — cloning `V1Services` (into axum state, a handler,
/// or a background task) only bumps reference counts on the same services.
#[derive(Clone)]
pub struct V1Services {
    /// Auth: external-subject resolution, user provisioning, and claims.
    pub auth: Arc<AuthService>,
    /// Organizations: tenant provisioning.
    pub organizations: Arc<OrganizationsService>,
    /// Apps: app lookup, creation, and the model binding.
    pub apps: Arc<AppsService>,
    /// Components: versioned components catalogues.
    pub components: Arc<ComponentsService>,
    /// Databases: an org's reusable database definitions.
    pub databases: Arc<DatabasesService>,
    /// Models: org-scoped AI provider bindings.
    pub models: Arc<ModelsService>,
    /// Secrets: the encrypted credential store (admin-only; no router).
    pub secrets: Arc<SecretsService>,
    /// Views: creation, lookup, and the layout writes a render produces.
    pub views: Arc<ViewsService>,
    /// Renderer: view-id-driven rendering (background, writes layouts only).
    pub renderer: Arc<RendererService>,
}

/// Build the services over the app database pool. Each repository owns a
/// clone of the pool; services are wired over the repositories. The only
/// fallible step is the render-engine construction — a boot-env failure
/// surfaces as the renderer domain's error.
pub fn create_services(args: ServicesArgs, pool: PgPool) -> Result<Services, RendererError> {
    let auth = AuthService::new(AuthRepository::new(pool.clone()));

    let organizations =
        OrganizationsService::new(OrganizationsRepository::new(pool.clone()), auth.clone());

    let secrets = SecretsService::new(SecretsRepository::new(pool.clone(), args.encryption_key));
    let components = ComponentsService::new(ComponentsRepository::new(pool.clone()));
    let databases = DatabasesService::new(DatabasesRepository::new(pool.clone()), secrets.clone());
    let models = ModelsService::new(ModelsRepository::new(pool.clone()), secrets.clone());
    let apps = AppsService::new(AppsRepository::new(pool.clone()));

    let views = ViewsService::new(
        ViewsRepository::new(pool.clone()),
        databases.clone(),
        apps.clone(),
    );

    let cherry = build_cherry(args.ai, args.max_attempts)?;

    let renderer = RendererService::new(
        views.clone(),
        apps.clone(),
        components.clone(),
        databases.clone(),
        models.clone(),
        RendererRepository::new(pool.clone()),
        cherry,
    );

    Ok(Services {
        v1: V1Services {
            auth,
            apps,
            components,
            databases,
            models,
            organizations,
            secrets,
            views,
            renderer,
        },
    })
}
