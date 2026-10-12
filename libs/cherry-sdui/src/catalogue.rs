// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The components catalogue: the strong half of the schema, and the type
//! checker [`crate::SduiNode`] trees are parsed against.
//!
//! The authoritative contract is the JSON Schema in
//! `schema/catalogue.schema.v1.json` (draft 2020-12), published via
//! [`catalogue_schema_v1`]. [`Catalogue::parse`] reads the document's
//! `schemaVersion`, then deserializes into these types, which mirror the
//! schema's shape; the few constraints serde cannot express are checked
//! explicitly. A dev-only test keeps the typed parse and the schema in
//! agreement.

use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::ops::Deref;
use std::str::FromStr;
use strum::{EnumString, IntoStaticStr};

use crate::error::Error;
use crate::param::ParamDefinition;
use crate::prop::PropDefinition;

/// The embedded catalogue JSON Schema (version 1).
const CATALOGUE_SCHEMA_V1: &str = include_str!("../schema/catalogue.schema.v1.json");

/// The catalogue JSON Schema (draft 2020-12) as a JSON string.
pub fn catalogue_schema_v1() -> &'static str {
    CATALOGUE_SCHEMA_V1
}

/// The catalogue schema version a document declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString, IntoStaticStr)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "The catalogue schema version.")
)]
pub enum SchemaVersion {
    /// Version 1.
    #[strum(serialize = "1")]
    #[cfg_attr(feature = "openapi", schema(rename = "1"))]
    V1,
}

impl SchemaVersion {
    /// The version's string form, exactly as written in the catalogue.
    pub fn as_str(self) -> &'static str {
        self.into()
    }
}

impl Serialize for SchemaVersion {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SchemaVersion {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;

        Self::from_str(&value).map_err(|_| {
            serde::de::Error::custom(format!("unsupported catalogue schema version `{value}`"))
        })
    }
}

/// A components name (a catalogue key). Validated at construction: non-empty,
/// at most 64 characters, and restricted to `A-Z`, `a-z`, `0-9`, `_`, `-`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentsSlug(String);

impl ComponentsSlug {
    /// Validate and build a slug.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidSlug`] when the slug is empty, exceeds 64
    /// characters, or contains a character outside `A-Z a-z 0-9 _ -`.
    pub fn new(value: impl Into<String>) -> Result<Self, Error> {
        let value = value.into();

        let valid = !value.is_empty()
            && value.chars().count() <= 64
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');

        if valid {
            Ok(Self(value))
        } else {
            Err(Error::InvalidSlug { slug: value })
        }
    }

    /// The slug as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for ComponentsSlug {
    type Error = Error;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl TryFrom<String> for ComponentsSlug {
    type Error = Error;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl Deref for ComponentsSlug {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::fmt::Display for ComponentsSlug {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Serialize for ComponentsSlug {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ComponentsSlug {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;

        Self::new(value).map_err(serde::de::Error::custom)
    }
}

/// One components in the catalogue: a description, its named props, and the
/// view query parameters it supports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "A UI component definition: a description, its properties, and the view query parameters it supports."
    )
)]
pub struct ComponentsDefinition {
    /// A short description of what the component is for.
    #[serde(default)]
    pub description: String,
    /// The component's properties, keyed by name.
    #[serde(default)]
    pub props: BTreeMap<String, PropDefinition>,
    /// The view query parameters the component supports, keyed by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamDefinition>,
}

/// The wire shape of a version-1 catalogue document.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogueWire {
    /// The declared schema version.
    #[serde(rename = "schemaVersion")]
    schema_version: SchemaVersion,
    /// Every components definition, keyed by slug.
    components: BTreeMap<ComponentsSlug, ComponentsDefinition>,
}

/// A complete components catalogue: every components a tree may reference, plus
/// the merged query parameters every components declares.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "A components catalogue: its schema version and the component definitions it provides."
    )
)]
pub struct Catalogue {
    #[cfg_attr(feature = "openapi", schema(rename = "schemaVersion"))]
    schema_version: SchemaVersion,
    #[cfg_attr(
        feature = "openapi",
        schema(value_type = BTreeMap<String, ComponentsDefinition>)
    )]
    components: BTreeMap<ComponentsSlug, ComponentsDefinition>,
    #[cfg_attr(feature = "openapi", schema(ignore))]
    params: BTreeMap<String, ParamDefinition>,
}

impl Catalogue {
    /// Parse a catalogue from the JSON contract: read its `schemaVersion`,
    /// deserialize the document into the typed shape, and apply the constraints
    /// the typed shape does not express on its own.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedSchemaVersion`] when the document declares a
    /// version this crate does not know, and [`Error::InvalidCatalogue`] when
    /// it fails to deserialize, declares no components, carries a query
    /// parameter default that does not match its type, or declares a query
    /// parameter name more than once.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        match value.get("schemaVersion").and_then(Value::as_str) {
            Some("1") => {}

