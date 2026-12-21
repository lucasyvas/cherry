// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Request-body fixtures shared by the e2e tests.

use cherry_core::{ComponentsId, SurfaceLayout};
use serde_json::{Value, json};

/// A minimal valid A2UI catalog: a single root `screen` component.
pub fn catalogue_document() -> Value {
    json!({
        "protocolVersion": "1.0",
        "catalogId": "urn:cherry:catalog:test",
        "components": {
            "screen": {
                "type": "object",
                "allowedParents": ["Surface"],
                "properties": { "component": { "const": "screen" } },
                "required": ["component"],
                "additionalProperties": false
            }
        }
    })
}

/// A minimal valid A2UI surface: a root screen with no children.
pub fn surface_layout() -> SurfaceLayout {
    serde_json::from_value(json!({
        "components": [{ "id": "root", "component": "screen" }]
    }))
    .unwrap()
}

/// A catalogue create body.
pub fn catalogue(name: &str) -> Value {
    json!({ "name": name, "catalogue": catalogue_document() })
}

/// A database register body.
pub fn database(name: &str) -> Value {
    json!({
        "name": name,
        "url": "postgres://user:pass@localhost/db",
        "schema": "public",
        "dialect": "POSTGRES"
    })
}

/// A database register body pointing at the live test database, so a stored
/// layout's query can actually be materialized.
pub fn reachable_database(name: &str, url: &str) -> Value {
    json!({ "name": name, "url": url, "schema": "public", "dialect": "POSTGRES" })
}

/// A model create body.
pub fn model(name: &str) -> Value {
    json!({
        "model": name,
        "open_ai_url": "http://localhost:8080/v1",
        "api_key": "sk-test"
    })
}

/// An app create body.
pub fn app(name: &str, components_id: ComponentsId) -> Value {
    json!({ "name": name, "components_id": components_id })
}

/// A view create body.
pub fn view(prompt: &str, database: &str) -> Value {
    json!({ "prompt": prompt, "database": database })
}
