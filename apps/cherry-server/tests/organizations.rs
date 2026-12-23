// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use cherry_core::OrgId;
use serde_json::{Value, json};
use utils::Harness;

#[tokio::test(flavor = "multi_thread")]
async fn gets_an_organization() {
    let harness = Harness::new().await;
    let session = harness.admin_session().await;

    let response = session.organizations.get(session.org).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_an_organization() {
    let harness = Harness::new().await;
    let session = harness.admin_session().await;

    let response = session.organizations.delete(session.org).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_through_organizations() {
    let harness = Harness::new().await;

    for _ in 0..3 {
        harness.admin_create_org().await;
    }

    let mut after: Option<String> = None;
    let mut pages = 0;

    loop {
        let params: Vec<(&str, &str)> = match &after {
            Some(token) => vec![("limit", "1"), ("after", token)],
            None => vec![("limit", "1")],
        };

        let response = harness
            .admin_client()
            .organizations
            .list()
            .query(&params)
            .send()
            .await;

        assert_eq!(response.status, StatusCode::OK);
        pages += 1;

        let body: Value = response.json();

        match body["meta"]["next_cursor"].as_str() {
            Some(token) => after = Some(token.to_string()),
            None => break,
        }

        assert!(pages <= 100, "pagination did not terminate");
    }

    assert!(pages >= 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_malformed_cursor() {
    let harness = Harness::new().await;

    let response = harness
        .admin_client()
        .organizations
        .list()
        .query(&[("after", "not-a-cursor")])
        .send()
        .await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_an_organization() {
    let harness = Harness::new().await;
    let session = harness.admin_session().await;

    let response = session
        .organizations
        .update(session.org, &json!({ "name": "org-renamed" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn returns_not_found_for_an_unknown_organization() {
    let harness = Harness::new().await;

    assert_eq!(
        harness
            .admin_client()
            .organizations
            .get(OrgId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        harness
            .admin_client()
            .organizations
            .update(OrgId::new(), &json!({ "name": "ghost" }))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        harness
            .admin_client()
            .organizations
            .delete(OrgId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_an_organization_without_a_name() {
    let harness = Harness::new().await;

    let response = harness
        .admin_client()
        .organizations
        .create(&json!({}))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_deleting_an_organization_with_dependents() {
    let harness = Harness::new().await;
    let org = harness.admin_create_org().await;
    let scoped = harness.tenant_client(org).await;

    let _: cherry_core::ComponentsId = scoped
        .components
        .create(&utils::catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let response = harness
        .admin_client()
        .organizations
        .delete(org)
        .send()
        .await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}
