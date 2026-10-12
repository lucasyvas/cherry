// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Scalar property values: the leaf type of a [`crate::PropValue`] tree.

use serde::{Deserialize, Serialize};

use crate::error::Error;

/// A primitive, untyped leaf. Scalar values appear both as default prop
/// values and as the members of an enum [`crate::PropType`].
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
    /// Parse a scalar from raw JSON, rejecting non-scalar values. Used by the
    /// tree type-checker ([`crate::Catalogue::parse_node`]).
    pub(crate) fn parse(value: &serde_json::Value) -> Result<Self, Error> {
        match value {
            serde_json::Value::String(string) => Ok(Scalar::String(string.clone())),

            serde_json::Value::Number(number) => {
                number
                    .as_f64()
                    .map(Scalar::Number)
                    .ok_or_else(|| Error::InvalidCatalogue {
                        detail: "a number is not representable as `f64`".into(),
                    })
            }

            serde_json::Value::Bool(boolean) => Ok(Scalar::Bool(*boolean)),

            other => Err(Error::InvalidCatalogue {
                detail: format!("expected a scalar value, found {}", json_type(other)),
            }),
        }
    }
}

/// The JSON type name of a value, used in diagnostics.
pub(crate) fn json_type(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use serde_json::json;

    #[test]
    fn parse_reads_every_scalar_kind() {
        assert_eq!(
            Scalar::parse(&json!("hi")).unwrap(),
            Scalar::String("hi".into())
        );
        assert_eq!(Scalar::parse(&json!(1.5)).unwrap(), Scalar::Number(1.5));
        assert_eq!(Scalar::parse(&json!(true)).unwrap(), Scalar::Bool(true));
    }

    #[test]
    fn parse_rejects_non_scalars() {
        for value in [json!(null), json!([1, 2]), json!({ "a": 1 })] {
            assert!(Scalar::parse(&value).is_err());
        }
    }

    #[test]
    fn json_type_names_every_json_kind() {
        assert_eq!(json_type(&json!(null)), "null");
        assert_eq!(json_type(&json!(true)), "boolean");
        assert_eq!(json_type(&json!(1)), "number");
        assert_eq!(json_type(&json!("s")), "string");
        assert_eq!(json_type(&json!([])), "array");
        assert_eq!(json_type(&json!({})), "object");
    }
}
