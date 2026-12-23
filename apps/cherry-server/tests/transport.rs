// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Transport e2e smoke: request ids and trailing-slash normalization, driven
//! through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::StatusCode;
use utils::Harness;
use uuid::{Uuid, Version};

#[tokio::test(flavor = "multi_thread")]
async fn honors_and_generates_request_ids() {
    let harness = Harness::new().await;

    let response = harness
        .admin_client()
        .get("/health")
        .header("x-request-id", "my-test-id")
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.headers["x-request-id"], "my-test-id");

    let response = harness.admin_client().get("/health").send().await;
    assert_eq!(response.status, StatusCode::OK);

    let generated = response.headers["x-request-id"].to_str().unwrap();
    let id = Uuid::parse_str(generated).unwrap();
    assert_eq!(id.get_version(), Some(Version::SortRand));
}

#[tokio::test(flavor = "multi_thread")]
async fn trims_trailing_slashes() {
    let harness = Harness::new().await;

    let response = harness.admin_client().get("/health/").send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_missing_or_malformed_org_header() {
    let harness = Harness::new().await;

    assert_eq!(
        harness
            .non_admin_client()
            .get("/v1/components")
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );

    assert_eq!(
        harness
            .non_admin_client()
            .get("/v1/components")
            .header("x-organization-id", "not-a-uuid")
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_malformed_path_and_query() {
    let harness = Harness::new().await;
    let session = harness.tenant_session().await;

    assert_eq!(
        session.get("/v1/components/not-a-uuid").send().await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        session
            .components
            .list()
            .query(&[("limit", "0")])
            .send()
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
}
