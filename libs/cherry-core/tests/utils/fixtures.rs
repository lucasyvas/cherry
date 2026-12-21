// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Fixture types and documents shared by the integration tests.

use cherry_core::{App, ComponentsVersion, Database, SurfaceLayout, View};
use uuid::Uuid;

/// A renderable view and the resources it hangs off.
pub struct ViewFixture {
    /// The view's inherited catalogue's first version.
    pub catalogue: ComponentsVersion,
    /// The database the view is bound to.
    pub database: Database,
    /// The owning app.
    pub app: App,
    /// The view itself, with no layouts yet.
    pub view: View,
}

/// A minimal valid A2UI catalog: a single root `screen` component.
pub fn catalogue_document() -> serde_json::Value {
    serde_json::json!({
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
    serde_json::from_value(serde_json::json!({
        "components": [{ "id": "root", "component": "screen" }]
    }))
    .unwrap()
}

/// A short, globally unique name suffix. Random so the separate test binaries
/// sharing the seeded org never collide.
pub(crate) fn unique(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}
