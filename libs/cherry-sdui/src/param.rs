// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! View query-parameter definitions: the primitives a stored layout query may
//! be filtered by, declared by the catalogue the model reads.

use serde::{Deserialize, Serialize};

use crate::scalar::Scalar;

/// A query parameter's primitive type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A query parameter's primitive type.")
)]
pub enum ParamType {
    /// A string.
    #[serde(rename = "string")]
    String,
    /// A number.
    #[serde(rename = "number")]
    Number,
    /// A boolean.
    #[serde(rename = "boolean")]
    Bool,
}

/// A supported view query parameter: how it is described to the model, its
/// primitive type, and an optional default used when a request omits it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "A view query parameter: a description, its type, and an optional default."
    )
)]
pub struct ParamDefinition {
    /// A short description of the parameter.
    #[serde(default)]
    pub description: String,
    /// The parameter's primitive type.
    #[serde(rename = "type")]
    pub ty: ParamType,
    /// The value bound when a request does not supply the parameter.
    #[serde(
        default,
        deserialize_with = "deserialize_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub default: Option<Scalar>,
}

/// Deserialize an optional default, rejecting an explicit `null` (the schema
/// allows only a scalar) while leaving an absent one as `None`.
fn deserialize_default<'de, D>(deserializer: D) -> Result<Option<Scalar>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Scalar::deserialize(deserializer).map(Some)
}

impl ParamDefinition {
    /// Whether the declared default, if any, matches the declared type.
    pub(crate) fn default_matches_type(&self) -> bool {
        matches!(
            (&self.ty, &self.default),
            (_, None)
                | (ParamType::String, Some(Scalar::String(_)))
                | (ParamType::Number, Some(Scalar::Number(_)))
                | (ParamType::Bool, Some(Scalar::Bool(_)))
        )
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use serde_json::json;

    use crate::catalogue::Catalogue;

    #[test]
    fn catalogue_merges_component_params() {
        let catalogue = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": {
                "screen": { "description": "root", "props": {} },
                "div_table": {
                    "description": "a table",
                    "props": {},
                    "params": {
                        "status": { "description": "exact status", "type": "string", "default": "active" },
                        "minAge": { "description": "minimum age", "type": "number" }
                    }
                }
            }
        }))
        .unwrap();

        assert_eq!(catalogue.params().len(), 2);
        assert_eq!(catalogue.params()["minAge"].ty, super::ParamType::Number);
        assert_eq!(
            catalogue.params()["status"].default,
            Some(crate::scalar::Scalar::String("active".into()))
        );
    }

    #[test]
    fn params_round_trip_through_the_contract() {
        let catalogue = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": {
                "screen": {
                    "description": "root",
                    "props": {},
                    "params": { "q": { "description": "search", "type": "string" } }
                }
            }
        }))
        .unwrap();

        let value = serde_json::to_value(&catalogue).unwrap();
        let reparsed = Catalogue::parse(&value).unwrap();

        assert_eq!(catalogue, reparsed);
    }

    #[test]
    fn duplicate_params_across_components_are_rejected() {
        let error = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": {
                "a": { "description": "", "props": {}, "params": { "q": { "type": "string" } } },
                "b": { "description": "", "props": {}, "params": { "q": { "type": "string" } } }
            }
        }))
        .unwrap_err();

        assert!(matches!(
            error,
            crate::error::Error::InvalidCatalogue { .. }
        ));
    }

    #[test]
    fn param_default_must_match_its_type() {
        let error = Catalogue::parse(&json!({
            "schemaVersion": "1",
            "components": {
                "a": {
                    "description": "",
                    "props": {},
                    "params": { "q": { "type": "string", "default": 1 } }
                }
            }
        }))
        .unwrap_err();

        assert!(matches!(
            error,
            crate::error::Error::InvalidCatalogue { .. }
        ));
    }
}
