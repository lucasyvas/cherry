// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations e2e smoke: status codes through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use serde_json::Value;
use utils::Harness;

#[tokio::test(flavor = "multi_thread")]
async fn gets_an_organization() {
    let harness = Harness::new().await;
    let session = harness.session().await;

    let response = session.organizations.get(session.org).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_an_organization() {
    let harness = Harness::new().await;
    let session = harness.session().await;

    let response = session.organizations.delete(session.org).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_through_organizations() {
    let harness = Harness::new().await;

    for _ in 0..3 {
        harness.new_org().await;
    }

    let mut after: Option<String> = None;
    let mut pages = 0;

    loop {
        let params: Vec<(&str, &str)> = match &after {
            Some(token) => vec![("limit", "1"), ("after", token)],
            None => vec![("limit", "1")],
        };

        let response = harness
            .client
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
        .client
        .organizations
        .list()
        .query(&[("after", "not-a-cursor")])
        .send()
        .await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}
