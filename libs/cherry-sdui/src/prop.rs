// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Property definitions: the strong half of the schema.
//!
//! A [`PropDefinition`] is a prop's name (its map key), description,
//! requiredness, and [`PropType`]. A [`PropType`] is recursive: arrays carry an
//! item type, objects carry named fields, and a `node` type lets a prop hold a
//! whole child [`crate::SduiNode`] (`items` is reserved for the positional
//! `children` list, so named singular slots use a `node` prop instead).
//!
//! These are ordinary serde data types. The authoritative contract is the JSON
//! Schema in `schema/catalogue.schema.v1.json`; [`PropType`]'s deserializer
//! mirrors that schema's polymorphic shape (a bare primitive tag, or a tagged
//! `enum`/`array`/`object`).

use serde::de::Error as _;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

use crate::scalar::Scalar;

/// A property's type: primitives, an enum of scalars, a child node, or a
/// recursively shaped array/object.
#[derive(Debug, Clone, PartialEq)]
pub enum PropType {
    /// A string.
    String,
    /// A number.
    Number,
    /// A boolean.
    Bool,
    /// One of a fixed, homogeneous set of scalar values.
    Enum(Vec<Scalar>),
    /// A nested [`crate::SduiNode`].
    Node,
    /// A list whose members share one type.
    Array(Box<PropType>),
    /// An object with named fields, each a [`PropDefinition`].
    Object(BTreeMap<String, PropDefinition>),
}

impl Serialize for PropType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            PropType::String => serializer.serialize_str("string"),
            PropType::Number => serializer.serialize_str("number"),
            PropType::Bool => serializer.serialize_str("boolean"),
            PropType::Node => serializer.serialize_str("node"),

            PropType::Enum(values) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "enum")?;
                map.serialize_entry("values", values)?;
                map.end()
            }

            PropType::Array(items) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "array")?;
                map.serialize_entry("items", items.as_ref())?;
                map.end()
            }

            PropType::Object(fields) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "object")?;
                map.serialize_entry("fields", fields)?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for PropType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match PropTypeWire::deserialize(deserializer)? {
            PropTypeWire::Tag(tag) => match tag.as_str() {
                "string" => Ok(PropType::String),
                "number" => Ok(PropType::Number),
                "boolean" => Ok(PropType::Bool),
                "node" => Ok(PropType::Node),
                other => Err(D::Error::custom(format!("unknown prop type `{other}`"))),
            },

            PropTypeWire::Enum(wire) => {
                let values = wire.values;

                if values.is_empty() {
                    return Err(D::Error::custom(
                        "an enum prop type must declare at least one value",
                    ));
                }

                let homogeneous = values.windows(2).all(|pair| {
                    std::mem::discriminant(&pair[0]) == std::mem::discriminant(&pair[1])
                });

                if !homogeneous {
                    return Err(D::Error::custom(
                        "an enum prop type's values must share one scalar type",
                    ));
                }

                Ok(PropType::Enum(values))
            }
            PropTypeWire::Array(wire) => Ok(PropType::Array(wire.items)),
            PropTypeWire::Object(wire) => Ok(PropType::Object(wire.fields)),
        }
    }
}

/// The wire shape of a [`PropType`]: a bare primitive tag or a tagged object.
#[derive(Deserialize)]
#[serde(untagged)]
enum PropTypeWire {
    /// `"string" | "number" | "boolean" | "node"`.
    Tag(String),
    /// `{ "type": "enum", "values": [...] }`.
    Enum(EnumWire),
    /// `{ "type": "array", "items": <PropType> }`.
    Array(ArrayWire),
    /// `{ "type": "object", "fields": { ... } }`.
    Object(ObjectWire),
}

/// The `{ "type": "enum", "values": [...] }` shape.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnumWire {
    #[serde(rename = "type")]
    _tag: EnumTag,
    values: Vec<Scalar>,
}

/// The `enum` type tag.
#[derive(Deserialize)]
enum EnumTag {
    /// The only valid value.
    #[serde(rename = "enum")]
    Enum,
}

/// The `{ "type": "array", "items": <PropType> }` shape.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArrayWire {
    #[serde(rename = "type")]
    _tag: ArrayTag,
    items: Box<PropType>,
}

/// The `array` type tag.
#[derive(Deserialize)]
enum ArrayTag {
    /// The only valid value.
    #[serde(rename = "array")]
    Array,
}

/// The `{ "type": "object", "fields": { ... } }` shape.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObjectWire {
    #[serde(rename = "type")]
    _tag: ObjectTag,
    fields: BTreeMap<String, PropDefinition>,
}

