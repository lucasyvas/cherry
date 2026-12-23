// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! OpenAPI documentation: every API version's operations aggregated into one
//! document and served as a Scalar UI at `/api/docs`.
//!
//! Each version owns an `ApiDoc` derive (paths relative to its mount); this
//! module nests them under their prefixes so the UI shows a single tree of
//! every version. The compile-time `openapi` feature (default on) gates the
//! whole module, so a release build can drop it with `--no-default-features`.

use axum::Router;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_scalar::{Scalar, Servable};

use super::v1;

/// The aggregated document: all API versions, one view.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Cherry API",
        description = "Server-driven UI compiler: manage organizations, databases, components catalogues, models, apps, and views.",
        license(name = "AGPL-3.0-or-later"),
    ),
    nest((path = "/v1", api = v1::ApiDocV1)),
    modifiers(&SecurityAddon),
    security(("bearer_auth" = []))
)]
pub struct ApiDoc;

struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = &mut openapi.components {
            components.add_security_scheme(
                "bearer_auth",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("JWT")
                        .description(Some(
                            "Access token from the configured identity provider. Send it as `Authorization: Bearer <token>`.",
                        ))
                        .build(),
                ),
            );
        }
    }
}

const HTML: &str = include_str!("docs/scalar.html");

/// Mount the Scalar UI (with the embedded spec) at `/api/docs`.
pub fn router() -> Router {
    Router::new().merge(Scalar::with_url("/api/docs", ApiDoc::openapi()).custom_html(HTML))
}
