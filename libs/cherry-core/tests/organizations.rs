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

use cherry_core::db::Actor;
use cherry_core::organizations::Name;
use cherry_core::{OrgId, Pagination, PrincipalId};
use utils::Harness;

fn system_principal() -> PrincipalId {
    PrincipalId::try_from("00000000-0000-7000-8000-000000000001").unwrap()
}

#[tokio::test]
async fn gets_an_organization() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let org = session.org;
    let services = session.services;
    let tx = &mut session.tx;

    let fetched = services
        .organizations
        .get(Some(&mut tx.as_org()), Actor::System, org)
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
            Actor::System,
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
            Actor::System,
            system_principal(),
            Name::try_from("created-org").unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(created.name, "created-org");
}

#[tokio::test]
async fn pages_organizations_by_id() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let services = session.services;
    let tx = &mut session.tx;

    for suffix in ["a", "b", "c"] {
        services
            .organizations
            .create(
                Some(&mut tx.as_admin()),
                Actor::System,
                system_principal(),
                Name::try_from(format!("page-org-{suffix}")).unwrap(),
            )
            .await
            .unwrap();
    }

    let page = services
        .organizations
        .list(
            Some(&mut tx.as_admin()),
            Actor::System,
            &[],
            Pagination::new(1, None).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(page.items().len(), 1);
    assert!(page.next_cursor().is_some());

    let older: OrgId = page.items()[0].id;

    let next = services
        .organizations
        .list(
            Some(&mut tx.as_admin()),
            Actor::System,
            &[],
            Pagination::new(1, Some(older)).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(next.items().len(), 1);
    assert_ne!(next.items()[0].id, older);
}

#[tokio::test]
async fn lists_only_filtered_organizations() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let services = session.services;
    let tx = &mut session.tx;
    let mut created = Vec::new();

    for suffix in ["filtered-a", "filtered-b", "filtered-c"] {
        let organization = services
            .organizations
            .create(
                Some(&mut tx.as_admin()),
                Actor::System,
                system_principal(),
                Name::try_from(format!("filtered-org-{suffix}")).unwrap(),
            )
            .await
            .unwrap();

        created.push(organization.id);
    }

    let wanted = [created[0], created[2]];

    let page = services
        .organizations
        .list(
            Some(&mut tx.as_admin()),
            Actor::System,
            &wanted,
            Pagination::new(1, None).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(page.items().len(), 1);
    assert_eq!(page.items()[0].id, wanted[1]);

    let next = services
        .organizations
        .list(
            Some(&mut tx.as_admin()),
            Actor::System,
            &wanted,
            Pagination::new(1, Some(page.items()[0].id)).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(next.items().len(), 1);
    assert_eq!(next.items()[0].id, wanted[0]);
    assert!(next.next_cursor().is_none());
}
