// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Renderer service integration, inside a scoped transaction that is never
//! committed. Only the resolution and read paths are exercised here — the
//! engine itself (`run_render`) needs a live provider.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::db::Actor;
use cherry_core::{RendererError, Version};
use cherry_render::Params;
use utils::{Harness, surface_layout};

#[tokio::test]
async fn prepares_a_render_job() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;
    let model = session.models().create_model().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .apps
        .update(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            fixture.app.id,
            None,
            Some(model.id),
        )
        .await
        .unwrap();

    let job = services
        .renderer
        .prepare_render(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            None,
        )
        .await;

    assert!(job.is_ok());
}

#[tokio::test]
async fn prepares_a_render_job_without_a_bound_model() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let job = services
        .renderer
        .prepare_render(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            None,
        )
        .await;

    assert!(job.is_ok());
}

#[tokio::test]
async fn rejects_a_missing_explicit_version() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let error = services
        .renderer
        .prepare_render(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            Some(Version::new(99).unwrap()),
        )
        .await;

    assert!(matches!(error, Err(RendererError::VersionNotFound(_))));
}

#[tokio::test]
async fn materializes_a_view_without_a_layout() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let materialized = services
        .renderer
        .materialize(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            None,
            &Params::new(),
        )
        .await
        .unwrap();

    assert_eq!(
        materialized.components_id,
        Some(fixture.catalogue.components_id)
    );
    assert_eq!(
        materialized.components_version_id,
        Some(fixture.catalogue.id)
    );
    assert!(materialized.layout.is_none());
}

#[tokio::test]
async fn materializes_an_unknown_explicit_version_as_no_layout() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let materialized = services
        .renderer
        .materialize(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            Some(Version::new(99).unwrap()),
            &Params::new(),
        )
        .await
        .unwrap();

    assert_eq!(
        materialized.components_id,
        Some(fixture.catalogue.components_id)
    );
    assert!(materialized.components_version_id.is_none());
    assert!(materialized.layout.is_none());
}

#[tokio::test]
async fn a_stored_layout_that_cannot_run_is_a_render_error() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .views
        .upsert_layout(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            cherry_core::views::ViewLayout::new(
                fixture.view.id,
                fixture.catalogue.components_id,
                fixture.catalogue.id,
                "SELECT 1".to_owned(),
                surface_layout(),
            ),
        )
        .await
        .unwrap();

    let error = services
        .renderer
        .materialize(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            Some(fixture.catalogue.version),
            &Params::new(),
        )
        .await;

    assert!(matches!(error, Err(RendererError::Render(_))));
}

#[tokio::test]
async fn an_unused_supplied_param_is_rejected() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let fixture = session.renderable_view().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    services
        .views
        .upsert_layout(
            Some(&mut tx.as_org()),
            Actor::System,
            org,
            cherry_core::views::ViewLayout::new(
                fixture.view.id,
                fixture.catalogue.components_id,
                fixture.catalogue.id,
                "SELECT 1".to_owned(),
                surface_layout(),
            ),
        )
        .await
        .unwrap();

    let request = Params::from([("unused".to_owned(), "1".to_owned())]);

    let error = services
        .renderer
        .materialize(
            Some(tx.as_scoped()),
            Actor::System,
            org,
            fixture.app.id,
            fixture.view.id,
            Some(fixture.catalogue.version),
            &request,
        )
        .await;

    assert!(matches!(error, Err(RendererError::UnknownParam { .. })));
}
