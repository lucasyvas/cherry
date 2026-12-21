// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Cherry's `{{name}}` query-parameter definitions. A2UI has no equivalent of
//! view query parameters, so Cherry stores them as catalog extension metadata.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

/// A primitive scalar value used as a parameter default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "A primitive value: a string, number, or boolean.")
)]
pub enum Scalar {
    /// A UTF-8 string.
    String(String),
    /// A floating-point number.
    Number(f64),
    /// A boolean.
    Bool(bool),
}

impl Scalar {
    /// The scalar as a JSON value.
    pub fn to_json(&self) -> Value {
        match self {
            Self::String(value) => Value::String(value.clone()),
            Self::Number(value) => json!(value),
            Self::Bool(value) => Value::Bool(*value),
        }
    }
}

/// A supported view query parameter: its description, primitive type, and an
/// optional default used when a request omits it.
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

/// Deserialize an optional default, rejecting an explicit `null` while leaving
/// an absent one as `None`.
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

    /// Resolve a raw request value (or the declared default) into the JSON
    /// value used as the control's initial `/ui/<name>` state.
    ///
    /// # Errors
    ///
    /// Returns a diagnostic when a supplied value does not parse as the
    /// declared type.
    pub fn ui_value(&self, name: &str, raw: Option<&str>) -> Result<Value, String> {
        let Some(raw) = raw else {
            return Ok(self.default.as_ref().map_or(Value::Null, Scalar::to_json));
        };

        match self.ty {
            ParamType::String => Ok(Value::String(raw.to_owned())),

            ParamType::Number => raw
                .parse::<f64>()
                .map(|value| json!(value))
                .map_err(|_| format!("query parameter `{name}` must be a number")),

            ParamType::Bool => match raw {
                "true" | "1" => Ok(Value::Bool(true)),
                "false" | "0" => Ok(Value::Bool(false)),
                _ => Err(format!("query parameter `{name}` must be a boolean")),
            },
        }
    }
}
