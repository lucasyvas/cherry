// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `/v1` HTTP API: bearer authentication, response envelopes, and domain
//! routes.

pub mod auth;
pub(crate) mod extractors;
mod routes;

pub mod responses;

use axum::Router;
use cherry_core::V1Services;
use std::sync::Arc;

use crate::api::v1::auth::AuthState;

/// The v1 OpenAPI document; operation paths are relative to the `/v1` mount.
#[cfg(feature = "openapi")]
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(
        routes::organizations::create_organization,
        routes::organizations::list_organizations,
        routes::organizations::get_organization,
        routes::organizations::update_organization,
        routes::organizations::delete_organization,
        routes::auth::me,
        routes::auth::scopes,
        routes::auth::create_client,
        routes::databases::register_database,
        routes::databases::list_databases,
        routes::databases::get_database,
        routes::databases::update_database,
        routes::databases::delete_database,
        routes::models::create_model,
        routes::models::list_models,
        routes::models::get_model,
        routes::models::update_model,
        routes::models::delete_model,
        routes::components::create_components,
        routes::components::list_components,
        routes::components::get_components,
        routes::components::update_components,
        routes::components::delete_components,
        routes::components::create_version,
        routes::components::list_versions,
        routes::components::get_version,
        routes::components::delete_version,
        routes::apps::create_app,
        routes::apps::list_apps,
        routes::apps::get_app,
        routes::apps::update_app,
        routes::apps::delete_app,
        routes::apps::views::list_views,
        routes::apps::views::create_view,
        routes::apps::views::get_view,
        routes::apps::views::get_view_version,
        routes::apps::views::update_view,
        routes::apps::views::delete_view,
        routes::apps::views::render_view,
        routes::apps::views::render_view_version
    ),
    components(schemas(
        cherry_core::Organization,
        cherry_core::OrgId,
        routes::auth::AuthMeResponse,
        routes::auth::ScopeInfo,
        routes::auth::CreateClientRequest,
        cherry_core::AccessibleOrganization,
        cherry_core::Client,
        crate::api::v1::responses::DataResponse<routes::auth::AuthMeResponse>,
        crate::api::v1::responses::DataResponse<cherry_core::Client>,
        cherry_core::organizations::Name,
        cherry_core::Cursor,
        crate::api::v1::responses::DataResponse<cherry_core::Organization>,
        crate::api::v1::responses::ListResponse<cherry_core::Organization>,
        crate::api::v1::responses::DataResponse<crate::api::v1::responses::StatusResponse>,
        crate::api::v1::responses::ErrorResponse,
        crate::api::v1::responses::ErrorBody,
        crate::api::v1::responses::ListMeta,
        routes::organizations::OrganizationPayload,
        cherry_core::Database,
        cherry_core::DatabaseId,
        cherry_core::databases::Name,
        cherry_core::databases::Schema,
        cherry_render::Dialect,
        crate::api::v1::responses::DataResponse<cherry_core::Database>,
        crate::api::v1::responses::ListResponse<cherry_core::Database>,
        routes::databases::RegisterDatabase,
        routes::databases::UpdateDatabase,
        cherry_core::Model,
        cherry_core::ModelId,
        cherry_core::ModelName,
        cherry_core::OpenAiUrl,
        crate::api::v1::responses::DataResponse<cherry_core::Model>,
        crate::api::v1::responses::ListResponse<cherry_core::Model>,
        routes::models::ModelPayload,
        routes::models::UpdateModel,
        cherry_core::Components,
        cherry_core::ComponentsId,
        cherry_core::ComponentsVersion,
        cherry_core::ComponentsVersionId,
        cherry_core::components::Name,
        cherry_core::Version,
        crate::api::v1::responses::DataResponse<cherry_core::ComponentsVersion>,
        crate::api::v1::responses::ListResponse<cherry_core::Components>,
        crate::api::v1::responses::ListResponse<cherry_core::ComponentsVersion>,
        routes::components::CreateComponents,
        routes::components::CreateComponentsVersion,
        routes::components::UpdateComponents,
        cherry_core::App,
        cherry_core::AppId,
        cherry_core::apps::Name,
        cherry_core::View,
        cherry_core::ViewId,
        cherry_core::PromptText,
        crate::api::v1::responses::DataResponse<cherry_core::App>,
        crate::api::v1::responses::ListResponse<cherry_core::App>,
        crate::api::v1::responses::DataResponse<cherry_core::View>,
        routes::apps::views::ViewResponse,
        crate::api::v1::responses::DataResponse<routes::apps::views::ViewResponse>,
        routes::apps::CreateApp,
        routes::apps::UpdateApp,
        routes::apps::views::CreateView,
        routes::apps::views::UpdateView
    )),
    tags(
        (name = "Organizations", description = "The header organization (a tenant)."),
        (name = "Authentication", description = "The bearer token's resolved Cherry principal."),
        (name = "Databases", description = "An org's database definitions."),
        (name = "AI Models", description = "An org's AI provider bindings."),
        (name = "Components", description = "An org's components catalogues and their append-only versions."),
        (name = "Apps", description = "An org's apps, each born bound to a components catalogue."),
        (name = "Views", description = "An app's saved views and their version-pinned layouts.")
    )
)]
pub struct ApiDocV1;

/// Build the `/v1` router with bearer authentication applied to every route.
pub fn router(auth: Arc<AuthState>) -> Router<V1Services> {
    Router::new().nest(
        "/v1",
        Router::new()
            .merge(routes::apps())
            .merge(routes::auth())
            .merge(routes::databases())
            .merge(routes::components())
            .merge(routes::models())
            .merge(routes::organizations())
            .layer(axum::middleware::from_fn_with_state(
                auth,
                crate::api::v1::auth::require_auth,
            )),
    )
}
