// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The static SDUI node schema handed to the model.
//!
//! This is the **envelope** only — the node shape (`type`/`props`/`bind`/
//! `children`) that holds for every catalogue. It deliberately does not
//! enumerate components or their props: the model discovers those at runtime
//! through the catalogue tools, while [`crate::Catalogue::parse_node`] remains
//! the authority that type-checks the emitted tree. Keeping the schema
//! catalogue-independent keeps it a small constant no matter how large the
//! catalogue grows.

use serde_json::{Value, json};

/// The JSON Schema for a server-driven UI node tree.
///
/// Component names and props are not inlined; the model is told to consult the
/// catalogue tools, and the parse step validates the real tree.
pub fn node_schema() -> Value {
    json!({
        "type": "object",
        "description": "A server-driven UI node.",
        "properties": {
            "type": {
                "type": "string",
                "description": "A component name from get_ui_components_index, or CherryStore.",
            },
            "props": {
                "type": "object",
                "description": "The node's props, keyed by prop name (see get_ui_component).",
                "additionalProperties": true,
            },
            "bind": {
                "type": "object",
                "description": "Props bound to a client store key declared by an enclosing \
                                CherryStore. Maps a prop name to that key.",
                "additionalProperties": { "type": "string" },
            },
            "children": {
                "type": "array",
                "description": "The node's child nodes.",
                "items": { "$ref": "#" },
            },
        },
        "required": ["type"],
        "additionalProperties": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_describes_the_node_envelope() {
        let schema = node_schema();

        assert_eq!(schema["type"], "object");
        assert_eq!(schema["properties"]["children"]["items"]["$ref"], "#");
        assert_eq!(schema["properties"]["type"]["type"], "string");
        assert_eq!(schema["additionalProperties"].as_bool(), Some(false));

        // Catalogue-independent: no slug enumeration, no per-component props.
        assert!(schema["properties"]["type"].get("enum").is_none());
        assert!(schema["properties"]["props"].get("anyOf").is_none());
    }
}