            Some(found) => {
                return Err(Error::UnsupportedSchemaVersion {
                    found: found.to_owned(),
                });
            }

            None => {
                return Err(Error::InvalidCatalogue {
                    detail: "the catalogue is missing a string `schemaVersion`".into(),
                });
            }
        }

        let wire = CatalogueWire::deserialize(value).map_err(|error| Error::InvalidCatalogue {
            detail: error.to_string(),
        })?;

        if wire.components.is_empty() {
            return Err(Error::InvalidCatalogue {
                detail: "the catalogue must declare at least one component".into(),
            });
        }

        let mut params: BTreeMap<String, ParamDefinition> = BTreeMap::new();

        for (name, param) in wire
            .components
            .values()
            .flat_map(|definition| &definition.params)
        {
            if !param.default_matches_type() {
                return Err(Error::InvalidCatalogue {
                    detail: format!(
                        "query parameter `{name}` default does not match its declared type"
                    ),
                });
            }

            if params.insert(name.clone(), param.clone()).is_some() {
                return Err(Error::InvalidCatalogue {
                    detail: format!("duplicate query parameter `{name}`"),
                });
            }
        }

        Ok(Self {
            schema_version: wire.schema_version,
            components: wire.components,
            params,
        })
    }

    /// The schema version the catalogue declares.
    pub fn schema_version(&self) -> SchemaVersion {
        self.schema_version
    }

    /// Look up a components by slug.
    pub fn get(&self, slug: &ComponentsSlug) -> Option<&ComponentsDefinition> {
        self.components.get(slug)
    }

    /// Iterate over `(slug, definition)` pairs in slug order.
    pub fn iter(&self) -> impl Iterator<Item = (&ComponentsSlug, &ComponentsDefinition)> {
        self.components.iter()
    }

    /// The number of components.
    pub fn len(&self) -> usize {
        self.components.len()
    }

    /// Whether the catalogue has no components (never true for a parsed one).
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    /// The merged query parameters every components declares, keyed by name.
    pub fn params(&self) -> &BTreeMap<String, ParamDefinition> {
        &self.params
    }
}

impl Deref for Catalogue {
    type Target = BTreeMap<ComponentsSlug, ComponentsDefinition>;

    fn deref(&self) -> &Self::Target {
        &self.components
    }
}

impl Serialize for Catalogue {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut map = serializer.serialize_map(Some(2))?;

        map.serialize_entry("schemaVersion", &self.schema_version)?;
        map.serialize_entry("components", &self.components)?;

        map.end()
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use serde_json::json;

    use super::*;

    #[test]
    fn embedded_schema_identifies_v1() {
        let schema: Value = serde_json::from_str(catalogue_schema_v1()).unwrap();

        assert_eq!(
            schema["$id"],
            "https://cherrytop.ai/schema/catalogue.v1.json"
        );
        assert_eq!(schema["properties"]["schemaVersion"]["const"], "1");
    }

    #[test]
    fn unsupported_schema_version_is_rejected() {
        let error = Catalogue::parse(&json!({
            "schemaVersion": "2",
            "components": { "screen": { "description": "root", "props": {} } }
        }))
        .unwrap_err();

        assert!(matches!(error, Error::UnsupportedSchemaVersion { found } if found == "2"));
    }

    #[test]
    fn missing_schema_version_is_rejected() {
        assert!(matches!(
            Catalogue::parse(&json!({ "components": {} })).unwrap_err(),
            Error::InvalidCatalogue { .. }
        ));
    }