/// The `object` type tag.
#[derive(Deserialize)]
enum ObjectTag {
    /// The only valid value.
    #[serde(rename = "object")]
    Object,
}

/// A named property on a [`crate::ComponentsDefinition`]: how it is described
/// to the model, whether the model must supply it, and its type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "A property definition: a description, whether it is required, and its type."
    )
)]
pub struct PropDefinition {
    /// A short description of the property.
    #[serde(default)]
    pub description: String,
    /// Whether a node must supply this prop.
    #[serde(default)]
    pub required: bool,
    /// The prop's type.
    #[serde(rename = "type")]
    #[cfg_attr(feature = "openapi", schema(value_type = PropTypeDocument))]
    pub ty: PropType,
}

/// The OpenAPI shape of a [`PropType`]: the wire union of a bare primitive
/// tag, or a tagged `enum`/`array`/`object`.
#[cfg(feature = "openapi")]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[derive(utoipa::ToSchema)]
#[schema(description = "A property's type: a primitive tag, or a tagged enum, array, or object.")]
#[serde(untagged)]
pub enum PropTypeDocument {
    /// `"string" | "number" | "boolean" | "node"`.
    Primitive(PropTypePrimitive),
    /// `{ "type": "enum", "values": [...] }`.
    Enum(PropTypeEnumDocument),
    /// `{ "type": "array", "items": <PropType> }`.
    Array(PropTypeArrayDocument),
    /// `{ "type": "object", "fields": { ... } }`.
    Object(PropTypeObjectDocument),
}

/// The primitive tags a [`PropType`] may be.
#[cfg(feature = "openapi")]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[derive(utoipa::ToSchema)]
#[schema(description = "A primitive property type.")]
pub enum PropTypePrimitive {
    /// A string.
    #[serde(rename = "string")]
    String,
    /// A number.
    #[serde(rename = "number")]
    Number,
    /// A boolean.
    #[serde(rename = "boolean")]
    Boolean,
    /// A child node.
    #[serde(rename = "node")]
    Node,
}

/// The `{ "type": "enum", "values": [...] }` [`PropType`] form.
#[cfg(feature = "openapi")]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[derive(utoipa::ToSchema)]
#[schema(description = "An enum property type.")]
pub struct PropTypeEnumDocument {
    /// The type discriminator.
    #[serde(rename = "type")]
    pub ty: PropTypeEnumTag,
    /// The permitted values.
    pub values: Vec<Scalar>,
}

/// The `enum` [`PropType`] discriminator.
#[cfg(feature = "openapi")]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[derive(utoipa::ToSchema)]
#[schema(description = "The enum type discriminator.")]
pub enum PropTypeEnumTag {
    /// The only valid value.
    #[serde(rename = "enum")]
    Enum,
}

/// The `{ "type": "array", "items": <PropType> }` [`PropType`] form.
#[cfg(feature = "openapi")]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[derive(utoipa::ToSchema)]
#[schema(description = "An array property type.")]
pub struct PropTypeArrayDocument {
    /// The type discriminator.
    #[serde(rename = "type")]
    pub ty: PropTypeArrayTag,
    /// The members' shared type.
    #[schema(no_recursion)]
    pub items: Box<PropTypeDocument>,
}

/// The `array` [`PropType`] discriminator.
#[cfg(feature = "openapi")]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[derive(utoipa::ToSchema)]
#[schema(description = "The array type discriminator.")]
pub enum PropTypeArrayTag {
    /// The only valid value.
    #[serde(rename = "array")]
    Array,
}

/// The `{ "type": "object", "fields": { ... } }` [`PropType`] form.
#[cfg(feature = "openapi")]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[derive(utoipa::ToSchema)]
#[schema(description = "An object property type.")]
pub struct PropTypeObjectDocument {
    /// The type discriminator.
    #[serde(rename = "type")]
    pub ty: PropTypeObjectTag,
    /// The object's named fields.
    #[schema(no_recursion)]
    pub fields: BTreeMap<String, PropDefinition>,
}

/// The `object` [`PropType`] discriminator.
#[cfg(feature = "openapi")]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[derive(utoipa::ToSchema)]
#[schema(description = "The object type discriminator.")]
pub enum PropTypeObjectTag {
    /// The only valid value.
    #[serde(rename = "object")]
    Object,
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn scalar_prop_types_serialize_to_their_wire_names() {
        assert_eq!(
            serde_json::to_value(PropType::Bool).unwrap(),
            serde_json::json!("boolean")
        );
        assert_eq!(
            serde_json::to_value(PropType::Node).unwrap(),
            serde_json::json!("node")
        );
    }
}
