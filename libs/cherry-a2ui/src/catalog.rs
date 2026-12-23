// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A2UI v1.0 catalogs: JSON Schema component contracts validated against the
//! upstream catalog definition and augmented with Cherry query parameters.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

use crate::error::Error;
use crate::param::ParamDefinition;
use crate::surface::SurfaceLayout;

/// The only A2UI wire/catalog protocol version Cherry emits.
pub const A2UI_PROTOCOL_VERSION: &str = "1.0";

/// The upstream common-types schema URI used by catalog component `$ref`s.
pub const COMMON_TYPES_URI: &str = "https://a2ui.org/specification/v1_0/common_types.json";

/// The upstream catalog-definition schema URI.
pub const CATALOG_DEFINITION_URI: &str =
    "https://a2ui.org/specification/v1_0/catalog_definition.json";

const COMMON_TYPES: &str = include_str!("../schema/common_types.json");
const CATALOG_DEFINITION: &str = include_str!("../schema/catalog_definition.json");
const CHERRY_PARAMS_KEY: &str = "cherryQueryParams";

/// One component in an A2UI catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentDefinition {
    name: String,
    description: String,
    schema: Value,
    allowed_parents: Option<Vec<String>>,
    allowed_children: Option<Vec<String>>,
}

impl ComponentDefinition {
    /// The component's catalog name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The component's description.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The component's JSON Schema definition.
    pub fn schema(&self) -> &Value {
        &self.schema
    }

    /// The allowed parent names, if the catalog restricts them.
    pub fn allowed_parents(&self) -> Option<&[String]> {
        self.allowed_parents.as_deref()
    }

    /// The allowed child names, if the catalog restricts them.
    pub fn allowed_children(&self) -> Option<&[String]> {
        self.allowed_children.as_deref()
    }
}

/// A validated A2UI v1.0 catalog plus Cherry's view query parameters.
#[derive(Debug, Clone)]
pub struct Catalog {
    raw: Value,
    catalog_id: String,
    components: BTreeMap<String, ComponentDefinition>,
    params: BTreeMap<String, ParamDefinition>,
}

