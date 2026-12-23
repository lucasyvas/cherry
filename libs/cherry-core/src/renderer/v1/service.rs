// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Renderer service: render a view's intent into an A2UI surface + data query,
//! and materialize a stored layout with fresh query data. A catalogue version is always resolved within
//! the app's catalogue, and materialization uses the exact version the layout is
//! pinned to. Rendering writes nothing; materialization runs the stored query
//! fresh.

use cherry_a2ui::{Catalog, RenderedSurface, SurfaceLayout};
use cherry_render::{AiConfig, Cherry, GenerateArgs};
use std::sync::Arc;

use crate::OrgId;
use crate::apps::{App, AppId, AppsService};

use crate::components::{
    ComponentsId, ComponentsService, ComponentsVersion, ComponentsVersionId, Version,
};

use crate::databases::{Connection, DatabasesService};
use crate::db::{Actor, ScopedTx, Tx};
use crate::models::ModelsService;
use crate::renderer::v1::error::RendererError;
use crate::renderer::v1::repository::RendererRepository;
use crate::views::{View, ViewId, ViewsService};

/// A materialization result: the resolved catalogue version metadata and the
/// layout, when the view has one for that version. `layout: None` is not an
/// error — it means no artifact exists for the resolved version.
#[derive(Debug, Clone)]
pub struct Materialized {
    /// The resolved catalogue id, when a version was resolvable.
    pub components_id: Option<ComponentsId>,
    /// The resolved catalogue version id, when one was resolvable.
    pub components_version_id: Option<ComponentsVersionId>,
    /// The resolved per-org version number, when one was resolvable.
    pub version: Option<Version>,
    /// The materialized A2UI surface, absent when the view has no artifact.
    pub layout: Option<RenderedSurface>,
}

/// A render resolved once at request time: everything the engine needs, so the
/// synchronous precheck and the background run share a single resolution (the
/// view/app/version reads and the database + model secret decryptions happen
/// once). Opaque to callers, who only hand it back to
/// [`RendererService::run_render`].
pub struct RenderJob {
    prompt: String,
    components_id: ComponentsId,
    components_version_id: ComponentsVersionId,
    catalogue: Catalog,
    connection: Connection,
    ai: Option<AiConfig>,
}

/// The renderer domain service.
pub struct RendererService {
    views: Arc<ViewsService>,
    apps: Arc<AppsService>,
    components: Arc<ComponentsService>,
    databases: Arc<DatabasesService>,
    models: Arc<ModelsService>,
    repository: RendererRepository,
    cherry: Cherry,
}

impl RendererService {
    /// Build the service over the domain services (whose repositories own the
    /// pool), the renderer's pool-holding repository, and the stateless
    /// render engine.
    pub(crate) fn new(
        views: Arc<ViewsService>,
        apps: Arc<AppsService>,
        components: Arc<ComponentsService>,
        databases: Arc<DatabasesService>,
        models: Arc<ModelsService>,
        repository: RendererRepository,
        cherry: Cherry,
    ) -> Arc<Self> {
        Arc::new(Self {
            views,
            apps,
            components,
            databases,
            models,
            repository,
            cherry,
        })
    }

    /// Resolve everything a render needs, once, at request time: the view/app
    /// must exist and the version must resolve within the app's catalogue. Hand
    /// the result to [`Self::run_render`] — resolution (including the database
    /// and model secret decryptions) is never repeated.
    pub async fn prepare_render(
        &self,
        tx: Option<&mut ScopedTx<'_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        view_id: ViewId,
        version: Option<Version>,
    ) -> Result<RenderJob, RendererError> {
        let mut tx = Tx::scoped(self.repository.pool(), org_id, actor, tx).await?;

        let (view, app) = self
            .resolve_view_and_app(tx.as_scoped(), actor, org_id, app_id, view_id)
            .await?;

        let version = self
            .resolve_version(tx.as_scoped(), actor, org_id, app.components_id, version)
            .await?
            .ok_or_else(|| match version {
                Some(version) => RendererError::VersionNotFound(version),
                None => RendererError::CatalogueEmpty(app.components_id),
            })?;

        let ai = match app.model_id {
            Some(model_id) => Some(
                self.models
                    .ai_config(tx.as_scoped(), actor, org_id, model_id)
                    .await?,
            ),
            None => None,
        };

        let connection = self
            .databases
            .connection(tx.as_scoped(), actor, org_id, view.database_id)
            .await?;

        tx.commit().await?;

        tracing::info!(
            %org_id,
            %app_id,
            %view_id,
            version = version.version.get(),
            "render resolved"
        );

        Ok(RenderJob {
            prompt: view.prompt.as_str().to_owned(),
            components_id: version.components_id,
            components_version_id: version.id,
            catalogue: version.catalogue,
            connection,
            ai,
        })
    }

