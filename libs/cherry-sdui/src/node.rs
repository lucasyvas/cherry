// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Node trees: the loose half of the schema, and the parser that ties it to
//! the catalogue.
//!
//! Every node has the same shape — a components name, a map of typed
//! [`PropValue`]s, an optional `bind` map, and a positional list of children.
//! [`Catalogue::parse_node`] walks the catalogue's [`PropType`]s and the
//! enclosing [`CHERRY_STORE`] scopes, and constructs the typed tree directly,
//! so a node that does not match its components's definition — or that binds an
//! undeclared store key — never exists.

use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

use crate::catalogue::{Catalogue, ComponentsDefinition, ComponentsSlug};
use crate::error::Error;
use crate::prop::PropType;
use crate::scalar::{Scalar, json_type};

/// The reserved components that declares a client state scope. Its props are the
/// scope's keys and their initial scalar values; descendant nodes bind to those
/// keys with their `bind` map.
pub const CHERRY_STORE: &str = "CherryStore";

/// The prop naming the view query parameter a components filters by. A
/// components that declares `params` may select one with this string prop; it
/// must name a declared parameter so the view can bind a request value to it.
pub const QUERY_PARAM_PROP: &str = "param";

/// A property value in a parsed tree. Unlike the raw JSON a prop value is
/// *typed*: a node-valued prop is unmistakably a [`PropValue::Node`], distinct
/// from an object-shaped [`PropValue::Object`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PropValue {
    /// A primitive value.
    Scalar(Scalar),
    /// A nested node (a `node`-typed prop).
    Node(Box<SduiNode>),
    /// A list of values (an `array`-typed prop).
    Array(Vec<PropValue>),
    /// A named-field object (an `object`-typed prop).
    Object(BTreeMap<String, PropValue>),
}

/// A node in a server-driven UI tree.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SduiNode {
    /// The components this node instantiates, from the catalogue (or the
    /// reserved [`CHERRY_STORE`]).
    #[serde(rename = "type")]
    pub components: ComponentsSlug,
    /// The node's typed props, keyed by prop name.
    pub props: BTreeMap<String, PropValue>,
    /// Bound props: a prop name mapped to a store key declared by an enclosing
    /// store. The host wires the key's client-side value into the prop.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bind: BTreeMap<String, String>,
    /// The node's children (empty when it has none).
    pub children: Vec<SduiNode>,
}

impl Catalogue {
    /// Parse a raw tree root against this catalogue, producing the typed tree.
    ///
    /// This is **parse, don't validate**: every components reference, prop, and
    /// value is resolved as the tree is constructed, so the returned [`SduiNode`]
    /// is guaranteed to satisfy this catalogue. Store bindings are resolved
    /// against the enclosing [`CHERRY_STORE`] scopes as the walk descends.
    ///
    /// # Errors
    ///
    /// Returns the first offending [`Error`] with the path to the problem.
    pub fn parse_node(&self, value: &Value) -> Result<SduiNode, Error> {
        self.node_at(value, "node", &BTreeSet::new())
    }

    /// Resolve a slug to its definition, or `None` for the reserved store.
    fn definition(&self, slug: &ComponentsSlug) -> Result<Option<&ComponentsDefinition>, Error> {
        if slug.as_str() == CHERRY_STORE {
            return Ok(None);
        }

        self.get(slug)
            .map(Some)
            .ok_or_else(|| Error::UnknownComponents {
                components: slug.to_string(),
            })
    }

    /// Parse one node at a diagnostic path, recursing into children and
    /// node-typed props. `scope` holds the store keys declared by the node's
    /// ancestors; a [`CHERRY_STORE`] adds its props to the scope for its
    /// subtree.
    fn node_at(
        &self,
        value: &Value,
        path: &str,
        scope: &BTreeSet<String>,
    ) -> Result<SduiNode, Error> {
        let object = value.as_object().ok_or_else(|| Error::TypeMismatch {
            path: path.to_owned(),
            expected: "object".into(),
            found: json_type(value).into(),
        })?;

        let slug =
            object
                .get("type")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::TypeMismatch {
                    path: format!("{path}.type"),
                    expected: "string".into(),
                    found: object.get("type").map(json_type).unwrap_or("null").into(),
                })?;

