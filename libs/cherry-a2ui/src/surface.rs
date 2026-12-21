// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A2UI v1.0 surface documents: the complete generated component graph plus
//! Cherry's data-model composition and wire-message assembly.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::{A2UI_PROTOCOL_VERSION, Catalog};
use crate::error::Error;

/// A complete A2UI surface layout: a flat component graph rooted at `root`,
/// plus optional static data-model defaults. The query result is mounted at
/// `/data` during materialization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SurfaceLayout {
    /// The flat list of A2UI components.
    pub components: Vec<Value>,
    /// Static data-model defaults generated with the layout, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_model: Option<Map<String, Value>>,
}

impl SurfaceLayout {
    /// The generated component graph.
    pub fn components(&self) -> &[Value] {
        &self.components
    }

    /// The static data-model defaults, if any.
    pub fn data_model(&self) -> Option<&Map<String, Value>> {
        self.data_model.as_ref()
    }

    /// The distinct query parameters selected by `filter` components, sorted
    /// by name.
    pub fn query_params(&self) -> Vec<String> {
        let mut params = BTreeSet::new();

        for component in &self.components {
            if component.get("component").and_then(Value::as_str) != Some("filter") {
                continue;
            }

            if let Some(param) = component.get("param").and_then(Value::as_str) {
                params.insert(param.to_owned());
            }
        }

        params.into_iter().collect()
    }

    /// Compose the surface's render-time data model: the stored static
    /// defaults, the query result mounted at `/data`, and the current filter
    /// values mounted at `/ui/<name>`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidSurface`] if the stored `ui` value is not an
    /// object, and [`Error::InvalidParamValue`] if a request value cannot be
    /// parsed as its declared type.
    pub fn compose_data_model(
        &self,
        catalog: &Catalog,
        query_data: Option<Value>,
        params: &BTreeMap<String, String>,
    ) -> Result<Map<String, Value>, Error> {
        let mut model = self.data_model.clone().unwrap_or_default();

        if let Some(data) = query_data {
            model.insert("data".to_owned(), data);
        }

        let ui = model
            .entry("ui".to_owned())
            .or_insert_with(|| Value::Object(Map::new()));

        let ui_object = ui.as_object_mut().ok_or_else(|| Error::InvalidSurface {
            detail: "`dataModel.ui` must be an object".into(),
        })?;

        for (name, definition) in catalog.params() {
            let value = definition
                .ui_value(name, params.get(name).map(String::as_str))
                .map_err(|detail| Error::InvalidParamValue {
                    param: name.clone(),
                    detail,
                })?;

            ui_object.insert(name.clone(), value);
        }

        Ok(model)
    }
}

/// A materialized A2UI surface ready to be wrapped in wire messages. It pairs
/// the pinned catalog's id with the validated component graph and data model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedSurface {
    /// The pinned catalog identifier.
    pub catalog_id: String,
    /// The flat A2UI component graph.
    pub components: Vec<Value>,
    /// The resolved surface data model.
    pub data_model: Map<String, Value>,
}

impl RenderedSurface {
    /// Build a rendered surface from its parts.
    pub fn new(
        catalog_id: impl Into<String>,
        components: Vec<Value>,
        data_model: Map<String, Value>,
    ) -> Self {
        Self {
            catalog_id: catalog_id.into(),
            components,
            data_model,
        }
    }

    /// Wrap this surface in A2UI v1.0 `createSurface` messages for a fresh
    /// stateless renderer session. v1.0 allows initial components and data to
    /// be inlined, so a complete snapshot is one message.
    pub fn messages(&self, surface_id: &str) -> Vec<Value> {
        vec![json!({
            "version": A2UI_PROTOCOL_VERSION,
            "createSurface": {
                "surfaceId": surface_id,
                "catalogId": self.catalog_id,
                "components": self.components,
                "dataModel": self.data_model,
            }
        })]
    }
}

