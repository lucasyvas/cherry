// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The render plan: a serializable mirror of [`cherry_sdui::SduiNode`] where
//! every prop value is tagged with its kind, so a host can distinguish a
//! nested node from an object-shaped value.

use cherry_sdui::{ComponentsSlug, PropValue, Scalar, SduiNode};
use serde::Serialize;
use std::collections::BTreeMap;

/// A node in the render plan.
#[derive(Debug, Serialize)]
pub(crate) struct PlanNode {
    #[serde(rename = "type")]
    components: ComponentsSlug,
    props: BTreeMap<String, PlanValue>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    bind: BTreeMap<String, String>,
    children: Vec<PlanNode>,
}

/// A tagged prop value in the render plan.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub(crate) enum PlanValue {
    /// A primitive value.
    Scalar(Scalar),
    /// A nested components.
    Node(Box<PlanNode>),
    /// A list of values.
    Array(Vec<PlanValue>),
    /// A named-field object.
    Object(BTreeMap<String, PlanValue>),
}

/// Convert a typed node into its render-plan mirror.
pub(crate) fn plan(node: &SduiNode) -> PlanNode {
    PlanNode {
        components: node.components.clone(),

        props: node
            .props
            .iter()
            .map(|(name, value)| (name.clone(), plan_value(value)))
            .collect(),

        bind: node.bind.clone(),
        children: node.children.iter().map(plan).collect(),
    }
}

/// Convert one typed prop value into its tagged plan value.
fn plan_value(value: &PropValue) -> PlanValue {
    match value {
        PropValue::Scalar(scalar) => PlanValue::Scalar(scalar.clone()),
        PropValue::Node(node) => PlanValue::Node(Box::new(plan(node))),
        PropValue::Array(values) => PlanValue::Array(values.iter().map(plan_value).collect()),
        PropValue::Object(fields) => PlanValue::Object(
            fields
                .iter()
                .map(|(name, value)| (name.clone(), plan_value(value)))
                .collect(),
        ),
    }
}