        let slug = ComponentsSlug::new(slug)?;
        let definition = self.definition(&slug)?;

        let props_value = object.get("props").map_or(Ok(None), |value| {
            value
                .as_object()
                .map(Some)
                .ok_or_else(|| mismatch_error(&format!("{path}.props"), "object", value))
        })?;

        let (props, child_scope) = match definition {
            None => parse_store_props(path, scope, props_value)?,

            Some(definition) => (
                self.parse_component_props(path, scope, definition, props_value)?,
                scope.clone(),
            ),
        };

        let bind = self.bind_at(object, path, scope, definition)?;

        let children = match object.get("children") {
            None => Vec::new(),

            Some(value) => {
                let array = value
                    .as_array()
                    .ok_or_else(|| mismatch_error(&format!("{path}.children"), "array", value))?;

                let mut children = Vec::with_capacity(array.len());

                for (index, child) in array.iter().enumerate() {
                    children.push(self.node_at(
                        child,
                        &format!("{path}.children[{index}]"),
                        &child_scope,
                    )?);
                }

                children
            }
        };

        Ok(SduiNode {
            components: slug,
            props,
            bind,
            children,
        })
    }

    /// Parse a node's `bind` map: prop name → store key. Every key must be
    /// declared by an enclosing store, and every prop must be declared by the
    /// node's components. Stores themselves may not bind.
    fn bind_at(
        &self,
        object: &serde_json::Map<String, Value>,
        path: &str,
        scope: &BTreeSet<String>,
        definition: Option<&ComponentsDefinition>,
    ) -> Result<BTreeMap<String, String>, Error> {
        let Some(value) = object.get("bind") else {
            return Ok(BTreeMap::new());
        };

        let Some(definition) = definition else {
            return Err(Error::InvalidBind {
                path: format!("{path}.bind"),
            });
        };

        let map = value
            .as_object()
            .ok_or_else(|| mismatch_error(&format!("{path}.bind"), "object", value))?;

        let mut bind = BTreeMap::new();

        for (prop, value) in map {
            let entry = format!("{path}.bind.{prop}");

            let key = value
                .as_str()
                .ok_or_else(|| mismatch_error(&entry, "string", value))?;

            if !scope.contains(key) {
                return Err(Error::UnknownStoreKey {
                    path: entry,
                    key: key.to_owned(),
                });
            }

            if !definition.props.contains_key(prop) {
                return Err(Error::UnknownProp { path: entry });
            }

            bind.insert(prop.clone(), key.to_owned());
        }

        Ok(bind)
    }

    /// Parse a components node's props against its definition, rejecting
    /// unknown props and missing required ones.
    fn parse_component_props(
        &self,
        path: &str,
        scope: &BTreeSet<String>,
        definition: &ComponentsDefinition,
        props: Option<&serde_json::Map<String, Value>>,
    ) -> Result<BTreeMap<String, PropValue>, Error> {
        let parsed = match props {
            Some(object) => self.parse_listed_props(path, scope, definition, object)?,
            None => BTreeMap::new(),
        };

        if let Some((name, _)) = definition
            .props
            .iter()
            .find(|(name, prop)| prop.required && !parsed.contains_key(*name))
        {
            return Err(Error::MissingProp {
                path: format!("{path}.props.{name}"),
            });
        }

        // A components that declares view params may select one with a `param`
        // prop; it must name a declared parameter, so the query can bind it.
        if !definition.params.is_empty()
            && let Some(PropValue::Scalar(Scalar::String(param))) = parsed.get(QUERY_PARAM_PROP)
            && !definition.params.contains_key(param)
        {
            return Err(Error::UnknownParam {
                path: format!("{path}.props.{QUERY_PARAM_PROP}"),
                param: param.clone(),
            });
        }

        Ok(parsed)
    }

    /// Parse the props present on a components node, rejecting unknown names.
    fn parse_listed_props(
        &self,
        path: &str,
        scope: &BTreeSet<String>,
        definition: &ComponentsDefinition,
        object: &serde_json::Map<String, Value>,
    ) -> Result<BTreeMap<String, PropValue>, Error> {
        let mut parsed = BTreeMap::new();

        for (name, value) in object {
            let prop = definition
                .props
                .get(name)
                .ok_or_else(|| Error::UnknownProp {
                    path: format!("{path}.props.{name}"),
                })?;

            parsed.insert(
                name.clone(),
                self.prop_value(&prop.ty, value, &format!("{path}.props.{name}"), scope)?,
            );
        }

        Ok(parsed)
    }

    /// Parse a prop value against its declared type, recursing for arrays,
    /// objects, and nested nodes. `scope` is the store scope in effect for the
    /// node that owns the prop.
    fn prop_value(
        &self,
        ty: &PropType,
        value: &Value,
        path: &str,
        scope: &BTreeSet<String>,
    ) -> Result<PropValue, Error> {
        match ty {
            PropType::String => match value {
                Value::String(string) => Ok(PropValue::Scalar(Scalar::String(string.clone()))),
                other => Err(mismatch_error(path, "string", other)),
            },

            PropType::Number => match value {
                Value::Number(number) => number
                    .as_f64()
                    .map(|number| PropValue::Scalar(Scalar::Number(number)))
                    .ok_or_else(|| mismatch_error(path, "number", value)),

                other => Err(mismatch_error(path, "number", other)),
            },

            PropType::Bool => match value {
                Value::Bool(boolean) => Ok(PropValue::Scalar(Scalar::Bool(*boolean))),
                other => Err(mismatch_error(path, "boolean", other)),
            },

            PropType::Enum(allowed) => {
                let scalar =
                    Scalar::parse(value).map_err(|_| mismatch_error(path, "enum", value))?;

                if allowed.iter().any(|allowed| allowed == &scalar) {
                    Ok(PropValue::Scalar(scalar))
                } else {
                    Err(Error::EnumMismatch {
                        path: path.to_owned(),
                        allowed: allowed.clone(),
                        found: scalar,
                    })
                }
            }

            PropType::Node => Ok(PropValue::Node(Box::new(self.node_at(value, path, scope)?))),

            PropType::Array(items) => {
                let array = value
                    .as_array()
                    .ok_or_else(|| mismatch_error(path, "array", value))?;

                let mut parsed = Vec::with_capacity(array.len());

                for (index, item) in array.iter().enumerate() {
                    parsed.push(self.prop_value(
                        items,
                        item,
                        &format!("{path}[{index}]"),
                        scope,
                    )?);
                }

                Ok(PropValue::Array(parsed))
            }

            PropType::Object(fields) => {
                let object = value
                    .as_object()
                    .ok_or_else(|| mismatch_error(path, "object", value))?;

                let mut parsed = BTreeMap::new();

                for (name, value) in object {
                    let definition = fields.get(name).ok_or_else(|| Error::UnknownProp {
                        path: format!("{path}.{name}"),
                    })?;

                    parsed.insert(
                        name.clone(),
                        self.prop_value(&definition.ty, value, &format!("{path}.{name}"), scope)?,
                    );
                }

                if let Some((name, _)) = fields
                    .iter()
                    .find(|(name, definition)| definition.required && !object.contains_key(*name))
                {
                    return Err(Error::MissingProp {
                        path: format!("{path}.{name}"),
                    });
                }

                Ok(PropValue::Object(parsed))
            }
        }
    }
}

