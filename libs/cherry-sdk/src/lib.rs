// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! # cherry-sdk
//!
//! The Cherry client SDK core. It is deliberately small and pure: given a
//! catalogue and a raw layout tree (both JSON, exactly as the server serves
//! them), it validates the catalogue and type-checks the tree into a **render
//! plan** — a shape a host UI can walk without reimplementing any resolution.
//!
//! It is the one implementation shared by every host; the `wasm` module
//! re-exports [`canonical_catalogue`] and [`parse_node`] to JS. The HTTP
//! protocol (create → render → poll) stays a host concern.
//!
//! The render plan tags every prop value with its kind, so a host can tell a
//! nested node from an object-shaped value without shape heuristics:
//!
//! ```text
//! PlanNode  = { "type": <slug>, "props": { <name>: PlanValue },
//!               "bind": { <prop>: <store key> }, "children": [PlanNode] }
//! PlanValue = { "kind": "scalar", "value": string | number | boolean }
//!           | { "kind": "node",   "value": PlanNode }
//!           | { "kind": "array",  "value": [PlanValue] }
//!           | { "kind": "object", "value": { <name>: PlanValue } }
//! ```

mod error;
mod plan;

#[cfg(target_arch = "wasm32")]
mod wasm;

use cherry_sdui::Catalogue;
use serde_json::Value;

pub use error::Error;

/// Parse and validate a catalogue JSON string, returning the typed
/// [`Catalogue`].
///
/// # Errors
///
/// Returns [`Error::Json`] if the input is not valid JSON and
/// [`Error::Sdui`] if it does not match the catalogue contract.
pub fn parse_catalogue(catalogue: &str) -> Result<Catalogue, Error> {
    let value: Value = serde_json::from_str(catalogue)?;
    Ok(Catalogue::parse(&value)?)
}

/// Parse and validate a catalogue, returning its canonical JSON form.
///
/// # Errors
///
/// As [`parse_catalogue`].
pub fn canonical_catalogue(catalogue: &str) -> Result<String, Error> {
    Ok(serde_json::to_string(&parse_catalogue(catalogue)?)?)
}

/// Type-check a raw layout tree against a catalogue and return the **render
/// plan** as JSON (see the crate docs for the shape).
///
/// This is the host's entry point: an unknown components, a missing or unknown
/// prop, or a type mismatch is an error, never a plan.
///
/// # Errors
///
/// Returns [`Error::Json`] for malformed input and [`Error::Sdui`] for a tree
/// the catalogue rejects.
pub fn parse_node(catalogue_json: &str, tree: &str) -> Result<String, Error> {
    let catalogue = parse_catalogue(catalogue_json)?;
    let value: Value = serde_json::from_str(tree)?;
    let node = catalogue.parse_node(&value)?;
    Ok(serde_json::to_string(&plan::plan(&node))?)
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    const CATALOGUE: &str = r#"{
        "schemaVersion": "1",
        "components": {
            "screen": { "description": "root", "props": {} },
            "text": {
                "description": "label",
                "props": { "text": { "description": "the text", "required": true, "type": "string" } }
            },
            "card": {
                "description": "card",
                "props": { "heading": { "description": "heading node", "type": "node" } }
            }
        }
    }"#;

    #[test]
    fn canonical_catalogue_round_trips() {
        let canonical = canonical_catalogue(CATALOGUE).unwrap();
        let value: Value = serde_json::from_str(&canonical).unwrap();

        assert_eq!(value["schemaVersion"], "1");
        assert!(value["components"]["screen"].is_object());
    }

    #[test]
    fn parse_node_tags_values_with_their_kind() {
        let tree = r#"{
            "type": "screen",
            "children": [{
                "type": "card",
                "props": { "heading": { "type": "text", "props": { "text": "hi" } } }
            }]
        }"#;

        let plan = parse_node(CATALOGUE, tree).unwrap();
        let value: Value = serde_json::from_str(&plan).unwrap();

        assert_eq!(value["type"], "screen");

        let heading = &value["children"][0]["props"]["heading"];
        assert_eq!(heading["kind"], "node");
        assert_eq!(heading["value"]["type"], "text");
        assert_eq!(heading["value"]["props"]["text"]["kind"], "scalar");
        assert_eq!(heading["value"]["props"]["text"]["value"], "hi");
    }

    #[test]
    fn parse_node_rejects_an_unknown_component() {
        assert!(parse_node(CATALOGUE, r#"{"type":"nope"}"#).is_err());
    }

    #[test]
    fn parse_node_carries_store_bindings_into_the_plan() {
        let tree = r#"{
            "type": "screen",
            "children": [{
                "type": "CherryStore",
                "props": { "query": "" },
                "children": [{
                    "type": "text",
                    "props": { "text": "" },
                    "bind": { "text": "query" }
                }]
            }]
        }"#;

        let plan = parse_node(CATALOGUE, tree).unwrap();
        let value: Value = serde_json::from_str(&plan).unwrap();

        assert_eq!(value["children"][0]["type"], "CherryStore");
        assert_eq!(value["children"][0]["children"][0]["bind"]["text"], "query");
    }

    #[test]
    fn parse_catalogue_rejects_malformed_json() {
        assert!(matches!(parse_catalogue("{").unwrap_err(), Error::Json(_)));
    }
}
