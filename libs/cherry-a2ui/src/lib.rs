// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! # cherry-a2ui
//!
//! The A2UI v1.0 contract Cherry emits and validates. The crate is deliberately
//! a *producer-side* subset:
//!
//! - [`Catalog`] parses and validates an A2UI JSON Schema catalog (vendored
//!   v1.0 common types) with Cherry query parameters carried as catalog
//!   extension metadata.
//! - [`SurfaceLayout`] is the complete generated component graph plus optional
//!   static data-model defaults.
//! - [`Catalog::parse_surface`] normalizes Cherry filters and validates
//!   components, props, child references, placement, and query parameters.
//! - [`RenderedSurface`] combines the stored layout with fresh query data and
//!   wraps a complete snapshot in A2UI v1.0 messages.
//!
//! Rendering, bindings, templates, and expression evaluation run in the
//! client's official `@a2ui/react`/`@a2ui/web_core` renderer; this crate does
//! not reimplement that runtime.

mod catalog;
mod error;
mod param;
mod surface;

pub use catalog::{
    A2UI_PROTOCOL_VERSION, CATALOG_DEFINITION_URI, COMMON_TYPES_URI, Catalog, ComponentDefinition,
};

pub use error::Error;
pub use param::{ParamDefinition, ParamType, Scalar};
pub use surface::{RenderedSurface, SurfaceLayout, output_schema};

/// Build the stable A2UI catalog id for a Cherry components catalogue id.
pub fn catalog_id_for(components_id: &str) -> String {
    format!("urn:cherry:catalog:{components_id}")
}

#[cfg(test)]
mod tests {
    use super::catalog_id_for;

    #[test]
    fn a_catalog_id_uses_the_stable_urn_prefix() {
        assert_eq!(
            catalog_id_for("components-1"),
            "urn:cherry:catalog:components-1"
        );
    }
}
