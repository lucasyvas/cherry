// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `wasm-bindgen` surface: thin string-in/string-out wrappers over the
//! core, so the JS host pays no type-marshalling complexity.

use wasm_bindgen::prelude::*;

/// Validate a catalogue and return its canonical JSON form.
///
/// # Errors
///
/// Throws a JS error (as a string) when the catalogue is malformed.
#[wasm_bindgen(js_name = canonicalCatalogue)]
pub fn canonical_catalogue(catalogue: &str) -> Result<String, JsError> {
    crate::canonical_catalogue(catalogue).map_err(js_error)
}

/// Type-check a layout tree against a catalogue and return the render plan.
///
/// # Errors
///
/// Throws a JS error (as a string) when the catalogue or tree is rejected.
#[wasm_bindgen(js_name = parseNode)]
pub fn parse_node(catalogue: &str, tree: &str) -> Result<String, JsError> {
    crate::parse_node(catalogue, tree).map_err(js_error)
}

/// Map a core error to a JS exception carrying its message.
fn js_error(error: crate::Error) -> JsError {
    JsError::new(&error.to_string())
}