impl PartialEq for Catalog {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl Catalog {
    /// Parse and validate an A2UI v1.0 catalog document.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidCatalog`] when the document does not satisfy
    /// the A2UI catalog schema or Cherry's extensions, and
    /// [`Error::UnsupportedProtocol`] for any protocol version but `1.0`.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        let object = value.as_object().ok_or_else(|| Error::InvalidCatalog {
            detail: "the catalog must be a JSON object".into(),
        })?;

        let protocol = object
            .get("protocolVersion")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::InvalidCatalog {
                detail: "the catalog is missing a string `protocolVersion`".into(),
            })?;

        if protocol != A2UI_PROTOCOL_VERSION {
            return Err(Error::UnsupportedProtocol {
                found: protocol.to_owned(),
            });
        }

        validate_catalog_document(value)?;

        let catalog_id = object
            .get("catalogId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| Error::InvalidCatalog {
                detail: "the catalog is missing a non-empty string `catalogId`".into(),
            })?
            .to_owned();

        let component_values = object
            .get("components")
            .and_then(Value::as_object)
            .filter(|components| !components.is_empty())
            .ok_or_else(|| Error::InvalidCatalog {
                detail: "the catalog must declare a non-empty `components` object".into(),
            })?;

        let mut components = BTreeMap::new();

        for (name, definition) in component_values {
            let declared = definition
                .pointer("/properties/component/const")
                .and_then(Value::as_str);

            if declared != Some(name.as_str()) {
                return Err(Error::InvalidCatalog {
                    detail: format!(
                        "component `{name}` must declare `properties.component.const = \"{name}\"`"
                    ),
                });
            }

            let description = definition
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();

            let allowed_parents =
                parse_string_list(definition.get("allowedParents"), "allowedParents").map_err(
                    |detail| Error::InvalidCatalog {
                        detail: format!("component `{name}`: {detail}"),
                    },
                )?;

            let allowed_children =
                parse_string_list(definition.get("allowedChildren"), "allowedChildren").map_err(
                    |detail| Error::InvalidCatalog {
                        detail: format!("component `{name}`: {detail}"),
                    },
                )?;

            components.insert(
                name.clone(),
                ComponentDefinition {
                    name: name.clone(),
                    description,
                    schema: definition.clone(),
                    allowed_parents,
                    allowed_children,
                },
            );
        }

        let params = parse_params(value)?;

        Ok(Self {
            raw: value.clone(),
            catalog_id,
            components,
            params,
        })
    }

    /// The catalog identifier surfaces reference.
    pub fn catalog_id(&self) -> &str {
        &self.catalog_id
    }

    /// The catalog document as JSON.
    pub fn value(&self) -> &Value {
        &self.raw
    }

    /// Return a copy with its `catalogId` replaced.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidCatalog`] if the replacement is empty or the
    /// document no longer validates.
    pub fn with_catalog_id(&self, catalog_id: impl Into<String>) -> Result<Self, Error> {
        let catalog_id = catalog_id.into();

        if catalog_id.is_empty() {
            return Err(Error::InvalidCatalog {
                detail: "the catalogId must not be empty".into(),
            });
        }

        let mut raw = self.raw.clone();

        raw["catalogId"] = Value::String(catalog_id);

        Self::parse(&raw)
    }

    /// Look up one component definition.
    pub fn component(&self, name: &str) -> Option<&ComponentDefinition> {
        self.components.get(name)
    }

    /// Iterate over components in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &ComponentDefinition)> {
        self.components
            .iter()
            .map(|(name, definition)| (name.as_str(), definition))
    }

    /// The number of component definitions.
    pub fn len(&self) -> usize {
        self.components.len()
    }

    /// Whether the catalog declares no components (never true after parsing).
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    /// Cherry view query parameters declared in catalog metadata.
    pub fn params(&self) -> &BTreeMap<String, ParamDefinition> {
        &self.params
    }

    /// Normalize a generated surface and validate it against this catalog.
    ///
    /// Filter components missing their `/ui/<param>` binding or reload action
    /// get Cherry's canonical values before validation.
    ///
    /// # Errors
    ///
    /// Returns an A2UI/Cherry validation error when the surface is invalid.
    pub fn parse_surface(&self, value: Value) -> Result<SurfaceLayout, Error> {
        let mut value = value;

        Self::normalize_child_templates(&mut value);
        self.normalize_filters(&mut value)?;

        let layout: SurfaceLayout =
            serde_json::from_value(value).map_err(|err| Error::InvalidSurface {
                detail: err.to_string(),
            })?;

        self.validate_surface(&layout)?;

        Ok(layout)
    }

    /// Validate an already-normalized surface layout against this catalog.
    ///
    /// # Errors
    ///
    /// Returns an A2UI/Cherry validation error when the surface is invalid.
    pub fn validate_surface(&self, layout: &SurfaceLayout) -> Result<(), Error> {
        if layout.components.is_empty() {
            return Err(Error::InvalidSurface {
                detail: "the surface must contain at least one component".into(),
            });
        }

        let registry = schema_registry()?;

        validate_component_ids(&layout.components)?;

        let mut definitions: BTreeMap<String, ComponentDefinition> = BTreeMap::new();
        let mut component_names: BTreeMap<String, String> = BTreeMap::new();
        let mut object_by_id: BTreeMap<String, &serde_json::Map<String, Value>> = BTreeMap::new();

        for component in &layout.components {
            let object = component.as_object().ok_or_else(|| Error::InvalidSurface {
                detail: "each component must be a JSON object".into(),
            })?;

            let id =
                object
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error::InvalidSurface {
                        detail: "a component is missing a string `id`".into(),
                    })?;

            if let Some(override_id) = object.get("@catalogId").and_then(Value::as_str)
                && override_id != self.catalog_id
            {
                return Err(Error::InvalidSurface {
                    detail: format!("component `{id}` uses unknown @catalogId `{override_id}`"),
                });
            }

            let name = object
                .get("component")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::InvalidSurface {
                    detail: format!("component `{id}` is missing a string `component`"),
                })?;

            if name == "Surface" {
                return Err(Error::InvalidSurface {
                    detail: format!("component `{id}` must not declare reserved `Surface`"),
                });
            }

            let definition = self
                .component(name)
                .ok_or_else(|| Error::UnknownComponent {
                    component: name.to_owned(),
                })?;

            let mut props = object.clone();

            for key in ["id", "@catalogId", "@accessibility", "@metadata"] {
                props.remove(key);
            }

            let validator = jsonschema::options()
                .with_registry(&registry)
                .build(&definition.schema)
                .map_err(|err| Error::InvalidCatalog {
                    detail: format!("component `{name}` schema is invalid: {err}"),
                })?;

            if let Some(error) = validator.iter_errors(&Value::Object(props)).next() {
                return Err(Error::InvalidSurface {
                    detail: format!(
                        "component `{id}` ({name}) at {}: {error}",
                        error.instance_path()
                    ),
                });
            }

            definitions.insert(id.to_owned(), definition.clone());
            component_names.insert(id.to_owned(), name.to_owned());
            object_by_id.insert(id.to_owned(), object);
        }

        if !object_by_id.contains_key("root") {
            return Err(Error::InvalidSurface {
                detail: "the surface must contain a component with id `root`".into(),
            });
        }

        let mut parent_of: BTreeMap<String, String> = BTreeMap::new();
        let mut children_of: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for (id, object) in &object_by_id {
            let parent_name = &component_names[id];
            let mut refs = child_refs(object, id)?;

            refs.sort();
            refs.dedup();

            for child_id in refs {
                let child_name =
                    component_names
                        .get(&child_id)
                        .ok_or_else(|| Error::InvalidSurface {
                            detail: format!(
                                "component `{id}` references missing child `{child_id}`"
                            ),
                        })?;

                register_child_link(id, &child_id, &mut parent_of, &mut children_of)?;
                validate_child_placement(id, parent_name, &child_id, child_name, &definitions)?;
            }
        }

        if let Some(allowed) = definitions["root"].allowed_parents()
            && !allowed.iter().any(|name| name == "Surface")
        {
            return Err(Error::InvalidSurface {
                detail: "component `root` is not allowed as a surface root".into(),
            });
        }

        let mut visited = std::collections::BTreeSet::new();
        let mut stack = vec!["root".to_owned()];

        while let Some(id) = stack.pop() {
            if !visited.insert(id.clone()) {
                continue;
            }

            if let Some(children) = children_of.get(&id) {
                stack.extend(children.iter().cloned());
            }
        }

        if visited.len() != object_by_id.len() {
            let orphan = object_by_id
                .keys()
                .find(|id| !visited.contains(*id))
                .cloned()
                .unwrap_or_default();

            return Err(Error::InvalidSurface {
                detail: format!("component `{orphan}` is not reachable from `root`"),
            });
        }

        if let Some(model) = &layout.data_model
            && model.contains_key("data")
        {
            return Err(Error::InvalidSurface {
                detail: "`dataModel` must not contain the reserved `data` key; the query result is mounted there".into(),
            });
        }

        for param in layout.query_params() {
            if !self.params.contains_key(&param) {
                return Err(Error::UnknownParam { param });
            }
        }

        Ok(())
    }

    /// Unwrap the common model mistake of wrapping a child-list template object
    /// in a one-element array: `children: [{"componentId": ..., "path": ...}]`.
    fn normalize_child_templates(value: &mut Value) {
        let Some(components) = value.get_mut("components").and_then(Value::as_array_mut) else {
            return;
        };

        for component in components {
            let Some(children) = component
                .as_object_mut()
                .and_then(|object| object.get_mut("children"))
            else {
                continue;
            };

            let template = match children.as_array() {
                Some(items) if items.len() == 1 => items[0].clone(),
                _ => continue,
            };

            let is_template = template.as_object().is_some_and(|object| {
                object.contains_key("componentId") && object.contains_key("path")
            });

            if is_template {
                *children = template;
            }
        }
    }

    fn normalize_filters(&self, value: &mut Value) -> Result<(), Error> {
        let components = value
            .get_mut("components")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| Error::InvalidSurface {
                detail: "the surface must contain a `components` array".into(),
            })?;

        for component in components {
            let Some(object) = component.as_object_mut() else {
                continue;
            };

            if object.get("component").and_then(Value::as_str) != Some("filter") {
                continue;
            }

            let Some(param) = object
                .get("param")
                .and_then(Value::as_str)
                .map(str::to_owned)
            else {
                continue;
            };

            if !self.params.contains_key(&param) {
                return Err(Error::UnknownParam { param });
            }

            let path = format!("/ui/{param}");

            object
                .entry("value")
                .or_insert_with(|| serde_json::json!({ "@path": path }));

            object.entry("action").or_insert_with(|| {
                serde_json::json!({
                    "event": {
                        "name": "cherry.reloadView",
                        "context": {
                            "param": param,
                            "value": { "@path": path }
                        }
                    }
                })
            });
        }

        Ok(())
    }
}

