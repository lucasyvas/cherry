// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps service integration, inside a scoped transaction that is never
//! committed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::apps::Name as AppName;
use cherry_core::{AppId, AppsError, ComponentsId};
use utils::Harness;

#[tokio::test]
async fn creates_an_app() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    let app = session.apps().create_app(catalogue.components_id).await;

    assert_eq!(app.components_id, catalogue.components_id);
}

#[tokio::test]
async fn updates_an_app_name() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let catalogue = session.components().create_catalogue().await;
    let app = session.apps().create_app(catalogue.components_id).await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let renamed = services
        .apps
        .update(
            Some(&mut tx.as_org()),
            org,
            app.id,
            Some(AppName::try_from("renamed-app").unwrap()),
            None,
        )
        .await
        .unwrap();

    assert_eq!(renamed.name, "renamed-app");
    assert_eq!(renamed.components_id, catalogue.components_id);
}

#[tokio::test]
async fn rejects_creating_an_app_for_a_missing_catalogue() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let missing = ComponentsId::new();

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let error = services
        .apps
        .create(
            Some(&mut tx.as_org()),
            org,
            AppId::new(),
            AppName::try_from("orphan-app").unwrap(),
            missing,
        )
        .await;

    assert!(matches!(error, Err(AppsError::ComponentsNotFound(id)) if id == missing));
}
