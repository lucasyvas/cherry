// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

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

            PropTypeWire::Enum(wire) => Ok(PropType::Enum(wire.values)),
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
pub struct PropDefinition {
    /// A short description the model reads to understand the prop.
    #[serde(default)]
    pub description: String,
    /// Whether a node must supply this prop.
    #[serde(default)]
    pub required: bool,
    /// The prop's type.
    #[serde(rename = "type")]
    pub ty: PropType,
}
