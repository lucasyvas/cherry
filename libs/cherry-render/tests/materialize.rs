// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Materialization integration: the stored, read-only query is run against the
//! live cherry database and its single JSON text column parsed into a
//! catalogue-checked node tree.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

use cherry_render::{Catalogue, Dialect, Error, Params, materialize};
use secrecy::SecretString;

/// The app-role connection URL, assembled from the process environment.
fn database_url() -> SecretString {
    format!(
        "postgres://{}:{}@{}:{}/{}",
        std::env::var("CHERRY_PG_USERNAME").expect("CHERRY_PG_USERNAME"),
        std::env::var("CHERRY_PG_PASSWORD").expect("CHERRY_PG_PASSWORD"),
        std::env::var("CHERRY_PG_HOST").expect("CHERRY_PG_HOST"),
        std::env::var("CHERRY_PG_PORT").expect("CHERRY_PG_PORT"),
        std::env::var("CHERRY_PG_DATABASE").expect("CHERRY_PG_DATABASE"),
    )
    .into()
}

/// A catalogue with a single `box` component.
fn catalogue() -> Catalogue {
    Catalogue::parse(&serde_json::json!({
        "schemaVersion": "1",
        "components": { "box": { "description": "test box" } }
    }))
    .expect("catalogue")
}

#[tokio::test]
async fn materializes_a_single_json_text_column() {
    let node = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT json_build_object('type', 'box')::text",
        &catalogue(),
        &Params::new(),
    )
    .await
    .unwrap();

    assert_eq!(node.components.as_str(), "box");
}

#[tokio::test]
async fn rejects_a_non_select_query() {
    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "DELETE FROM cherry.users",
        &catalogue(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::Tool(_))));
}

#[tokio::test]
async fn rejects_a_result_that_is_not_one_json_text_column() {
    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT 1",
        &catalogue(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::Tool(_))));
}

#[tokio::test]
async fn rejects_an_unreachable_database() {
    let error = materialize(
        Dialect::Postgres,
        &"postgres://user:pass@127.0.0.1:1/cherry".to_owned().into(),
        "SELECT json_build_object('type', 'box')::text",
        &catalogue(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::Tool(_))));
}

#[tokio::test]
async fn rejects_a_supplied_but_unbound_parameter() {
    let params = Params::from([("missing".to_owned(), "1".to_owned())]);

    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT json_build_object('type', 'box')::text",
        &catalogue(),
        &params,
    )
    .await;

    assert!(matches!(error, Err(Error::UnusedParam { param }) if param == "missing"));
}

#[tokio::test]
async fn rejects_a_result_with_no_rows() {
    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT json_build_object('type', 'box')::text WHERE false",
        &catalogue(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::Tool(_))));
}

#[tokio::test]
async fn rejects_a_result_with_more_than_one_column() {
    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT 1, 2",
        &catalogue(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::Tool(_))));
}
