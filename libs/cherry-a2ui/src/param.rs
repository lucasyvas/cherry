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

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn converts_scalars_to_json() {
        assert_eq!(Scalar::String("x".into()).to_json(), json!("x"));
        assert_eq!(Scalar::Number(2.5).to_json(), json!(2.5));
        assert_eq!(Scalar::Bool(true).to_json(), json!(true));
    }

    #[test]
    fn validates_defaults_against_declared_types() {
        let definition = |ty: ParamType, default: Option<Scalar>| ParamDefinition {
            description: String::new(),
            ty,
            default,
        };

        assert!(definition(ParamType::String, None).default_matches_type());

        assert!(
            definition(ParamType::String, Some(Scalar::String("x".into()))).default_matches_type()
        );

        assert!(!definition(ParamType::String, Some(Scalar::Number(1.0))).default_matches_type());
        assert!(definition(ParamType::Number, Some(Scalar::Number(1.0))).default_matches_type());
        assert!(!definition(ParamType::Number, Some(Scalar::Bool(true))).default_matches_type());
        assert!(definition(ParamType::Bool, Some(Scalar::Bool(false))).default_matches_type());

        assert!(
            !definition(ParamType::Bool, Some(Scalar::String("true".into())))
                .default_matches_type()
        );
    }

    #[test]
    fn resolves_request_values_and_defaults() {
        let string = ParamDefinition {
            description: String::new(),
            ty: ParamType::String,
            default: Some(Scalar::String("default".into())),
        };

        assert_eq!(string.ui_value("q", None).unwrap(), json!("default"));
        assert_eq!(string.ui_value("q", Some("raw")).unwrap(), json!("raw"));

        let no_default = ParamDefinition {
            description: String::new(),
            ty: ParamType::Number,
            default: None,
        };

        assert_eq!(no_default.ui_value("limit", None).unwrap(), Value::Null);

        assert_eq!(
            no_default.ui_value("limit", Some("2.5")).unwrap(),
            json!(2.5)
        );

        assert!(no_default.ui_value("limit", Some("nope")).is_err());

        let boolean = ParamDefinition {
            description: String::new(),
            ty: ParamType::Bool,
            default: Some(Scalar::Bool(false)),
        };

        assert_eq!(boolean.ui_value("flag", None).unwrap(), json!(false));
        assert_eq!(boolean.ui_value("flag", Some("true")).unwrap(), json!(true));
        assert_eq!(boolean.ui_value("flag", Some("1")).unwrap(), json!(true));

        assert_eq!(
            boolean.ui_value("flag", Some("false")).unwrap(),
            json!(false)
        );

        assert_eq!(boolean.ui_value("flag", Some("0")).unwrap(), json!(false));
        assert!(boolean.ui_value("flag", Some("yes")).is_err());
    }

    #[test]
    fn deserializes_optional_defaults_and_rejects_unknown_fields() {
        let definition: ParamDefinition = serde_json::from_value(json!({
            "type": "string",
            "description": "q"
        }))
        .unwrap();

        assert_eq!(definition.default, None);
        assert_eq!(definition.description, "q");

        let with_default: ParamDefinition = serde_json::from_value(json!({
            "type": "boolean",
            "default": true
        }))
        .unwrap();

        assert_eq!(with_default.default, Some(Scalar::Bool(true)));
        assert_eq!(with_default.description, "");

        let explicit_null = serde_json::from_value::<ParamDefinition>(json!({
            "type": "string",
            "default": null
        }));

        assert!(explicit_null.is_err());

        let unknown = serde_json::from_value::<ParamDefinition>(json!({
            "type": "string",
            "extra": true
        }));

        assert!(unknown.is_err());

        let serialized = serde_json::to_value(&definition).unwrap();

        assert_eq!(serialized["type"], "string");
        assert!(serialized.get("default").is_none());
    }

    #[test]
    fn round_trips_scalars_and_param_types_through_json() {
        for scalar in [
            Scalar::String("x".into()),
            Scalar::Number(1.5),
            Scalar::Bool(false),
        ] {
            let value = serde_json::to_value(&scalar).unwrap();
            let round_tripped: Scalar = serde_json::from_value(value).unwrap();

            assert_eq!(round_tripped, scalar);
        }

        for (ty, expected) in [
            (ParamType::String, "string"),
            (ParamType::Number, "number"),
            (ParamType::Bool, "boolean"),
        ] {
            assert_eq!(serde_json::to_value(&ty).unwrap(), json!(expected));

            let round_tripped: ParamType = serde_json::from_value(json!(expected)).unwrap();

            assert_eq!(round_tripped, ty);
        }
    }
}