impl Serialize for Catalog {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.raw.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Catalog {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

fn schema_registry() -> Result<jsonschema::Registry<'static>, Error> {
    let common: Value = serde_json::from_str(COMMON_TYPES)?;

    jsonschema::Registry::new()
        .add(COMMON_TYPES_URI, common)
        .map_err(|err| Error::InvalidCatalog {
            detail: format!("failed to register common types: {err}"),
        })?
        .prepare()
        .map_err(|err| Error::InvalidCatalog {
            detail: format!("failed to prepare schema registry: {err}"),
        })
}

fn validate_catalog_document(value: &Value) -> Result<(), Error> {
    let definition: Value = serde_json::from_str(CATALOG_DEFINITION)?;
    let common: Value = serde_json::from_str(COMMON_TYPES)?;

    let registry = jsonschema::Registry::new()
        .add(CATALOG_DEFINITION_URI, definition)
        .map_err(|err| Error::InvalidCatalog {
            detail: format!("failed to register catalog definition: {err}"),
        })?
        .add(COMMON_TYPES_URI, common)
        .map_err(|err| Error::InvalidCatalog {
            detail: format!("failed to register common types: {err}"),
        })?
        .prepare()
        .map_err(|err| Error::InvalidCatalog {
            detail: format!("failed to prepare catalog schema registry: {err}"),
        })?;

    let validator = jsonschema::options()
        .with_registry(&registry)
        .build(&serde_json::json!({ "$ref": CATALOG_DEFINITION_URI }))
        .map_err(|err| Error::InvalidCatalog {
            detail: format!("failed to compile catalog schema: {err}"),
        })?;

    if let Some(error) = validator.iter_errors(value).next() {
        return Err(Error::InvalidCatalog {
            detail: format!("at {}: {error}", error.instance_path()),
        });
    }

    Ok(())
}

fn parse_params(value: &Value) -> Result<BTreeMap<String, ParamDefinition>, Error> {
    let Some(extension) = value.pointer(&format!("/metadata/extensions/{CHERRY_PARAMS_KEY}"))
    else {
        return Ok(BTreeMap::new());
    };

    let params: BTreeMap<String, ParamDefinition> = serde_json::from_value(extension.clone())
        .map_err(|err| Error::InvalidCatalog {
            detail: format!("invalid `{CHERRY_PARAMS_KEY}`: {err}"),
        })?;

    for (name, param) in &params {
        if name.is_empty() {
            return Err(Error::InvalidCatalog {
                detail: "a query parameter name must not be empty".into(),
            });
        }

        if !param.default_matches_type() {
            return Err(Error::InvalidCatalog {
                detail: format!(
                    "query parameter `{name}` default does not match its declared type"
                ),
            });
        }
    }

    Ok(params)
}

fn parse_string_list(value: Option<&Value>, field: &str) -> Result<Option<Vec<String>>, String> {
    let Some(value) = value else {
        return Ok(None);
    };

    let items = value
        .as_array()
        .ok_or_else(|| format!("`{field}` must be an array of strings"))?;

    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("`{field}` must be an array of strings"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// Validate every component id before any JSON Schema pass, so a bad id is
/// reported directly instead of as a child-reference `oneOf` mismatch.
fn validate_component_ids(components: &[Value]) -> Result<(), Error> {
    let mut seen = BTreeSet::new();

    for component in components {
        let object = component.as_object().ok_or_else(|| Error::InvalidSurface {
            detail: "each component must be a JSON object".into(),
        })?;

        let id = object
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::InvalidSurface {
                detail: "a component is missing a string `id`".into(),
            })?;

        if !is_component_id(id) {
            return Err(Error::InvalidSurface {
                detail: format!("component id `{id}` is not a valid A2UI identifier"),
            });
        }

        if !seen.insert(id) {
            return Err(Error::InvalidSurface {
                detail: format!("duplicate component id `{id}`"),
            });
        }
    }

    Ok(())
}

fn is_component_id(id: &str) -> bool {
    let mut chars = id.chars();

    let Some(first) = chars.next() else {
        return false;
    };

    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// Reject a child reference that breaks A2UI placement rules.
fn validate_child_placement(
    id: &str,
    parent_name: &str,
    child_id: &str,
    child_name: &str,
    definitions: &BTreeMap<String, ComponentDefinition>,
) -> Result<(), Error> {
    if let Some(allowed) = definitions[id].allowed_children()
        && !allowed.iter().any(|name| name == child_name)
    {
        return Err(Error::InvalidSurface {
            detail: format!(
                "component `{id}` ({parent_name}) does not allow child `{child_id}` ({child_name})"
            ),
        });
    }

    if let Some(allowed) = definitions[child_id].allowed_parents()
        && !allowed.iter().any(|name| name == parent_name)
    {
        return Err(Error::InvalidSurface {
            detail: format!(
                "component `{child_id}` ({child_name}) does not allow parent `{id}` ({parent_name})"
            ),
        });
    }

    Ok(())
}

/// Record one parent-child link, rejecting self-links, root children, and
/// multiple parents.
fn register_child_link(
    id: &str,
    child_id: &str,
    parent_of: &mut BTreeMap<String, String>,
    children_of: &mut BTreeMap<String, Vec<String>>,
) -> Result<(), Error> {
    if child_id == id {
        return Err(Error::InvalidSurface {
            detail: format!("component `{id}` references itself as a child"),
        });
    }

    if child_id == "root" {
        return Err(Error::InvalidSurface {
            detail: format!("component `{id}` references the root as a child"),
        });
    }

    if let Some(existing) = parent_of.get(child_id) {
        return Err(Error::InvalidSurface {
            detail: format!(
                "component `{child_id}` has multiple parents (`{existing}` and `{id}`)"
            ),
        });
    }

    parent_of.insert(child_id.to_owned(), id.to_owned());

    children_of
        .entry(id.to_owned())
        .or_default()
        .push(child_id.to_owned());

    Ok(())
}

fn child_refs(object: &serde_json::Map<String, Value>, id: &str) -> Result<Vec<String>, Error> {
    let mut refs = Vec::new();

    if let Some(child) = object.get("child") {
        let child = child.as_str().ok_or_else(|| Error::InvalidSurface {
            detail: format!("component `{id}` has a non-string `child` reference"),
        })?;

        refs.push(child.to_owned());
    }

    let Some(children) = object.get("children") else {
        return Ok(refs);
    };

    if let Some(items) = children.as_array() {
        let parsed = items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| Error::InvalidSurface {
                        detail: format!("component `{id}` has a non-string `children` reference"),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;

        refs.extend(parsed);

        return Ok(refs);
    }

    let Some(template) = children.as_object() else {
        return Err(Error::InvalidSurface {
            detail: format!("component `{id}` has an invalid `children` value"),
        });
    };

    let Some(child) = template.get("componentId").and_then(Value::as_str) else {
        return Err(Error::InvalidSurface {
            detail: format!("component `{id}` has a child template without `componentId`"),
        });
    };

    refs.push(child.to_owned());

    Ok(refs)
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use serde_json::json;

    use super::*;

    fn catalog_value() -> Value {
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "protocolVersion": "1.0",
            "catalogId": "urn:cherry:catalog:test",
            "title": "Test",
            "components": {
                "screen": {
                    "type": "object",
                    "description": "root",
                    "allowedParents": ["Surface"],
                    "properties": {
                        "component": { "const": "screen" },
                        "title": { "$ref": format!("{COMMON_TYPES_URI}#/$defs/DynamicString") },
                        "children": { "$ref": format!("{COMMON_TYPES_URI}#/$defs/ChildList") }
                    },
                    "required": ["component"],
                    "additionalProperties": false
                },
                "text": {
                    "type": "object",
                    "description": "text",
                    "properties": {
                        "component": { "const": "text" },
                        "text": { "$ref": format!("{COMMON_TYPES_URI}#/$defs/DynamicString") }
                    },
                    "required": ["component", "text"],
                    "additionalProperties": false
                },
                "filter": {
                    "type": "object",
                    "description": "filter",
                    "properties": {
                        "component": { "const": "filter" },
                        "param": { "type": "string" },
                        "label": { "type": "string" },
                        "value": { "$ref": format!("{COMMON_TYPES_URI}#/$defs/DynamicString") },
                        "action": { "$ref": format!("{COMMON_TYPES_URI}#/$defs/Action") }
                    },
                    "required": ["component", "param", "label"],
                    "additionalProperties": false
                }
            },
            "metadata": {
                "extensions": {
                    "cherryQueryParams": {
                        "search": { "description": "search", "type": "string", "default": "" }
                    }
                }
            }
        })
    }

    #[test]
    fn rejects_hyphenated_component_ids_with_a_clear_error() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let err = catalog
            .parse_surface(json!({
                "components": [
                    {
                        "id": "root",
                        "component": "screen",
                        "children": ["filter-bar"]
                    },
                    { "id": "filter-bar", "component": "text", "text": "x" }
                ]
            }))
            .unwrap_err();

        assert!(matches!(
            err,
            Error::InvalidSurface { detail }
                if detail == "component id `filter-bar` is not a valid A2UI identifier"
        ));
    }

    #[test]
    fn accepts_a_child_list_template() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let layout = catalog
            .parse_surface(json!({
                "components": [
                    {
                        "id": "root",
                        "component": "screen",
                        "children": { "componentId": "item", "path": "/data/items" }
                    },
                    { "id": "item", "component": "text", "text": "x" }
                ]
            }))
            .unwrap();

        assert_eq!(layout.query_params(), Vec::<String>::new());
    }