/// The JSON Schema handed to the structured-output model for a generated
/// surface. It intentionally stays generic about component props; the catalog
/// validator is the authority for component names and props. It does steer the
/// model toward valid A2UI component ids, since kebab-case ids are a common
/// failure mode.
pub fn output_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "A2UI v1.0 surface",
        "type": "object",
        "required": ["components"],
        "additionalProperties": false,
        "properties": {
            "components": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "required": ["id", "component"],
                    "properties": {
                        "id": {
                            "type": "string",
                            "pattern": "^[A-Za-z_][A-Za-z0-9_]*$"
                        },
                        "component": { "type": "string" }
                    }
                }
            },
            "dataModel": { "type": "object" }
        }
    })
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    fn catalog() -> Catalog {
        Catalog::parse(&json!({
            "protocolVersion": "1.0",
            "catalogId": "urn:cherry:catalog:test",
            "components": {
                "screen": {
                    "type": "object",
                    "properties": { "component": { "const": "screen" } },
                    "required": ["component"]
                }
            },
            "metadata": {
                "extensions": {
                    "cherryQueryParams": {
                        "search": { "description": "search", "type": "string", "default": "" }
                    }
                }
            }
        }))
        .unwrap()
    }

    #[test]
    fn output_schema_guides_component_ids() {
        let schema = output_schema();
        let validator = jsonschema::validator_for(&schema).unwrap();

        assert!(validator.is_valid(&json!({
            "components": [{ "id": "customersTable", "component": "table" }]
        })));

        assert!(!validator.is_valid(&json!({
            "components": [{ "id": "customers-table", "component": "table" }]
        })));
    }

    #[test]
    fn composes_query_data_and_ui_state() {
        let layout = SurfaceLayout {
            components: vec![json!({ "id": "root", "component": "screen" })],
            data_model: Some(
                json!({ "ui": { "search": "" }, "static": true })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        };

        let params = BTreeMap::from([("search".to_owned(), "rent".to_owned())]);

        let model = layout
            .compose_data_model(&catalog(), Some(json!({ "total": 42 })), &params)
            .unwrap();

        assert_eq!(model["data"]["total"], json!(42));
        assert_eq!(model["ui"]["search"], json!("rent"));
        assert_eq!(model["static"], json!(true));
    }

    #[test]
    fn wraps_a_surface_in_a_create_surface_message() {
        let surface = RenderedSurface::new(
            "urn:cherry:catalog:test",
            vec![json!({ "id": "root", "component": "screen" })],
            Map::from_iter([("data".to_owned(), json!({}))]),
        );

        let messages = surface.messages("view-1");

        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["version"], "1.0");
        assert_eq!(messages[0]["createSurface"]["surfaceId"], "view-1");

        assert_eq!(
            messages[0]["createSurface"]["catalogId"],
            "urn:cherry:catalog:test"
        );
    }

    #[test]
    fn reports_accessors_and_distinct_filter_params() {
        let layout = SurfaceLayout {
            components: vec![
                json!({ "id": "root", "component": "screen" }),
                json!({ "id": "a", "component": "filter", "param": "status" }),
                json!({ "id": "b", "component": "filter", "param": "search" }),
                json!({ "id": "c", "component": "filter", "param": "status" }),
                json!({ "id": "d", "component": "filter" }),
                json!({ "id": "e", "component": "text", "param": "ignored" }),
            ],
            data_model: None,
        };

        assert_eq!(layout.components().len(), 6);
        assert_eq!(layout.data_model(), None);

        assert_eq!(
            layout.query_params(),
            vec!["search".to_owned(), "status".to_owned()]
        );
    }

    #[test]
    fn composes_defaults_and_reports_invalid_ui_state() {
        let catalog = catalog();

        let layout = SurfaceLayout {
            components: Vec::new(),
            data_model: None,
        };

        let model = layout
            .compose_data_model(&catalog, None, &BTreeMap::new())
            .unwrap();

        assert_eq!(model["ui"]["search"], json!(""));

        let invalid_value = layout.compose_data_model(
            &catalog,
            None,
            &BTreeMap::from([("search".to_owned(), "x".to_owned())]),
        );

        assert!(invalid_value.is_ok());

        let mut bad_ui = SurfaceLayout {
            components: Vec::new(),
            data_model: Some(
                json!({ "ui": "not-an-object" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        };

        assert!(matches!(
            bad_ui.compose_data_model(&catalog, None, &BTreeMap::new()),
            Err(Error::InvalidSurface { .. })
        ));

        // A numeric parameter rejects a non-numeric request value.
        let numeric = Catalog::parse(&json!({
            "protocolVersion": "1.0",
            "catalogId": "urn:cherry:catalog:test",
            "components": {
                "screen": {
                    "type": "object",
                    "properties": { "component": { "const": "screen" } },
                    "required": ["component"]
                }
            },
            "metadata": {
                "extensions": {
                    "cherryQueryParams": {
                        "limit": { "description": "limit", "type": "number" }
                    }
                }
            }
        }))
        .unwrap();

        bad_ui.data_model = None;

        assert!(matches!(
            bad_ui.compose_data_model(
                &numeric,
                None,
                &BTreeMap::from([("limit".to_owned(), "nope".to_owned())])
            ),
            Err(Error::InvalidParamValue { .. })
        ));
    }

    #[test]
    fn ignores_malformed_components_and_filter_params_in_query_params() {
        let layout = SurfaceLayout {
            components: vec![
                json!("not-an-object"),
                json!(42),
                json!({ "component": "filter", "param": 7 }),
                json!({ "id": "f", "component": "filter", "param": "search" }),
            ],
            data_model: None,
        };

        assert_eq!(layout.query_params(), vec!["search".to_owned()]);
    }

    #[test]
    fn composes_without_query_data_or_declared_params() {
        let catalog = Catalog::parse(&json!({
            "protocolVersion": "1.0",
            "catalogId": "urn:cherry:catalog:test",
            "components": {
                "screen": {
                    "type": "object",
                    "properties": { "component": { "const": "screen" } },
                    "required": ["component"]
                }
            }
        }))
        .unwrap();

        let layout = SurfaceLayout {
            components: Vec::new(),
            data_model: Some(
                json!({ "ui": { "existing": true }, "static": "value" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        };

        assert_eq!(
            layout.data_model().unwrap().get("static"),
            Some(&json!("value"))
        );

        let model = layout
            .compose_data_model(&catalog, None, &BTreeMap::new())
            .unwrap();

        assert!(model.get("data").is_none());
        assert_eq!(model["ui"]["existing"], json!(true));

        let serialized = serde_json::to_value(&layout).unwrap();
        let round_tripped: SurfaceLayout = serde_json::from_value(serialized).unwrap();

        assert_eq!(round_tripped, layout);
    }
}
