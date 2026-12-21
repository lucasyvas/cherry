// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Check that generated data bindings resolve against the query result the
//! model last fetched. This catches invented keys (which would otherwise
//! render as silently blank cells) before the surface is persisted.

use cherry_a2ui::SurfaceLayout;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

use crate::error::Error;
use crate::result::Result;

/// A template scope: the component subtree below it binds relative paths
/// against one of `items`.
struct TemplateScope<'a> {
    path: &'a str,
    items: Vec<&'a Value>,
}

/// Verify all `/data/...` bindings and template-relative bindings in `layout`
/// against `data`. Other root paths (`/ui/...`, static defaults) are skipped.
pub(crate) fn verify(layout: &SurfaceLayout, data: &Value) -> Result<()> {
    let components = component_map(layout);
    let mut absolute = BTreeSet::new();

    for object in components.values() {
        for value in object.values() {
            collect_path_bindings(value, &mut absolute);
        }

        if let Some(path) = template_path(object) {
            absolute.insert(path.to_owned());
        }
    }

    let mut issues = Vec::new();

    for path in &absolute {
        if let Some(issue) = absolute_issue(path, data, layout.data_model()) {
            issues.push(issue);
        }
    }

    let mut visited = BTreeSet::new();

    validate_graph("root", &components, data, None, &mut visited, &mut issues);

    if issues.is_empty() {
        return Ok(());
    }

    Err(Error::InvalidBinding {
        detail: issues.join("; "),
    })
}

fn component_map(layout: &SurfaceLayout) -> BTreeMap<&str, &Map<String, Value>> {
    let mut map = BTreeMap::new();

    for component in layout.components() {
        let Some(object) = component.as_object() else {
            continue;
        };

        let Some(id) = object.get("id").and_then(Value::as_str) else {
            continue;
        };

        map.insert(id, object);
    }

    map
}

fn template_path(object: &Map<String, Value>) -> Option<&str> {
    object
        .get("children")
        .and_then(Value::as_object)
        .and_then(|template| template.get("path"))
        .and_then(Value::as_str)
}

fn collect_path_bindings(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => collect_object_bindings(map, out),

        Value::Array(items) => {
            for item in items {
                collect_path_bindings(item, out);
            }
        }
        _ => {}
    }
}

fn collect_object_bindings(map: &Map<String, Value>, out: &mut BTreeSet<String>) {
    if let Some(path) = map.get("@path").and_then(Value::as_str) {
        out.insert(path.to_owned());
    }

    for value in map.values() {
        collect_path_bindings(value, out);
    }
}

/// Return an error message when an absolute binding does not resolve.
///
/// `/data/...` is checked against the query result, `/ui/...` is supplied by
/// the server, and any other root path must exist in the static `dataModel`.
/// This also catches template-relative bindings written with a leading slash
/// (for example `/name` instead of `name`).
fn absolute_issue(
    path: &str,
    data: &Value,
    data_model: Option<&Map<String, Value>>,
) -> Option<String> {
    if let Some(rest) = data_pointer(path) {
        if rest.is_empty() || data.pointer(rest).is_some() {
            return None;
        }

        return Some(format!(
            "binding `{path}` does not exist in the query result ({})",
            object_keys(data, "available keys: none")
        ));
    }

    if path == "/" || path == "/ui" || path.starts_with("/ui/") {
        return None;
    }

    let rest = path.strip_prefix('/')?;
    let key = rest.split('/').next().unwrap_or("");

    if key.is_empty() || data_model.is_some_and(|model| model.contains_key(key)) {
        return None;
    }

    Some(format!(
        "binding `{path}` does not exist at the data-model root ({}); inside a template item use a relative path without the leading `/`",
        root_keys(data_model)
    ))
}

fn data_pointer(path: &str) -> Option<&str> {
    match path.strip_prefix("/data") {
        Some("") => Some(""),
        Some(rest) if rest.starts_with('/') => Some(rest),
        _ => None,
    }
}

fn root_keys(data_model: Option<&Map<String, Value>>) -> String {
    let mut keys = BTreeSet::from(["data".to_owned(), "ui".to_owned()]);

    if let Some(model) = data_model {
        keys.extend(model.keys().cloned());
    }

    format!(
        "available root keys: {}",
        keys.into_iter().collect::<Vec<_>>().join(", ")
    )
}

