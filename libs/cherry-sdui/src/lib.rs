// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! # cherry-sdui
//!
//! The open server-driven UI schema. Two things live here, and they are
//! deliberately different in strength:
//!
//! - A [`Catalogue`] is **strongly typed**: every components has a name, a
//!   description, and a map of named props, each narrowed to a [`PropType`].
//! - A [`SduiNode`] is **loosely typed**: a uniform tree of `{ type, props,
//!   children }` where every node has the same shape and the root is just
//!   another node (by convention a `screen`).
//!
//! [`Catalogue::parse_node`] is the bridge, and it is the whole point of the
//! crate: the catalogue *is* the type checker for the tree. The tree is
//! **parsed, not validated** — walking the catalogue's [`PropType`]s
//! constructs a fully typed [`PropValue`] tree, so an invalid tree never
//! becomes a [`SduiNode`] at all.
//!
//! The JSON contract is exactly this:
//!
//! ```text
//! SduiNode            = { "type": <slug>, "props": { <name>: PropValue },
//!                         "bind": { <prop>: <store key> }, "children": [SduiNode] }
//! PropValue           = string | number | boolean | SduiNode | [PropValue] | { <name>: PropValue }
//! Catalogue           = { "schemaVersion": "1", "components": { <slug>: ComponentsDefinition } }
//! ComponentsDefinition = { "description": string, "props": { <name>: PropDefinition },
//!                         "params": { <name>: ParamDefinition } }
//! PropDefinition      = { "description": string, "required": bool, "type": PropType }
//! PropType            = "string" | "number" | "boolean"
//!                     | { "type": "enum", "values": [Scalar] }
//!                     | "node"
//!                     | { "type": "array", "items": PropType }
//!                     | { "type": "object", "fields": { <name>: PropDefinition } }
//! ParamDefinition     = { "description": string, "type": "string"|"number"|"boolean",
//!                         "default": Scalar }
//! ```
//!
//! The authoritative catalogue contract is the JSON Schema returned by
//! [`catalogue_schema_v1`] (`schema/catalogue.schema.v1.json`); the grammar
//! above mirrors it, and [`Catalogue::parse`] enforces the same constraints
//! through its typed shape.
//!
//! A components may declare the view query `params` it supports; the catalogue
//! exposes their union. A stored layout query references them with `{{name}}`
//! tokens, which the render layer rewrites to bound placeholders.
//!
//! The reserved `CherryStore` components declares a client state scope: its
//! props are that scope's keys and initial scalar values, and descendant nodes
//! attach to them with `bind`. Actions and expressions have no representation
//! here on purpose: the schema describes *structure*, *state wiring*, and
//! *filter vocabulary*; every host owns what a components does.
//!
//! ```no_run
//! use cherry_sdui::Catalogue;
//! use serde_json::json;
//!
//! let catalogue = Catalogue::parse(&json!({
//!     "schemaVersion": "1",
//!     "components": {
//!         "screen": { "description": "A page", "props": {} },
//!         "text": {
//!             "description": "A label",
//!             "props": { "text": { "description": "The label", "required": true, "type": "string" } },
//!         },
//!     },
//! }))?;
//!
//! let node = catalogue.parse_node(&json!({
//!     "type": "screen",
//!     "children": [{ "type": "text", "props": { "text": "hello" } }],
//! }))?;
//!
//! assert_eq!(node.components.as_str(), "screen");
//! # Ok::<_, cherry_sdui::Error>(())
//! ```

mod catalogue;
mod error;
mod node;
mod param;
mod prop;
mod scalar;
mod schema;

pub use catalogue::{
    Catalogue, ComponentsDefinition, ComponentsSlug, SchemaVersion, catalogue_schema_v1,
};

pub use error::Error;
pub use node::{CHERRY_STORE, PropValue, QUERY_PARAM_PROP, SduiNode};
pub use param::{ParamDefinition, ParamType};
pub use prop::{PropDefinition, PropType};
pub use scalar::Scalar;
pub use schema::node_schema;
