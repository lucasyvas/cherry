// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The toolset contract: the four tools the library drives.
//!
//! The library stays agnostic of database and UI specifics by requiring the
//! caller to supply component-tool implementations as **async closures**
//! (native `async |..|`, via [`std::ops::AsyncFn`]). They are plain owned
//! closures, so the caller captures whatever it needs (a connection pool, a
//! catalogue, a remote client, ...).
//!
//! `get_ui_components_index` takes no arguments, `get_ui_component` takes the
//! component name, and `query_db` takes the SQL string.
//!
//! The tool executor in [`cherry_ai`] is synchronous, so async closures are
//! adapted via `block_in_place` + `Handle::block_on`, which requires a
//! multi-threaded tokio runtime.

use serde_json::Value;
use std::ops::AsyncFn;
use std::sync::Arc;
use strum::IntoStaticStr;

use crate::error::Error;

/// The model-facing tool names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr)]
pub(crate) enum ToolName {
    /// Introspect the database schema.
    #[strum(serialize = "get_db_schema")]
    GetDbSchema,
    /// List the catalogue's components.
    #[strum(serialize = "get_ui_components_index")]
    GetUiComponentsIndex,
    /// Fetch one component definition.
    #[strum(serialize = "get_ui_component")]
    GetUiComponent,
    /// Run a read-only query.
    #[strum(serialize = "query_db")]
    QueryDb,
}

impl ToolName {
    /// The tool's wire name.
    pub(crate) fn as_str(self) -> &'static str {
        self.into()
    }
}

/// A tool implementation adapted from an async closure: takes the model's JSON
/// arguments and returns the string result.
pub type AsyncTool = Arc<dyn Fn(Value) -> std::result::Result<String, String> + Send + Sync>;

/// Adapt a no-argument async closure into an [`AsyncTool`].
pub(crate) fn adapt_no_arg<F>(f: F) -> AsyncTool
where
    F: AsyncFn() -> std::result::Result<String, String> + Send + Sync + 'static,
{
    Arc::new(move |_params| {
        let handle = tokio::runtime::Handle::current();
        tokio::task::block_in_place(|| handle.block_on(f()))
    })
}

/// Adapt a `sql` async closure into an [`AsyncTool`], accepting either a raw
/// string or the model's `{"sql": "..."}` argument object.
pub(crate) fn adapt_sql<F>(f: F) -> AsyncTool
where
    F: AsyncFn(String) -> std::result::Result<String, String> + Send + Sync + 'static,
{
    Arc::new(move |params: Value| {
        let sql = params
            .as_str()
            .or_else(|| params.get("sql").and_then(Value::as_str))
            .map(str::to_string)
            .unwrap_or_default();

        let handle = tokio::runtime::Handle::current();
        tokio::task::block_in_place(|| handle.block_on(f(sql)))
    })
}

