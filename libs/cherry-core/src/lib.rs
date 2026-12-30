// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! # cherry-core
//!
//! The shared application layer behind the app's binary.
//! Each domain lives under `{domain}/v1/` and owns its schema
//! (entities + column consts), model (API-facing conversions), error
//! (`thiserror` enum), repository, and service. The scoped-transaction
//! machinery applies the RLS session variables, and the secrets store holds
//! encrypted credentials.
//!
//! cherry-core **stops at the service layer** — routers are a server concern.
//! The consuming app builds the services via [`create_services`] and retains
//! the v1 services (each held by `Arc` in [`V1Services`]) in its axum state.

pub mod apps;
pub mod auth;
#[cfg(feature = "cli")]
pub mod cli;
pub mod components;
pub mod config;
pub mod databases;
pub mod db;
pub mod error;
pub mod mail;
pub mod migrate;
pub mod models;
pub mod organizations;
pub mod pagination;
pub mod renderer;
pub mod secrets;
pub mod services;
pub mod utils;
pub mod views;

pub use apps::{App, AppId, AppsError};

pub use auth::{
    AccessDenied, AccessibleOrganization, AuthError, AuthService, AuthenticatedPrincipal,
    AuthorizationError, Client, ClientId, ClientName, ORG_ADMIN_POLICY_NAME, OrgAccess,
    POLICY_DOCUMENT_FIELD_SCOPES, POLICY_DOCUMENT_FIELD_TYPE, POLICY_DOCUMENT_FIELD_VERSION,
    POLICY_DOCUMENT_TYPE_ORG_ADMIN, POLICY_DOCUMENT_TYPE_SCOPES, POLICY_DOCUMENT_VERSION,
    PolicyDocument, PolicyId, PrincipalClaims, PrincipalId, Scope, Subject,
};

pub use cherry_render::{RenderedSurface, SurfaceLayout};

pub use components::{
    Components, ComponentsError, ComponentsId, ComponentsVersion, ComponentsVersionId,
    InvalidVersion, Version,
};

pub use config::{AdminSettings, Settings};
pub use databases::{Database, DatabaseId, DatabasesError};
pub use db::{Actor, AdminTx, OrgId, OrgTx, ScopedTx};
pub use models::{Model, ModelId, ModelName, ModelsError, OpenAiUrl};
pub use organizations::{Organization, OrganizationsError};
pub use pagination::{Cursor, CursorError, Keyset, Page, Pagination};

pub use renderer::{
    Materialized, RenderJob, RendererError, RendererRepository, RendererService, build_cherry,
};

pub use secrets::{Name, Secret, SecretId, SecretValue, SecretsError, SecretsService};
pub use services::{Services, ServicesArgs, V1Services, create_services};
pub use views::{PromptText, View, ViewId, ViewsError};
