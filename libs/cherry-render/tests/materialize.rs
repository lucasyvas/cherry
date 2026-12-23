// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Materialization integration: the stored A2UI surface plus the read-only
//! query's single JSON text column compose a complete rendered surface.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

use cherry_render::{Catalog, Dialect, Error, Params, SurfaceLayout, materialize};
use secrecy::SecretString;
use serde_json::json;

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

/// An A2UI catalog with `screen` and `text`.
fn catalog() -> Catalog {
    Catalog::parse(&json!({
        "protocolVersion": "1.0",
        "catalogId": "urn:cherry:catalog:test",
        "components": {
            "screen": {
                "type": "object",
                "allowedParents": ["Surface"],
                "properties": {
                    "component": { "const": "screen" },
                    "children": { "$ref": "https://a2ui.org/specification/v1_0/common_types.json#/$defs/ChildList" }
                },
                "required": ["component"],
                "additionalProperties": false
            },
            "text": {
                "type": "object",
                "properties": {
                    "component": { "const": "text" },
                    "text": { "$ref": "https://a2ui.org/specification/v1_0/common_types.json#/$defs/DynamicString" }
                },
                "required": ["component", "text"],
                "additionalProperties": false
            }
        }
    }))
    .expect("catalog")
}

/// A surface with a root screen and a data-bound text child.
fn layout() -> SurfaceLayout {
    catalog()
        .parse_surface(json!({
            "components": [
                { "id": "root", "component": "screen", "children": ["message"] },
                { "id": "message", "component": "text", "text": { "@path": "/data/message" } }
            ]
        }))
        .expect("surface")
}

#[tokio::test]
async fn materializes_data_into_a_rendered_surface() {
    let surface = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT json_build_object('message', 'hi')::text",
        &layout(),
        &catalog(),
        &Params::new(),
    )
    .await
    .unwrap();

    assert_eq!(surface.catalog_id, "urn:cherry:catalog:test");
    assert_eq!(surface.components.len(), 2);
    assert_eq!(surface.data_model["data"]["message"], json!("hi"));
}

#[tokio::test]
async fn rejects_a_non_select_query() {
    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "DELETE FROM cherry.principals",
        &layout(),
        &catalog(),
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
        &layout(),
        &catalog(),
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
        "SELECT json_build_object('message', 'hi')::text",
        &layout(),
        &catalog(),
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
        "SELECT json_build_object('message', 'hi')::text",
        &layout(),
        &catalog(),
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
        "SELECT json_build_object('message', 'hi')::text WHERE false",
        &layout(),
        &catalog(),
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
        &layout(),
        &catalog(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::Tool(_))));
}

#[tokio::test]
async fn rejects_a_stored_surface_that_violates_its_pinned_catalog() {
    let invalid = SurfaceLayout {
        components: vec![json!({ "id": "root", "component": "ghost" })],
        data_model: None,
    };

    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT json_build_object('message', 'hi')::text",
        &invalid,
        &catalog(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::A2ui(_))));
}

#[tokio::test]
async fn rejects_a_query_that_fails_at_execution_time() {
    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT * FROM cherry.missing_table_for_materialize_test",
        &layout(),
        &catalog(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::Tool(_))));
}

#[tokio::test]
async fn rejects_a_stored_non_object_ui_data_model() {
    let mut surface = layout();

    surface.data_model = Some(
        json!({ "ui": "not-an-object" })
            .as_object()
            .unwrap()
            .clone(),
    );

    let error = materialize(
        Dialect::Postgres,
        &database_url(),
        "SELECT json_build_object('message', 'hi')::text",
        &surface,
        &catalog(),
        &Params::new(),
    )
    .await;

    assert!(matches!(error, Err(Error::A2ui(_))));
}