    #[test]
    fn unwraps_an_array_wrapped_child_template() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let layout = catalog
            .parse_surface(json!({
                "components": [
                    {
                        "id": "root",
                        "component": "screen",
                        "children": [{ "componentId": "item", "path": "/data/items" }]
                    },
                    { "id": "item", "component": "text", "text": "x" }
                ]
            }))
            .unwrap();

        assert_eq!(
            layout.components[0]["children"],
            json!({ "componentId": "item", "path": "/data/items" })
        );
    }

    #[test]
    fn parses_a_valid_catalog() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        assert_eq!(catalog.catalog_id(), "urn:cherry:catalog:test");
        assert_eq!(catalog.len(), 3);
        assert!(catalog.params().contains_key("search"));
    }

    #[test]
    fn rejects_wrong_protocol_version() {
        let mut value = catalog_value();

        value["protocolVersion"] = json!("0.9");

        assert!(matches!(
            Catalog::parse(&value).unwrap_err(),
            Error::UnsupportedProtocol { found } if found == "0.9"
        ));
    }

    #[test]
    fn rejects_malformed_catalog() {
        assert!(matches!(
            Catalog::parse(&json!({ "protocolVersion": "1.0" })).unwrap_err(),
            Error::InvalidCatalog { .. }
        ));
    }

    #[test]
    fn normalizes_and_validates_a_surface() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let layout = catalog
            .parse_surface(json!({
                "components": [
                    {
                        "id": "root",
                        "component": "screen",
                        "title": "Expenses",
                        "children": ["summary", "search"]
                    },
                    {
                        "id": "summary",
                        "component": "text",
                        "text": { "@path": "/data/total" }
                    },
                    {
                        "id": "search",
                        "component": "filter",
                        "param": "search",
                        "label": "Search"
                    }
                ]
            }))
            .unwrap();

        assert_eq!(layout.components.len(), 3);
        assert_eq!(layout.query_params(), vec!["search".to_owned()]);

        assert_eq!(
            layout.components[2]["value"],
            json!({ "@path": "/ui/search" })
        );

        assert_eq!(
            layout.components[2]["action"]["event"]["name"],
            "cherry.reloadView"
        );
    }

    #[test]
    fn rejects_broken_graphs() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let missing_root = catalog.parse_surface(json!({
            "components": [{ "id": "text", "component": "text", "text": "hi" }]
        }));

        assert!(matches!(missing_root, Err(Error::InvalidSurface { .. })));

        let missing_child = catalog.parse_surface(json!({
            "components": [{ "id": "root", "component": "screen", "children": ["nope"] }]
        }));

        assert!(matches!(missing_child, Err(Error::InvalidSurface { .. })));

        let wrong_prop = catalog.parse_surface(json!({
            "components": [{ "id": "root", "component": "text", "text": "hi", "extra": 1 }]
        }));

        assert!(matches!(wrong_prop, Err(Error::InvalidSurface { .. })));
    }

    #[test]
    fn rejects_unknown_filter_param_and_reserved_data_model_key() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let unknown = catalog.parse_surface(json!({
            "components": [{
                "id": "root",
                "component": "filter",
                "param": "missing",
                "label": "Search"
            }]
        }));

        assert!(matches!(unknown, Err(Error::UnknownParam { .. })));

        let reserved = catalog.parse_surface(json!({
            "components": [{ "id": "root", "component": "screen" }],
            "dataModel": { "data": {} }
        }));

        assert!(matches!(reserved, Err(Error::InvalidSurface { .. })));
    }

    fn detail_of(error: Error) -> String {
        match error {
            Error::InvalidCatalog { detail }
            | Error::InvalidSurface { detail }
            | Error::InvalidParamValue { detail, .. } => detail,
            other => other.to_string(),
        }
    }

    #[test]
    fn exposes_catalog_metadata_and_component_accessors() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        assert_eq!(catalog.value()["protocolVersion"], "1.0");
        assert!(!catalog.is_empty());
        assert_eq!(catalog.component("nope"), None);

        let names: Vec<&str> = catalog.iter().map(|(name, _)| name).collect();

        assert_eq!(names, vec!["filter", "screen", "text"]);

        let screen = catalog.component("screen").unwrap();

        assert_eq!(screen.name(), "screen");
        assert_eq!(screen.description(), "root");

        assert_eq!(
            screen.schema()["properties"]["component"]["const"],
            "screen"
        );

        assert_eq!(screen.allowed_parents(), Some(&["Surface".to_owned()][..]));
        assert_eq!(screen.allowed_children(), None);

        let mut with_children = catalog_value();

        with_children["components"]["screen"]["allowedChildren"] = json!(["text"]);

        let catalog = Catalog::parse(&with_children).unwrap();
        let screen = catalog.component("screen").unwrap();

        assert_eq!(screen.allowed_children(), Some(&["text".to_owned()][..]));
    }

    #[test]
    fn round_trips_catalog_json_and_replaces_its_id() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();
        let serialized = serde_json::to_value(&catalog).unwrap();

        assert_eq!(serialized, catalog_value());

        let deserialized: Catalog = serde_json::from_value(serialized).unwrap();

        assert_eq!(deserialized, catalog);

        let renamed = catalog
            .with_catalog_id("urn:cherry:catalog:renamed")
            .unwrap();

        assert_eq!(renamed.catalog_id(), "urn:cherry:catalog:renamed");

        assert!(matches!(
            catalog.with_catalog_id(""),
            Err(Error::InvalidCatalog { .. })
        ));

        assert!(
            serde_json::from_value::<Catalog>(json!({
                "protocolVersion": "0.9",
                "catalogId": "urn:cherry:catalog:test"
            }))
            .is_err()
        );
    }

    #[test]
    fn reports_catalog_shape_and_extension_errors() {
        let assert_catalog_error = |value: Value| {
            assert!(matches!(
                Catalog::parse(&value),
                Err(Error::InvalidCatalog { .. })
            ));
        };

        assert_catalog_error(json!([]));
        assert_catalog_error(json!({ "catalogId": "urn:cherry:catalog:test" }));
        assert_catalog_error(json!({ "protocolVersion": "1.0" }));

        let mut empty_id = catalog_value();
        empty_id["catalogId"] = json!("");

        assert_catalog_error(empty_id);

        let mut missing_components = catalog_value();

        missing_components
            .as_object_mut()
            .unwrap()
            .remove("components");

        assert_catalog_error(missing_components);

        let mut empty_components = catalog_value();
        empty_components["components"] = json!({});

        assert_catalog_error(empty_components);

        let mut wrong_const = catalog_value();
        wrong_const["components"]["text"]["properties"]["component"]["const"] = json!("nope");

        assert_catalog_error(wrong_const);

        let mut bad_parents = catalog_value();
        bad_parents["components"]["screen"]["allowedParents"] = json!("Surface");

        assert!(matches!(
            Catalog::parse(&bad_parents),
            Err(Error::InvalidCatalog { detail }) if detail.contains("allowedParents")
        ));

        let mut bad_children = catalog_value();
        bad_children["components"]["text"]["allowedChildren"] = json!("screen");

        assert!(matches!(
            Catalog::parse(&bad_children),
            Err(Error::InvalidCatalog { detail }) if detail.contains("allowedChildren")
        ));

        let mut malformed_params = catalog_value();
        malformed_params["metadata"]["extensions"]["cherryQueryParams"] = json!("nope");

        assert_catalog_error(malformed_params);

        let mut empty_param_name = catalog_value();
        empty_param_name["metadata"]["extensions"]["cherryQueryParams"] = json!({
            "": { "description": "empty", "type": "string" }
        });

        assert_catalog_error(empty_param_name);

        let mut mismatched_default = catalog_value();
        mismatched_default["metadata"]["extensions"]["cherryQueryParams"] = json!({
            "search": { "description": "search", "type": "string", "default": 5 }
        });

        assert_catalog_error(mismatched_default);
    }

    #[test]
    fn handles_private_catalog_helpers() {
        assert_eq!(parse_string_list(None, "field").unwrap(), None);

        assert_eq!(
            parse_string_list(Some(&json!(["a", "b"])), "field").unwrap(),
            Some(vec!["a".to_owned(), "b".to_owned()])
        );

        assert!(parse_string_list(Some(&json!("nope")), "field").is_err());

        assert_eq!(
            detail_of(Error::UnsupportedProtocol {
                found: "2.0".into()
            }),
            "unsupported A2UI protocol version `2.0`"
        );

        assert!(serde_json::from_str::<Catalog>("{").is_err());

        assert!(parse_string_list(Some(&json!("a")), "field").is_err());
        assert!(parse_string_list(Some(&json!(["a", 1])), "field").is_err());

        assert!(is_component_id("customersTable"));
        assert!(is_component_id("_internal"));
        assert!(!is_component_id(""));
        assert!(!is_component_id("1table"));
        assert!(!is_component_id("customers-table"));
        assert!(!is_component_id("caf\u{e9}"));

        assert!(matches!(
            validate_component_ids(&[json!(1)]),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            validate_component_ids(&[json!({ "component": "text" })]),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            validate_component_ids(&[json!({ "id": 1, "component": "text" })]),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            validate_component_ids(&[json!({ "id": "bad-id", "component": "text" })]),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            validate_component_ids(&[
                json!({ "id": "root", "component": "screen" }),
                json!({ "id": "root", "component": "text" })
            ]),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(validate_component_ids(&[json!({ "id": "root", "component": "screen" })]).is_ok());

        let object = |value: Value| value.as_object().unwrap().clone();

        assert_eq!(
            child_refs(&object(json!({ "child": "a" })), "root").unwrap(),
            vec!["a"]
        );

        assert_eq!(
            child_refs(
                &object(json!({ "child": "a", "children": ["b", "c"] })),
                "root"
            )
            .unwrap(),
            vec!["a", "b", "c"]
        );

        assert_eq!(
            child_refs(&object(json!({})), "root").unwrap(),
            Vec::<String>::new()
        );

        assert_eq!(
            child_refs(
                &object(json!({ "children": { "componentId": "row", "path": "/data/rows" } })),
                "root"
            )
            .unwrap(),
            vec!["row"]
        );

        assert!(child_refs(&object(json!({ "child": 1 })), "root").is_err());
        assert!(child_refs(&object(json!({ "children": ["a", 1] })), "root").is_err());
        assert!(child_refs(&object(json!({ "children": 42 })), "root").is_err());

        assert!(
            child_refs(
                &object(json!({ "children": { "path": "/data/x" } })),
                "root"
            )
            .is_err()
        );

        let mut parents = BTreeMap::new();
        let mut children = BTreeMap::new();

        assert!(matches!(
            register_child_link("a", "a", &mut parents, &mut children),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            register_child_link("a", "root", &mut parents, &mut children),
            Err(Error::InvalidSurface { .. })
        ));

        register_child_link("root", "a", &mut parents, &mut children).unwrap();

        assert!(matches!(
            register_child_link("b", "a", &mut parents, &mut children),
            Err(Error::InvalidSurface { .. })
        ));

        assert_eq!(parents["a"], "root");
        assert_eq!(children["root"], vec!["a"]);
    }

    #[test]
    fn checks_child_placement_rules() {
        let definition = |name: &str, parents: Option<Vec<&str>>, children: Option<Vec<&str>>| {
            ComponentDefinition {
                name: name.to_owned(),
                description: String::new(),
                schema: json!({}),
                allowed_parents: parents
                    .map(|items| items.into_iter().map(str::to_owned).collect()),
                allowed_children: children
                    .map(|items| items.into_iter().map(str::to_owned).collect()),
            }
        };

        let definitions = BTreeMap::from([
            (
                "parent".to_owned(),
                definition("parent", None, Some(vec!["allowed"])),
            ),
            (
                "allowed".to_owned(),
                definition("allowed", Some(vec!["parent"]), None),
            ),
            (
                "child".to_owned(),
                definition("child", Some(vec!["other"]), None),
            ),
            (
                "leaf".to_owned(),
                definition("leaf", Some(vec!["other"]), None),
            ),
        ]);

        assert!(
            validate_child_placement("parent", "parent", "allowed", "allowed", &definitions)
                .is_ok()
        );

        assert!(
            validate_child_placement("parent", "parent", "leaf", "leaf", &definitions).is_err()
        );

        assert!(validate_child_placement("child", "child", "leaf", "leaf", &definitions).is_err());
    }

    fn placement_catalog(
        root_parents: &[&str],
        child_parents: &[&str],
        parent_allows_child: bool,
    ) -> Catalog {
        let mut value = catalog_value();

        value["components"]["screen"]["allowedParents"] = json!(root_parents);

        value["components"]["screen"]["allowedChildren"] = if parent_allows_child {
            json!(["child"])
        } else {
            json!(["text"])
        };

        value["components"]["child"] = json!({
            "type": "object",
            "description": "child",
            "allowedParents": child_parents,
            "properties": { "component": { "const": "child" } },
            "required": ["component"],
            "additionalProperties": false
        });

        Catalog::parse(&value).unwrap()
    }

    #[test]
    fn rejects_surface_structure_and_graph_errors() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        assert!(matches!(
            catalog.parse_surface(json!({})),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({ "components": [1] })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({ "components": [] })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({ "components": [{ "component": "text", "text": "x" }] })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x" },
                    { "id": "root", "component": "text", "text": "x" }
                ]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [{
                    "id": "root",
                    "component": "screen",
                    "title": "x",
                    "@catalogId": "urn:other"
                }]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({ "components": [{ "id": "root" }] })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [{ "id": "root", "component": "Surface" }]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [{ "id": "root", "component": "missing" }]
            })),
            Err(Error::UnknownComponent { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [{ "id": "text", "component": "text", "text": "hi" }]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x", "children": ["root"] }
                ]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x", "children": ["child"] },
                    { "id": "child", "component": "text", "text": "x", "children": ["root"] }
                ]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x", "children": ["a", "b"] },
                    { "id": "a", "component": "text", "text": "x", "children": ["shared"] },
                    { "id": "b", "component": "text", "text": "x", "children": ["shared"] },
                    { "id": "shared", "component": "text", "text": "x" }
                ]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x" },
                    { "id": "orphan", "component": "text", "text": "x" }
                ]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        let disallowed_child = placement_catalog(&["Surface"], &["surface"], false);

        assert!(matches!(
            disallowed_child.parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x", "children": ["child"] },
                    { "id": "child", "component": "child" }
                ]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        let disallowed_parent = placement_catalog(&["Surface"], &["other"], true);

        assert!(matches!(
            disallowed_parent.parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x", "children": ["child"] },
                    { "id": "child", "component": "child" }
                ]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        let root_not_allowed = placement_catalog(&["Other"], &["Surface", "screen"], true);

        assert!(matches!(
            root_not_allowed.parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x", "children": ["child"] },
                    { "id": "child", "component": "child" }
                ]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        let allowed = placement_catalog(&["Surface"], &["Surface", "screen"], true);

        assert!(allowed
            .parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x", "children": ["child"] },
                    { "id": "child", "component": "child" }
                ]
            }))
            .is_ok());
    }

    #[test]
    fn validates_already_normalized_layouts_and_filter_normalization() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let empty = SurfaceLayout {
            components: Vec::new(),
            data_model: None,
        };

        assert!(matches!(
            catalog.validate_surface(&empty),
            Err(Error::InvalidSurface { .. })
        ));

        let unknown_param = SurfaceLayout {
            components: vec![
                json!({ "id": "root", "component": "screen", "children": ["f"] }),
                json!({
                    "id": "f",
                    "component": "filter",
                    "param": "missing",
                    "label": "Search",
                    "value": { "@path": "/ui/missing" },
                    "action": { "event": { "name": "cherry.reloadView" } }
                }),
            ],
            data_model: None,
        };

        assert!(matches!(
            catalog.validate_surface(&unknown_param),
            Err(Error::UnknownParam { .. })
        ));

        let existing_value_and_action = catalog
            .parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "children": ["f"] },
                    {
                        "id": "f",
                        "component": "filter",
                        "param": "search",
                        "label": "Search",
                        "value": { "@path": "/ui/search" },
                        "action": { "event": { "name": "custom" } }
                    }
                ]
            }))
            .unwrap();

        assert_eq!(
            existing_value_and_action.components[1]["action"]["event"]["name"],
            "custom"
        );

        let missing_param = catalog.parse_surface(json!({
            "components": [{ "id": "root", "component": "filter", "label": "Search" }]
        }));

        assert!(matches!(missing_param, Err(Error::InvalidSurface { .. })));

        let single_non_template_child = catalog
            .parse_surface(json!({
                "components": [
                    { "id": "root", "component": "screen", "title": "x", "children": ["text"] },
                    { "id": "text", "component": "text", "text": "x" }
                ]
            }))
            .unwrap();

        assert_eq!(
            single_non_template_child.components[0]["children"],
            json!(["text"])
        );

        let detail = detail_of(Error::InvalidSurface {
            detail: "bad".into(),
        });

        assert_eq!(detail, "bad");
    }

    #[test]
    fn normalizes_a_filter_and_rejects_unknown_components_during_validation() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [{ "id": "root", "component": "screen", "title": "x", "extra": 1 }]
            })),
            Err(Error::InvalidSurface { .. })
        ));

        let bad_children = catalog.parse_surface(json!({
            "components": [{
                "id": "root",
                "component": "screen",
                "title": { "literalString": 1 },
                "children": ["text"]
            }]
        }));

        assert!(matches!(bad_children, Err(Error::InvalidSurface { .. })));
    }

    #[test]
    fn child_template_normalization_skips_malformed_shapes() {
        let mut value = json!({
            "components": [
                1,
                { "id": "root", "component": "screen", "children": "not-a-list" },
                {
                    "id": "wrapped",
                    "component": "text",
                    "children": [{ "componentId": "a", "path": "/data/a" }]
                },
                {
                    "id": "single_non_template",
                    "component": "text",
                    "children": [{ "componentId": "a" }]
                },
                {
                    "id": "list",
                    "component": "text",
                    "children": [{ "componentId": "a", "path": "/data/a" }, "b"]
                }
            ]
        });

        Catalog::normalize_child_templates(&mut value);

        assert_eq!(
            value["components"][2]["children"],
            json!({ "componentId": "a", "path": "/data/a" })
        );

        assert_eq!(
            value["components"][3]["children"],
            json!([{ "componentId": "a" }])
        );

        assert_eq!(
            value["components"][4]["children"],
            json!([{ "componentId": "a", "path": "/data/a" }, "b"])
        );

        let mut no_components = json!({ "components": "not-an-array" });

        Catalog::normalize_child_templates(&mut no_components);

        assert_eq!(no_components, json!({ "components": "not-an-array" }));
    }

    #[test]
    fn filter_normalization_handles_missing_components_and_skips_non_matching_entries() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let mut missing = json!({});

        assert!(matches!(
            catalog.normalize_filters(&mut missing),
            Err(Error::InvalidSurface { .. })
        ));

        let mut value = json!({
            "components": [
                1,
                { "id": "text", "component": "text", "param": "search" },
                { "id": "no-param", "component": "filter", "label": "Search" },
                {
                    "id": "filter",
                    "component": "filter",
                    "param": "search",
                    "label": "Search"
                }
            ]
        });

        catalog.normalize_filters(&mut value).unwrap();

        assert!(value["components"][2].get("value").is_none());

        assert_eq!(
            value["components"][3]["value"],
            json!({ "@path": "/ui/search" })
        );

        assert_eq!(
            value["components"][3]["action"]["event"]["name"],
            "cherry.reloadView"
        );
    }

    #[test]
    fn accepts_matching_catalog_overrides_and_strips_a2ui_metadata() {
        let catalog = Catalog::parse(&catalog_value()).unwrap();

        let layout = catalog
            .parse_surface(json!({
                "components": [{
                    "id": "root",
                    "component": "screen",
                    "title": "x",
                    "@catalogId": "urn:cherry:catalog:test",
                    "@accessibility": { "label": "Root" },
                    "@metadata": { "source": "test" }
                }]
            }))
            .unwrap();

        assert_eq!(layout.components.len(), 1);

        let mut without_description = catalog_value();

        without_description["components"]["text"]
            .as_object_mut()
            .unwrap()
            .remove("description");

        let catalog = Catalog::parse(&without_description).unwrap();

        assert_eq!(catalog.component("text").unwrap().description(), "");

        assert!(matches!(
            catalog.parse_surface(json!({
                "components": [{ "id": "root", "component": "screen", "title": "x" }],
                "data": {}
            })),
            Err(Error::InvalidSurface { .. })
        ));
    }
}
