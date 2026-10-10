// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Fixture types and documents shared by the integration tests.

use cherry_core::{App, ComponentsVersion, Database, View};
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

/// A minimal valid catalogue: one component with no props.
pub fn catalogue_document() -> serde_json::Value {
    serde_json::json!({
        "schemaVersion": "1",
        "components": { "box": { "description": "test box" } }
    })
}

/// A short, globally unique name suffix. Random so the separate test binaries
/// sharing the seeded org never collide.
pub(crate) fn unique(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}