fn validate_graph<'a>(
    id: &str,
    components: &BTreeMap<&str, &'a Map<String, Value>>,
    data: &'a Value,
    scope: Option<&TemplateScope<'a>>,
    visited: &mut BTreeSet<String>,
    issues: &mut Vec<String>,
) {
    if !visited.insert(id.to_owned()) {
        return;
    }

    let Some(object) = components.get(id).copied() else {
        return;
    };

    if let Some(scope) = scope {
        validate_relative_bindings(object, scope, issues);
    }

    let Some(children) = object.get("children") else {
        return;
    };

    if let Some(items) = children.as_array() {
        for child in items.iter().filter_map(Value::as_str) {
            validate_graph(child, components, data, scope, visited, issues);
        }

        return;
    }

    let Some(template) = children.as_object() else {
        return;
    };

    let Some(child) = template.get("componentId").and_then(Value::as_str) else {
        return;
    };

    let Some(path) = template.get("path").and_then(Value::as_str) else {
        return;
    };

    let items = resolve_template_items(path, data, scope, issues);
    let inner = TemplateScope { path, items };

    validate_graph(child, components, data, Some(&inner), visited, issues);
}

/// Resolve a template's list path to its item values. Non-array values are
/// reported; missing `/data` paths were already reported by `absolute_issue`.
fn resolve_template_items<'a>(
    path: &str,
    data: &'a Value,
    scope: Option<&TemplateScope<'a>>,
    issues: &mut Vec<String>,
) -> Vec<&'a Value> {
    if let Some(rest) = path.strip_prefix("/data") {
        let rest = match rest {
            "" => return Vec::new(),
            rest if rest.starts_with('/') => rest,
            _ => return Vec::new(),
        };

        let Some(value) = data.pointer(rest) else {
            return Vec::new();
        };

        return array_items(value, path, issues);
    }

    if path.starts_with('/') {
        return Vec::new();
    }

    let Some(scope) = scope else {
        return Vec::new();
    };

    let mut collected = Vec::new();

    for outer in &scope.items {
        let Some(value) = resolve_relative(outer, path) else {
            continue;
        };

        collected.extend(array_items(value, path, issues));
    }

    collected
}

fn array_items<'a>(value: &'a Value, path: &str, issues: &mut Vec<String>) -> Vec<&'a Value> {
    let Some(items) = value.as_array() else {
        issues.push(format!("template path `{path}` is not an array"));
        return Vec::new();
    };

    items.iter().collect()
}

fn validate_relative_bindings(
    object: &Map<String, Value>,
    scope: &TemplateScope<'_>,
    issues: &mut Vec<String>,
) {
    if scope.items.is_empty() {
        return;
    }

    let mut paths = BTreeSet::new();

    for value in object.values() {
        collect_path_bindings(value, &mut paths);
    }

    for path in paths {
        if path.starts_with('/') || path.is_empty() {
            continue;
        }

        if scope
            .items
            .iter()
            .any(|item| resolve_relative(item, &path).is_some())
        {
            continue;
        }

        issues.push(format!(
            "binding `{path}` does not exist in items at `{}` ({})",
            scope.path,
            item_keys(&scope.items)
        ));
    }
}

fn resolve_relative<'a>(scope: &'a Value, path: &str) -> Option<&'a Value> {
    let pointer = format!("/{}", path.trim_start_matches('/'));
    scope.pointer(&pointer)
}