/// Adapt a `name` async closure into an [`AsyncTool`], accepting either a raw
/// string or the model's `{"name": "..."}` argument object.
pub(crate) fn adapt_name<F>(f: F) -> AsyncTool
where
    F: AsyncFn(String) -> std::result::Result<String, String> + Send + Sync + 'static,
{
    Arc::new(move |params: Value| {
        let name = params
            .as_str()
            .or_else(|| params.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .unwrap_or_default();

        let handle = tokio::runtime::Handle::current();
        tokio::task::block_in_place(|| handle.block_on(f(name)))
    })
}

/// The four tools the model is given and the library drives.
///
/// - `get_db_schema` — returns the database schema (e.g. as JSON).
/// - `get_ui_components_index` — returns a lightweight `name -> description`
///   map of the app's bound catalogue.
/// - `get_ui_component` — returns one component's full definition by name.
/// - `query_db` — executes a read-only SQL query and returns its JSON result.
#[derive(Clone)]
pub struct Toolset {
    pub(crate) db_schema: AsyncTool,
    pub(crate) components_index: AsyncTool,
    pub(crate) component: AsyncTool,
    pub(crate) query: AsyncTool,
}

impl Toolset {
    /// Start building a toolset. All four tools must be provided.
    pub fn builder() -> ToolsetBuilder {
        ToolsetBuilder {
            db_schema: None,
            components_index: None,
            component: None,
            query: None,
        }
    }

    /// Call a no-argument tool implementation.
    #[cfg(test)]
    fn call(&self, tool: &AsyncTool) -> crate::result::Result<String> {
        (tool)(Value::Null).map_err(Error::Tool)
    }

    /// Call the caller's `get_db_schema` implementation.
    #[cfg(test)]
    pub fn db_schema(&self) -> crate::result::Result<String> {
        self.call(&self.db_schema)
    }

    /// Call the caller's `get_ui_components_index` implementation.
    #[cfg(test)]
    pub fn components_index(&self) -> crate::result::Result<String> {
        self.call(&self.components_index)
    }

    /// Call the caller's `get_ui_component` implementation for `name`.
    #[cfg(test)]
    pub fn component(&self, name: String) -> crate::result::Result<String> {
        (self.component)(Value::String(name)).map_err(Error::Tool)
    }

    /// Call the caller's `query_db` implementation.
    #[cfg(test)]
    pub fn query(&self, sql: String) -> crate::result::Result<String> {
        (self.query)(Value::String(sql)).map_err(Error::Tool)
    }
}

/// Builder for [`Toolset`].
pub struct ToolsetBuilder {
    db_schema: Option<AsyncTool>,
    components_index: Option<AsyncTool>,
    component: Option<AsyncTool>,
    query: Option<AsyncTool>,
}

impl ToolsetBuilder {
    /// Provide the `get_db_schema` implementation.
    pub fn get_db_schema<F>(mut self, f: F) -> Self
    where
        F: AsyncFn() -> std::result::Result<String, String> + Send + Sync + 'static,
    {
        self.db_schema = Some(adapt_no_arg(f));
        self
    }

    /// Provide the `get_ui_components_index` implementation.
    pub fn get_ui_components_index<F>(mut self, f: F) -> Self
    where
        F: AsyncFn() -> std::result::Result<String, String> + Send + Sync + 'static,
    {
        self.components_index = Some(adapt_no_arg(f));
        self
    }

    /// Provide the `get_ui_component` implementation.
    pub fn get_ui_component<F>(mut self, f: F) -> Self
    where
        F: AsyncFn(String) -> std::result::Result<String, String> + Send + Sync + 'static,
    {
        self.component = Some(adapt_name(f));
        self
    }

    /// Provide the `query_db` implementation.
    pub fn query_db<F>(mut self, f: F) -> Self
    where
        F: AsyncFn(String) -> std::result::Result<String, String> + Send + Sync + 'static,
    {
        self.query = Some(adapt_sql(f));
        self
    }

    /// Build the toolset, erroring if any tool is missing.
    pub fn build(self) -> crate::result::Result<Toolset> {
        Ok(Toolset {
            db_schema: self
                .db_schema
                .ok_or_else(|| missing_error(ToolName::GetDbSchema))?,

            components_index: self
                .components_index
                .ok_or_else(|| missing_error(ToolName::GetUiComponentsIndex))?,

            component: self
                .component
                .ok_or_else(|| missing_error(ToolName::GetUiComponent))?,

            query: self.query.ok_or_else(|| missing_error(ToolName::QueryDb))?,
        })
    }
}

/// The error for a tool the builder was not given.
fn missing_error(name: ToolName) -> Error {
    Error::Tool(format!("toolset is missing `{}`", name.as_str()))
}

/// Build the facade tools from a toolset.
pub(crate) fn to_tools(tools: &Toolset) -> Vec<cherry_ai::Tool> {
    let no_args = serde_json::json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false
    });

    let name_args = serde_json::json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "The component name returned by get_ui_components_index."
            }
        },
        "required": ["name"],
        "additionalProperties": false
    });

    let query_args = serde_json::json!({
        "type": "object",
        "properties": {
            "sql": {
                "type": "string",
                "description": "A single read-only SELECT returning exactly one row with one JSON text column."
            }
        },
        "required": ["sql"],
        "additionalProperties": false
    });

    vec![
        tool(
            ToolName::GetDbSchema,
            "Return the database schema as JSON.",
            no_args.clone(),
            tools.db_schema.clone(),
        ),
        tool(
            ToolName::GetUiComponentsIndex,
            "Return a lightweight map of the available UI components to a short description. Use get_ui_component to fetch one component's exact props.",
            no_args,
            tools.components_index.clone(),
        ),
        tool(
            ToolName::GetUiComponent,
            "Return one UI component's exact prop definitions by name.",
            name_args,
            tools.component.clone(),
        ),
        tool(
            ToolName::QueryDb,
            "Run a read-only SQL query and return its JSON result. Use it to fetch the data for the user's request.",
            query_args,
            tools.query.clone(),
        ),
    ]
}

