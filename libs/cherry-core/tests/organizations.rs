// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations service integration, inside a scoped transaction that is never
//! committed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::organizations::Name;
use utils::Harness;

#[tokio::test]
async fn gets_an_organization() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let fetched = services
        .organizations
        .get(Some(&mut tx.as_org()), org)
        .await
        .unwrap()
        .expect("the seeded org is visible on its own scope");

    assert_eq!(fetched.id, org);
}

#[tokio::test]
async fn renames_an_organization() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let renamed = services
        .organizations
        .update(
            Some(&mut tx.as_org()),
            org,
            Name::try_from("renamed-org").unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(renamed.name, "renamed-org");
}

#[tokio::test]
async fn creates_an_organization_in_admin_scope() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let services = session.services;
    let tx = &mut session.tx;

    let created = services
        .organizations
        .create(
            Some(&mut tx.as_admin()),
            Name::try_from("created-org").unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(created.name, "created-org");
}