fn object_keys(value: &Value, empty: &str) -> String {
    let Some(object) = value.as_object() else {
        return "available keys: none".into();
    };

    if object.is_empty() {
        return empty.into();
    }

    format!(
        "available keys: {}",
        object
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn item_keys(items: &[&Value]) -> String {
    let mut keys = BTreeSet::new();

    for item in items {
        if let Some(object) = item.as_object() {
            keys.extend(object.keys().cloned());
        }
    }

    if keys.is_empty() {
        return "available keys: none".into();
    }

    format!(
        "available keys: {}",
        keys.into_iter().collect::<Vec<_>>().join(", ")
    )
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use serde_json::json;

    fn layout(components: Vec<Value>) -> SurfaceLayout {
        SurfaceLayout {
            components,
            data_model: None,
        }
    }

    #[test]
    fn accepts_bindings_that_match_the_query_result() {
        let layout = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": ["card", "tableBody"]
            }),
            json!({
                "id": "card",
                "component": "card_description",
                "text": { "@path": "/data/summary" }
            }),
            json!({
                "id": "tableBody",
                "component": "table_body",
                "children": { "componentId": "row", "path": "/data/categories" }
            }),
            json!({
                "id": "row",
                "component": "table_row",
                "children": ["cell"]
            }),
            json!({
                "id": "cell",
                "component": "table_cell",
                "text": { "@path": "total" }
            }),
        ]);

        let data = json!({
            "summary": "ok",
            "categories": [{ "category": "software", "total": 925.0 }]
        });

        assert!(verify(&layout, &data).is_ok());
    }

    #[test]
    fn reports_all_missing_paths_in_one_error() {
        let layout = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": ["card", "tableBody"]
            }),
            json!({
                "id": "card",
                "component": "card_description",
                "text": { "@path": "/data/summaryLine" }
            }),
            json!({
                "id": "tableBody",
                "component": "table_body",
                "children": { "componentId": "row", "path": "/data/categoryRows" }
            }),
            json!({
                "id": "row",
                "component": "table_row",
                "children": ["cell"]
            }),
            json!({
                "id": "cell",
                "component": "table_cell",
                "text": { "@path": "total_display" }
            }),
        ]);

        let data = json!({
            "categories": [{ "category": "software", "total": 925.0 }]
        });

        let error = verify(&layout, &data).unwrap_err();

        let Error::InvalidBinding { detail } = error else {
            panic!("expected InvalidBinding");
        };

        assert!(detail.contains("/data/summaryLine"));
        assert!(detail.contains("/data/categoryRows"));
        assert!(detail.contains("categoryRows"));
    }

    #[test]
    fn rejects_template_bindings_with_a_leading_slash() {
        let layout = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": ["tableBody"]
            }),
            json!({
                "id": "tableBody",
                "component": "table_body",
                "children": { "componentId": "row", "path": "/data/customers" }
            }),
            json!({
                "id": "row",
                "component": "table_row",
                "children": ["cell"]
            }),
            json!({
                "id": "cell",
                "component": "table_cell",
                "text": { "@path": "/name" }
            }),
        ]);

        let data = json!({
            "customers": [{ "name": "Ada Lovelace", "country": "United Kingdom" }]
        });

        let error = verify(&layout, &data).unwrap_err();

        let Error::InvalidBinding { detail } = error else {
            panic!("expected InvalidBinding");
        };

        assert!(detail.contains("/name"));
        assert!(detail.contains("relative path"));
        assert!(detail.contains("available root keys: data, ui"));
    }

    #[test]
    fn reports_missing_relative_fields_inside_a_template() {
        let layout = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": ["tableBody"]
            }),
            json!({
                "id": "tableBody",
                "component": "table_body",
                "children": { "componentId": "row", "path": "/data/categories" }
            }),
            json!({
                "id": "row",
                "component": "table_row",
                "children": ["cell"]
            }),
            json!({
                "id": "cell",
                "component": "table_cell",
                "text": { "@path": "total_display" }
            }),
        ]);

        let data = json!({
            "categories": [{ "category": "software", "total": 925.0 }]
        });

        let error = verify(&layout, &data).unwrap_err();

        let Error::InvalidBinding { detail } = error else {
            panic!("expected InvalidBinding");
        };

        assert!(detail.contains("total_display"));
        assert!(detail.contains("/data/categories"));
        assert!(detail.contains("category"));
    }

    #[test]
    fn accepts_root_ui_and_static_data_model_bindings() {
        let mut layout = layout(vec![
            json!(1),
            json!({ "id": 5, "component": "ignored" }),
            json!({
                "id": "root",
                "component": "screen",
                "children": ["card"],
                "title": { "@path": "/" },
                "value": { "@path": "/ui/search" },
                "all": { "@path": "/data" },
                "staticValue": { "@path": "/static" },
                "nestedStatic": { "@path": "/static/flag" }
            }),
            json!({
                "id": "card",
                "component": "text",
                "text": { "@path": "/data/nested/value" }
            }),
        ]);

        layout.data_model = Some(
            json!({ "static": { "flag": true } })
                .as_object()
                .unwrap()
                .clone(),
        );

        let data = json!({ "nested": { "value": "ok" } });

        assert!(verify(&layout, &data).is_ok());
    }

    #[test]
    fn reports_missing_data_when_the_result_is_not_an_object() {
        let surface = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": ["card"]
            }),
            json!({
                "id": "card",
                "component": "text",
                "text": { "@path": "/data/missing" }
            }),
            json!({
                "id": "unused",
                "component": "text",
                "text": { "@path": "/data/missing2" }
            }),
        ]);

        let error = verify(&surface, &json!(42)).unwrap_err();

        let Error::InvalidBinding { detail } = error else {
            panic!("expected InvalidBinding");
        };

        assert!(detail.contains("/data/missing"));
        assert!(detail.contains("available keys: none"));

        let mut root_layout = layout(vec![json!({
            "id": "root",
            "component": "screen",
            "title": { "@path": "/unused" }
        })]);

        root_layout.data_model = None;

        let error = verify(&root_layout, &json!({})).unwrap_err();

        assert!(error.to_string().contains("missing query data"));
    }

    #[test]
    fn reports_non_array_template_paths_and_valid_nested_templates() {
        let layout = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": { "componentId": "row", "path": "/data/rows" }
            }),
            json!({
                "id": "row",
                "component": "table_row",
                "children": { "componentId": "cell", "path": "cells" }
            }),
            json!({
                "id": "cell",
                "component": "table_cell",
                "text": { "@path": "name" }
            }),
        ]);

        let ok = verify(
            &layout,
            &json!({
                "rows": [
                    { "cells": [{ "name": "Ada" }] },
                    { "cells": [{ "name": "Grace" }] }
                ]
            }),
        );

        assert!(ok.is_ok());

        let error = verify(&layout, &json!({ "rows": [{ "cells": "not-an-array" }] })).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("template path `cells` is not an array")
        );

        let error = verify(
            &layout,
            &json!({ "rows": [{ "cells": [{ "other": "x" }] }] }),
        )
        .unwrap_err();

        assert!(
            error
                .to_string()
                .contains("binding `name` does not exist in items")
        );
    }

    #[test]
    fn ignores_unresolvable_template_paths_without_panicking() {
        let root_with_path = |path: &str| {
            layout(vec![
                json!({
                    "id": "root",
                    "component": "screen",
                    "children": { "componentId": "row", "path": path }
                }),
                json!({
                    "id": "row",
                    "component": "text",
                    "text": { "@path": "name" }
                }),
            ])
        };

        let data = json!({ "rows": [{ "name": "Ada" }] });

        assert!(verify(&root_with_path("/data"), &data).is_ok());
        assert!(verify(&root_with_path("relative"), &data).is_ok());

        for path in ["/datafoo", "/other"] {
            let error = verify(&root_with_path(path), &data).unwrap_err();
            assert!(
                error.to_string().contains("does not exist"),
                "unexpected error for {path}: {error}"
            );
        }

        // A template child with a missing path is left to structural validation.
        let missing_path = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": { "componentId": "row" }
            }),
            json!({ "id": "row", "component": "text", "text": "x" }),
        ]);

        assert!(verify(&missing_path, &data).is_ok());
    }

    #[test]
    fn tolerates_cycles_unknown_children_and_non_template_children() {
        let cyclic = layout(vec![
            json!({ "id": "root", "component": "screen", "children": ["child"] }),
            json!({ "id": "child", "component": "text", "text": "x", "children": ["root"] }),
        ]);

        assert!(verify(&cyclic, &json!({})).is_ok());

        let unknown_child = layout(vec![json!({
            "id": "root",
            "component": "screen",
            "children": ["ghost"]
        })]);

        assert!(verify(&unknown_child, &json!({})).is_ok());

        let invalid_children = layout(vec![json!({
            "id": "root",
            "component": "screen",
            "children": 42
        })]);

        assert!(verify(&invalid_children, &json!({})).is_ok());

        let template_without_component = layout(vec![json!({
            "id": "root",
            "component": "screen",
            "children": { "path": "/data/rows" }
        })]);

        assert!(verify(&template_without_component, &json!({ "rows": [] })).is_ok());
    }

    #[test]
    fn reports_empty_object_and_non_object_template_item_keys() {
        let empty_object = layout(vec![json!({
            "id": "root",
            "component": "screen",
            "text": { "@path": "/data/missing" }
        })]);

        let error = verify(&empty_object, &json!({})).unwrap_err();

        assert!(error.to_string().contains("available keys: none"));

        let non_object_items = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": { "componentId": "row", "path": "/data/rows" }
            }),
            json!({
                "id": "row",
                "component": "text",
                "text": { "@path": "name" }
            }),
        ]);

        let error = verify(&non_object_items, &json!({ "rows": [1, 2] })).unwrap_err();

        assert!(error.to_string().contains("available keys: none"));
    }

    #[test]
    fn skips_nested_template_items_that_lack_the_relative_path() {
        let nested = layout(vec![
            json!({
                "id": "root",
                "component": "screen",
                "children": { "componentId": "row", "path": "/data/rows" }
            }),
            json!({
                "id": "row",
                "component": "row",
                "children": { "componentId": "cell", "path": "cells" }
            }),
            json!({
                "id": "cell",
                "component": "text",
                "text": { "@path": "name" }
            }),
        ]);

        let data = json!({
            "rows": [
                { "cells": [{ "name": "Ada" }] },
                {}
            ]
        });

        assert!(verify(&nested, &data).is_ok());
    }

    #[test]
    fn root_key_errors_include_static_data_model_keys() {
        let mut layout = layout(vec![json!({
            "id": "root",
            "component": "screen",
            "title": { "@path": "/missing" }
        })]);

        layout.data_model = Some(json!({ "static": true }).as_object().unwrap().clone());

        let error = verify(&layout, &json!({})).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("available root keys: data, static, ui"));
    }
}
