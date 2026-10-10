// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Transport e2e smoke: request ids, trailing-slash normalization, and CORS,
//! driven through the real router.

#![allow(clippy::unwrap_used, reason = "e2e test assertions")]

mod utils;

use axum::http::{Method, StatusCode, header};
use utils::Harness;
use uuid::{Uuid, Version};

#[tokio::test(flavor = "multi_thread")]
async fn honors_and_generates_request_ids() {
    let harness = Harness::new().await;

    let response = harness
        .client
        .get("/health")
        .header("x-request-id", "my-test-id")
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.headers["x-request-id"], "my-test-id");

    let response = harness.client.get("/health").send().await;
    assert_eq!(response.status, StatusCode::OK);

    let generated = response.headers["x-request-id"].to_str().unwrap();
    let id = Uuid::parse_str(generated).unwrap();
    assert_eq!(id.get_version(), Some(Version::SortRand));
}

#[tokio::test(flavor = "multi_thread")]
async fn trims_trailing_slashes() {
    let harness = Harness::new().await;

    let response = harness.client.get("/health/").send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn cors_is_permissive() {
    let harness = Harness::new().await;

    let preflight = harness
        .client
        .request(Method::OPTIONS, "/v1/databases")
        .header(header::ORIGIN.as_str(), "http://example.com")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD.as_str(), "POST")
        .header(
            header::ACCESS_CONTROL_REQUEST_HEADERS.as_str(),
            "x-organization-id",
        )
        .send()
        .await;

    assert!(preflight.status.is_success());
    assert_eq!(preflight.headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");

    let actual = harness
        .client
        .get("/v1/databases")
        .header(header::ORIGIN.as_str(), "http://example.com")
        .send()
        .await;

    assert_eq!(actual.headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
}