    #[test]
    fn schema_version_deserialization_rejects_unknown_versions() {
        let error = serde_json::from_value::<SchemaVersion>(json!("2")).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("unsupported catalogue schema version")
        );
    }

    #[test]
    fn slug_conversions_normalize_and_reject() {
        let slug = ComponentsSlug::try_from("screen").unwrap();

        assert_eq!(
            ComponentsSlug::try_from(String::from("screen")).unwrap(),
            slug
        );
        assert_eq!(&*slug, "screen");
        assert!(matches!(
            ComponentsSlug::try_from("bad slug").unwrap_err(),
            Error::InvalidSlug { .. }
        ));
    }

    #[test]
    fn catalogue_exposes_its_components() {
        let catalogue = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": { "screen": { "description": "root" } }
        }))
        .unwrap();

        assert_eq!(catalogue.iter().count(), 1);
        assert!(!catalogue.is_empty());
        assert!(catalogue.contains_key(&ComponentsSlug::new("screen").unwrap()));
    }

    #[test]
    fn schema_and_serde_agree_across_shapes() {
        let value = json!({
            "schemaVersion": "1",
            "components": {
                "screen": { "description": "root", "props": {} },
                "card": { "props": { "title": { "type": "string", "required": true } } },
                "list": {
                    "props": {
                        "rows": { "type": { "type": "array", "items": "string" } },
                        "meta": {
                            "type": {
                                "type": "object",
                                "fields": { "id": { "type": "number" } }
                            }
                        }
                    }
                }
            }
        });

        let catalogue = Catalogue::parse(&value).unwrap();
        assert_eq!(catalogue.len(), 3);
        assert_eq!(catalogue.schema_version(), SchemaVersion::V1);

        // The canonical form round-trips through both validators.
        let canonical = serde_json::to_value(&catalogue).unwrap();
        assert_eq!(Catalogue::parse(&canonical).unwrap(), catalogue);
    }

    #[test]
    fn unknown_definition_fields_are_rejected() {
        let error = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": { "screen": { "description": "root", "props": {}, "nope": 1 } }
        }))
        .unwrap_err();

        assert!(matches!(error, Error::InvalidCatalogue { .. }));
    }

    #[test]
    fn empty_catalogue_is_rejected() {
        assert!(matches!(
            Catalogue::parse(&json!({ "schemaVersion": "1", "components": {} })).unwrap_err(),
            Error::InvalidCatalogue { .. }
        ));
    }

    #[test]
    fn enum_values_must_be_non_empty_and_homogeneous() {
        let empty = json!({ "schemaVersion": "1", "components": { "a": { "props": {
            "e": { "type": { "type": "enum", "values": [] } } } } } });

        let mixed = json!({ "schemaVersion": "1", "components": { "a": { "props": {
            "e": { "type": { "type": "enum", "values": ["x", 1] } } } } } });

        assert!(Catalogue::parse(&empty).is_err());
        assert!(Catalogue::parse(&mixed).is_err());
    }

    #[test]
    fn null_param_default_is_rejected() {
        assert!(
            Catalogue::parse(&json!({
                "schemaVersion": "1",
                "components": { "a": { "params": { "q": { "type": "string", "default": null } } } }
            }))
            .is_err()
        );
    }
}

#[cfg(test)]
mod schema_agreement {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use serde_json::{Value, json};

    use super::*;

    fn validator() -> jsonschema::Validator {
        let schema: Value = serde_json::from_str(catalogue_schema_v1()).unwrap();
        jsonschema::validator_for(&schema).unwrap()
    }

    fn fixtures() -> Vec<Value> {
        vec![
            json!({
                "schemaVersion": "1",
                "components": { "screen": { "description": "root", "props": {} } }
            }),
            json!({
                "schemaVersion": "1",
                "components": {
                    "a": {
                        "props": {
                            "n": { "type": "number" },
                            "e": { "type": { "type": "enum", "values": ["x", "y"] } },
                            "arr": { "type": { "type": "array", "items": "string" } },
                            "obj": {
                                "type": {
                                    "type": "object",
                                    "fields": { "f": { "type": "boolean" } }
                                }
                            }
                        },
                        "params": { "q": { "type": "string", "default": "z" } }
                    }
                }
            }),
            json!({ "schemaVersion": "1", "components": {} }),
            json!({ "schemaVersion": "1", "components": { "a": { "props": {
                "e": { "type": { "type": "enum", "values": [] } } } } } }),
            json!({ "schemaVersion": "1", "components": { "a": { "props": {
                "e": { "type": { "type": "enum", "values": ["x", 1] } } } } } }),
            json!({ "schemaVersion": "1", "components": { "a": { "params": {
                "q": { "type": "string", "default": 1 } } } } }),
            json!({ "schemaVersion": "1", "components": { "a": { "params": {
                "q": { "type": "string", "default": null } } } } }),
            json!({ "schemaVersion": "1", "components": {
                "a": { "description": "", "props": {}, "nope": 1 } } }),
            json!({ "schemaVersion": "1", "components": {
                "bad slug": { "description": "", "props": {} } } }),
            json!({ "schemaVersion": "1", "components": {
                "a": { "props": { "t": { "type": "unknown" } } } } }),
            json!({ "schemaVersion": "1" }),
            json!({ "components": {} }),
            json!({ "schemaVersion": "2", "components": { "a": {} } }),
            json!("not an object"),
        ]
    }

    #[test]
    fn typed_parse_agrees_with_the_published_schema() {
        let validator = validator();

        for fixture in fixtures() {
            let by_schema = validator.validate(&fixture).is_ok();
            let by_parse = Catalogue::parse(&fixture).is_ok();

            assert_eq!(
                by_schema, by_parse,
                "schema and typed parse disagree for {fixture}"
            );
        }
    }
}