/// Build one facade tool.
fn tool(
    name: ToolName,
    description: &str,
    input_schema: Value,
    execute: AsyncTool,
) -> cherry_ai::Tool {
    cherry_ai::Tool::new(name.as_str(), description, input_schema, move |params| {
        execute(params)
    })
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    fn schema_ok() -> impl AsyncFn() -> Result<String, String> + Send + Sync + 'static {
        async || Ok("schema".to_owned())
    }

    fn index_ok() -> impl AsyncFn() -> Result<String, String> + Send + Sync + 'static {
        async || Ok("index".to_owned())
    }

    fn component_ok() -> impl AsyncFn(String) -> Result<String, String> + Send + Sync + 'static {
        async |name| Ok(format!("component {name}"))
    }

    fn query_ran() -> impl AsyncFn(String) -> Result<String, String> + Send + Sync + 'static {
        async |sql| Ok(format!("ran {sql}"))
    }

    fn toolset() -> Toolset {
        Toolset::builder()
            .get_db_schema(schema_ok())
            .get_ui_components_index(index_ok())
            .get_ui_component(component_ok())
            .query_db(query_ran())
            .build()
            .unwrap()
    }

    #[test]
    fn builds_the_four_model_tools() {
        let tools = toolset();
        let built = to_tools(&tools);
        let names: Vec<String> = built.iter().map(|tool| tool.name().to_string()).collect();

        assert_eq!(
            names,
            vec![
                ToolName::GetDbSchema.as_str().to_string(),
                ToolName::GetUiComponentsIndex.as_str().to_string(),
                ToolName::GetUiComponent.as_str().to_string(),
                ToolName::QueryDb.as_str().to_string(),
            ]
        );
    }

    #[test]
    fn a_builder_missing_a_tool_is_rejected() {
        let error = Toolset::builder()
            .get_db_schema(schema_ok())
            .get_ui_components_index(index_ok())
            .get_ui_component(component_ok())
            .build()
            .err()
            .unwrap();

        assert!(matches!(error, Error::Tool(message) if message.contains("query_db")));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn async_accessors_drive_tool_results() {
        let tools = toolset();

        assert_eq!(tools.db_schema().unwrap(), "schema");
        assert_eq!(tools.components_index().unwrap(), "index");
        assert_eq!(tools.component("card".into()).unwrap(), "component card");
        assert_eq!(tools.query("SELECT 2".into()).unwrap(), "ran SELECT 2");
    }

    #[test]
    fn each_missing_tool_is_reported_by_name() {
        let missing_db_schema = Toolset::builder()
            .get_ui_components_index(index_ok())
            .get_ui_component(component_ok())
            .query_db(query_ran())
            .build();

        assert!(matches!(
            missing_db_schema,
            Err(Error::Tool(message)) if message.contains("get_db_schema")
        ));

        let missing_index = Toolset::builder()
            .get_db_schema(schema_ok())
            .get_ui_component(component_ok())
            .query_db(query_ran())
            .build();

        assert!(matches!(
            missing_index,
            Err(Error::Tool(message)) if message.contains("get_ui_components_index")
        ));

        let missing_component = Toolset::builder()
            .get_db_schema(schema_ok())
            .get_ui_components_index(index_ok())
            .query_db(query_ran())
            .build();

        assert!(matches!(
            missing_component,
            Err(Error::Tool(message)) if message.contains("get_ui_component")
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn adapters_accept_object_arguments_and_propagate_failures() {
        let tools = Toolset::builder()
            .get_db_schema(async || Err("schema failed".into()))
            .get_ui_components_index(index_ok())
            .get_ui_component(component_ok())
            .query_db(query_ran())
            .build()
            .unwrap();

        assert!(
            matches!(tools.db_schema(), Err(Error::Tool(message)) if message == "schema failed")
        );

        assert_eq!(
            (tools.component)(serde_json::json!({ "name": "card" })).unwrap(),
            "component card"
        );

        assert_eq!(
            (tools.query)(serde_json::json!({ "sql": "SELECT 1" })).unwrap(),
            "ran SELECT 1"
        );

        assert_eq!((tools.component)(Value::Null).unwrap(), "component ");
        assert_eq!((tools.query)(Value::Null).unwrap(), "ran ");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn adapters_accept_raw_strings_and_propagate_every_failure() {
        let tools = Toolset::builder()
            .get_db_schema(schema_ok())
            .get_ui_components_index(async || Err("index failed".into()))
            .get_ui_component(async |name| {
                if name == "bad" {
                    Err("component failed".into())
                } else {
                    Ok(name)
                }
            })
            .query_db(async |sql| {
                if sql.is_empty() {
                    Err("query failed".into())
                } else {
                    Ok(sql)
                }
            })
            .build()
            .unwrap();

        assert!(
            matches!(tools.components_index(), Err(Error::Tool(message)) if message == "index failed")
        );

        assert_eq!(
            (tools.component)(Value::String("raw".into())).unwrap(),
            "raw"
        );

        assert!(
            matches!(tools.component("bad".into()), Err(Error::Tool(message)) if message == "component failed")
        );

        assert!(
            matches!(tools.query(String::new()), Err(Error::Tool(message)) if message == "query failed")
        );

        assert_eq!(
            (tools.query)(Value::String("SELECT 1".into())).unwrap(),
            "SELECT 1"
        );

        assert!(matches!(
            (tools.query)(serde_json::json!({})),
            Err(message) if message == "query failed"
        ));
    }
}