/// Build a type-mismatch error for a value.
fn mismatch_error(path: &str, expected: &str, value: &Value) -> Error {
    Error::TypeMismatch {
        path: path.to_owned(),
        expected: expected.to_owned(),
        found: json_type(value).to_owned(),
    }
}

/// A store's props are its scope keys and initial scalars; its subtree also
/// sees those keys.
fn parse_store_props(
    path: &str,
    scope: &BTreeSet<String>,
    props: Option<&serde_json::Map<String, Value>>,
) -> Result<(BTreeMap<String, PropValue>, BTreeSet<String>), Error> {
    let mut child_scope = scope.clone();
    let mut parsed = BTreeMap::new();

    let Some(object) = props else {
        return Ok((parsed, child_scope));
    };

    for (name, value) in object {
        parsed.insert(
            name.clone(),
            parse_scalar(value, &format!("{path}.props.{name}"))?,
        );
        child_scope.insert(name.clone());
    }

    Ok((parsed, child_scope))
}

/// Parse a bare scalar value (a store's initial state).
fn parse_scalar(value: &Value, path: &str) -> Result<PropValue, Error> {
    let scalar = Scalar::parse(value).map_err(|_| mismatch_error(path, "scalar", value))?;
    Ok(PropValue::Scalar(scalar))
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use serde_json::json;

    use super::*;

    fn catalogue() -> Catalogue {
        Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": {
                "screen": {
                    "description": "A page root",
                    "props": { "title": { "description": "The page title", "required": true, "type": "string" } }
                },
                "text": {
                    "description": "A label",
                    "props": { "text": { "description": "The label", "required": true, "type": "string" } }
                },
                "card": {
                    "description": "A container with a heading child",
                    "props": {
                        "heading": { "description": "The heading node", "required": true, "type": "node" },
                        "tone": { "description": "Colour", "type": { "type": "enum", "values": ["neutral", "danger"] } },
                        "columns": { "description": "Grid columns", "type": "number" }
                    }
                },
                "list": {
                    "description": "A list",
                    "props": {
                        "rows": {
                            "description": "Row objects",
                            "type": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "fields": {
                                        "label": { "description": "Cell label", "required": true, "type": "string" },
                                        "value": { "description": "Cell value", "type": "number" }
                                    }
                                }
                            }
                        }
                    }
                },
                "toggle": {
                    "description": "A switch",
                    "props": { "on": { "description": "Whether on", "required": true, "type": "boolean" } }
                }
            }
        }))
        .unwrap()
    }

    #[test]
    fn parses_a_valid_tree_with_children_and_node_props() {
        let node = catalogue()
            .parse_node(&json!({
                "type": "screen",
                "props": { "title": "Expenses" },
                "children": [{
                    "type": "card",
                    "props": {
                        "heading": { "type": "text", "props": { "text": "Total" } },
                        "tone": "danger",
                        "columns": 2
                    },
                    "children": []
                }]
            }))
            .unwrap();

        assert_eq!(node.components.as_str(), "screen");
        assert_eq!(node.children.len(), 1);

        assert!(matches!(
            &node.children[0].props["heading"],
            PropValue::Node(heading) if heading.components.as_str() == "text"
        ));
    }

    #[test]
    fn arrays_of_objects_parse_recursively() {
        let node = catalogue()
            .parse_node(&json!({
                "type": "list",
                "props": { "rows": [{ "label": "a", "value": 1 }, { "label": "b" }] }
            }))
            .unwrap();

        assert!(matches!(
            &node.props["rows"],
            PropValue::Array(rows) if rows.len() == 2
        ));
    }

    #[test]
    fn unknown_component_is_rejected() {
        let error = catalogue()
            .parse_node(&json!({ "type": "nope" }))
            .unwrap_err();

        assert!(matches!(error, Error::UnknownComponents { components } if components == "nope"));
    }

    #[test]
    fn missing_required_prop_is_rejected() {
        let error = catalogue()
            .parse_node(&json!({ "type": "screen" }))
            .unwrap_err();

        assert!(matches!(error, Error::MissingProp { path } if path.ends_with("title")));
    }

    #[test]
    fn unknown_prop_is_rejected() {
        let error = catalogue()
            .parse_node(&json!({
                "type": "screen",
                "props": { "title": "x", "nope": 1 }
            }))
            .unwrap_err();

        assert!(matches!(error, Error::UnknownProp { path } if path.ends_with("nope")));
    }

    #[test]
    fn type_mismatch_is_rejected() {
        let error = catalogue()
            .parse_node(&json!({ "type": "card", "props": { "columns": "two" } }))
            .unwrap_err();

        assert!(matches!(error, Error::TypeMismatch { found, .. } if found == "string"));
    }

    #[test]
    fn a_non_object_or_typeless_node_is_rejected() {
        assert!(matches!(
            catalogue().parse_node(&json!(1)).unwrap_err(),
            Error::TypeMismatch { expected, .. } if expected == "object"
        ));
        assert!(matches!(
            catalogue().parse_node(&json!({ "props": {} })).unwrap_err(),
            Error::TypeMismatch { expected, .. } if expected == "string"
        ));
    }

    #[test]
    fn a_string_prop_rejects_a_non_string() {
        let error = catalogue()
            .parse_node(&json!({ "type": "screen", "props": { "title": 5 } }))
            .unwrap_err();

        assert!(matches!(error, Error::TypeMismatch { expected, .. } if expected == "string"));
    }

    #[test]
    fn a_bool_prop_parses_and_rejects() {
        assert!(
            catalogue()
                .parse_node(&json!({ "type": "toggle", "props": { "on": true } }))
                .is_ok()
        );

        let error = catalogue()
            .parse_node(&json!({ "type": "toggle", "props": { "on": "yes" } }))
            .unwrap_err();

        assert!(matches!(error, Error::TypeMismatch { expected, .. } if expected == "boolean"));
    }

    #[test]
    fn object_fields_reject_unknown_and_missing() {
        let unknown = catalogue()
            .parse_node(&json!({
                "type": "list",
                "props": { "rows": [{ "label": "a", "nope": 1 }] }
            }))
            .unwrap_err();

        assert!(matches!(unknown, Error::UnknownProp { path } if path.ends_with("nope")));

        let missing = catalogue()
            .parse_node(&json!({
                "type": "list",
                "props": { "rows": [{ "value": 1 }] }
            }))
            .unwrap_err();

        assert!(matches!(missing, Error::MissingProp { path } if path.ends_with("label")));
    }

    #[test]
    fn a_store_without_props_declares_an_empty_scope() {
        let node = catalogue()
            .parse_node(&json!({ "type": CHERRY_STORE }))
            .unwrap();

        assert_eq!(node.components.as_str(), CHERRY_STORE);
    }

    #[test]
    fn enum_mismatch_is_rejected() {
        let error = catalogue()
            .parse_node(&json!({ "type": "card", "props": { "tone": "blue" } }))
            .unwrap_err();

        assert!(matches!(error, Error::EnumMismatch { path, .. } if path.ends_with("tone")));
    }

    #[test]
    fn empty_children_is_an_empty_list() {
        let node = catalogue()
            .parse_node(&json!({ "type": "screen", "props": { "title": "x" } }))
            .unwrap();

        assert!(node.children.is_empty());
    }

    #[test]
    fn catalogue_round_trips_through_the_contract() {
        let catalogue = catalogue();
        let value = serde_json::to_value(&catalogue).unwrap();
        let reparsed = Catalogue::parse(&value).unwrap();

        assert_eq!(catalogue, reparsed);
    }

    #[test]
    fn node_serializes_children_as_an_array() {
        let node = catalogue()
            .parse_node(&json!({ "type": "screen", "props": { "title": "x" } }))
            .unwrap();

        let value = serde_json::to_value(&node).unwrap();

        assert_eq!(value["type"], "screen");
        assert_eq!(value["children"], json!([]));
    }

    #[test]
    fn empty_catalogue_is_rejected() {
        assert!(matches!(
            Catalogue::parse(&json!({ "schemaVersion": "1", "components": {} })).unwrap_err(),
            Error::InvalidCatalogue { .. }
        ));
    }

    #[test]
    fn heterogeneous_enum_is_rejected() {
        let error = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": {
                "x": {
                    "description": "x",
                    "props": {
                        "v": { "description": "v", "type": { "type": "enum", "values": ["a", 1] } }
                    }
                }
            }
        }))
        .unwrap_err();

        assert!(matches!(error, Error::InvalidCatalogue { .. }));
    }

    #[test]
    fn bad_slug_is_rejected() {
        let error = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": { "not a slug": { "description": "", "props": {} } }
        }))
        .unwrap_err();

        assert!(matches!(error, Error::InvalidCatalogue { .. }));
    }

    #[test]
    fn store_declares_a_scope_and_bind_resolves() {
        let node = catalogue()
            .parse_node(&json!({
                "type": "screen",
                "props": { "title": "x" },
                "children": [{
                    "type": "CherryStore",
                    "props": { "query": "" },
                    "children": [{
                        "type": "text",
                        "props": { "text": "hello" },
                        "bind": { "text": "query" }
                    }]
                }]
            }))
            .unwrap();

        let store = &node.children[0];

        assert_eq!(store.components.as_str(), "CherryStore");
        assert!(store.bind.is_empty());
        assert_eq!(store.children[0].bind["text"], "query");
    }

    #[test]
    fn nested_store_inherits_ancestor_keys() {
        let node = catalogue()
            .parse_node(&json!({
                "type": "CherryStore",
                "props": { "outer": 1 },
                "children": [{
                    "type": "CherryStore",
                    "props": { "inner": "x" },
                    "children": [{
                        "type": "text",
                        "props": { "text": "t" },
                        "bind": { "text": "inner" }
                    }]
                }]
            }))
            .unwrap();

        assert_eq!(node.children[0].children[0].bind["text"], "inner");
    }

    #[test]
    fn bind_to_an_undeclared_key_is_rejected() {
        let error = catalogue()
            .parse_node(&json!({
                "type": "text",
                "props": { "text": "x" },
                "bind": { "text": "nope" }
            }))
            .unwrap_err();

        assert!(matches!(error, Error::UnknownStoreKey { key, .. } if key == "nope"));
    }

    #[test]
    fn bind_on_a_store_is_rejected() {
        let error = catalogue()
            .parse_node(&json!({
                "type": "CherryStore",
                "props": { "a": 1 },
                "bind": { "a": "a" }
            }))
            .unwrap_err();

        assert!(matches!(error, Error::InvalidBind { .. }));
    }

    #[test]
    fn store_props_must_be_scalar() {
        let error = catalogue()
            .parse_node(&json!({ "type": "CherryStore", "props": { "a": [1] } }))
            .unwrap_err();

        assert!(matches!(error, Error::TypeMismatch { .. }));
    }

    #[test]
    fn bound_prop_must_be_declared_by_the_component() {
        let error = catalogue()
            .parse_node(&json!({
                "type": "CherryStore",
                "props": { "a": 1 },
                "children": [{
                    "type": "text",
                    "props": { "text": "x" },
                    "bind": { "nope": "a" }
                }]
            }))
            .unwrap_err();

        assert!(matches!(error, Error::UnknownProp { path } if path.ends_with("nope")));
    }

    #[test]
    fn query_param_prop_must_name_a_declared_param() {
        let catalogue = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": {
                "filter": {
                    "description": "filter",
                    "props": { "param": { "description": "p", "required": true, "type": "string" } },
                    "params": { "search": { "description": "s", "type": "string" } }
                }
            }
        }))
        .unwrap();

        let ok = catalogue.parse_node(&json!({ "type": "filter", "props": { "param": "search" } }));
        assert!(ok.is_ok());

        let error = catalogue
            .parse_node(&json!({ "type": "filter", "props": { "param": "nope" } }))
            .unwrap_err();

        assert!(matches!(error, Error::UnknownParam { param, .. } if param == "nope"));
    }
}