    /// Run the engine for a prepared render, returning the resolved catalogue,
    /// version, the winning query, and the validated A2UI surface layout.
    pub async fn run_render(
        &self,
        job: RenderJob,
    ) -> Result<(ComponentsId, ComponentsVersionId, String, SurfaceLayout), RendererError> {
        let result = self
            .cherry
            .generate_text(
                job.prompt,
                GenerateArgs {
                    dialect: job.connection.dialect,
                    database_url: job.connection.url,
                    schema: job.connection.schema.to_string(),
                    components: job.catalogue,
                    ai: job.ai,
                },
            )
            .await
            .map_err(RendererError::Render)?;

        Ok((
            job.components_id,
            job.components_version_id,
            result.query,
            result.layout,
        ))
    }

    /// Materialize a view's layout for a version. An explicit version resolves
    /// within the app's catalogue; without one, the newest catalogue version
    /// **that already has a layout** wins, falling back to the catalogue's
    /// latest version when none does. `params` supplies any `{{name}}` query
    /// tokens.
    #[expect(
        clippy::too_many_arguments,
        reason = "request actor plus routing/resource identifiers mirror the scoped call"
    )]
    pub async fn materialize(
        &self,
        tx: Option<&mut ScopedTx<'_>>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        view_id: ViewId,
        version: Option<Version>,
        params: &cherry_render::Params,
    ) -> Result<Materialized, RendererError> {
        let mut tx = Tx::scoped(self.repository.pool(), org_id, actor, tx).await?;

        let (view, app) = self
            .resolve_view_and_app(tx.as_scoped(), actor, org_id, app_id, view_id)
            .await?;

        let (resolved, layout) = match version {
            Some(version) => {
                let resolved = self
                    .resolve_version(
                        tx.as_scoped(),
                        actor,
                        org_id,
                        app.components_id,
                        Some(version),
                    )
                    .await?;

                let layout = match &resolved {
                    Some(resolved) => {
                        self.views
                            .find_layout(
                                Some(&mut tx.as_org()),
                                actor,
                                org_id,
                                view_id,
                                resolved.id,
                            )
                            .await?
                    }

                    None => None,
                };

                (resolved, layout)
            }

            None => match self
                .views
                .latest_layout(Some(&mut tx.as_org()), actor, org_id, view_id)
                .await?
            {
                Some(layout) => {
                    let resolved = self
                        .components
                        .get_version_by_id(
                            Some(&mut tx.as_org()),
                            actor,
                            org_id,
                            layout.components_version_id,
                        )
                        .await?;

                    (resolved, Some(layout))
                }

                None => (
                    self.resolve_version(tx.as_scoped(), actor, org_id, app.components_id, None)
                        .await?,
                    None,
                ),
            },
        };

        let Some(resolved) = resolved else {
            tx.commit().await?;

            return Ok(Materialized {
                components_id: Some(app.components_id),
                components_version_id: None,
                version: None,
                layout: None,
            });
        };

        let Some(layout) = layout else {
            tx.commit().await?;

            return Ok(Materialized {
                components_id: Some(resolved.components_id),
                components_version_id: Some(resolved.id),
                version: Some(resolved.version),
                layout: None,
            });
        };

        let connection = self
            .databases
            .connection(tx.as_scoped(), actor, org_id, view.database_id)
            .await?;

        tx.commit().await?;

        let layout = cherry_render::materialize(
            connection.dialect,
            &connection.url,
            &layout.query,
            &layout.layout,
            &resolved.catalogue,
            params,
        )
        .await
        .map_err(|err| match err {
            cherry_render::Error::UnusedParam { param } => RendererError::UnknownParam { param },
            err => RendererError::Render(err),
        })?;

        Ok(Materialized {
            components_id: Some(resolved.components_id),
            components_version_id: Some(resolved.id),
            version: Some(resolved.version),
            layout: Some(layout),
        })
    }

    /// Load the view and its app on `tx`, mapping absent rows to the
    /// renderer's not-found errors.
    async fn resolve_view_and_app(
        &self,
        tx: &mut ScopedTx<'_>,
        actor: Actor,
        org_id: OrgId,
        app_id: AppId,
        view_id: ViewId,
    ) -> Result<(View, App), RendererError> {
        let view = self
            .views
            .get(Some(&mut tx.as_org()), actor, org_id, app_id, view_id)
            .await?
            .ok_or(RendererError::ViewNotFound)?;

        let app = self
            .apps
            .get(Some(&mut tx.as_org()), actor, org_id, app_id)
            .await?
            .ok_or(RendererError::AppNotFound(app_id))?;

        Ok((view, app))
    }

    /// Resolve a catalogue version within `components_id`: the explicit one, or
    /// the catalogue's latest. `None` means no such version (or none exists).
    async fn resolve_version(
        &self,
        tx: &mut ScopedTx<'_>,
        actor: Actor,
        org_id: OrgId,
        components_id: ComponentsId,
        version: Option<Version>,
    ) -> Result<Option<ComponentsVersion>, RendererError> {
        match version {
            Some(version) => Ok(self
                .components
                .get_version(
                    Some(&mut tx.as_org()),
                    actor,
                    org_id,
                    components_id,
                    version,
                )
                .await?),

            None => Ok(self
                .components
                .latest_version(Some(&mut tx.as_org()), actor, org_id, components_id)
                .await?),
        }
    }
}
