// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The primary entry point: [`Cherry`], a single-purpose engine that compiles
//! an intent into a server-driven UI layout via [`cherry_ai`]'s structured
//! generation loop.
//!
//! A `Cherry` is **stateless**: it holds only the process-boot configuration
//! (AI provider default + retry cap + output mode). Everything tenant-specific
//! — the database to talk to, the schema to introspect, the UI components
//! catalogue, and (optionally) the AI provider to call — is carried per
//! invocation in [`GenerateArgs`], so a single `Cherry` (and a single axum
//! state slot) serves every tenant.

use cherry_ai::{AiConfig, Output};
use cherry_sdui::{Catalogue, ComponentsSlug, PropValue, QUERY_PARAM_PROP, Scalar, SduiNode};
use secrecy::SecretString;
use serde_json::Value;
use std::collections::BTreeMap;

use crate::config::Dialect;
use crate::error::Error;
use crate::params::Params;
use crate::result::Result;
use crate::toolset::{ToolName, Toolset, to_tools};

/// The library's primary struct, built via [`CherryBuilder`] and used like
/// `cherry.generate_text(prompt, args).await?`.
#[derive(Clone)]
pub struct Cherry {
    ai: AiConfig,
    max_attempts: Option<u8>,
}

/// The per-invocation tenant inputs: what the model talks to and what it may
/// reference, resolved fresh for every call. `ai` overrides the boot-env
/// default when a tenant binds its own model.
#[derive(Debug, Clone)]
pub struct GenerateArgs {
    /// The SQL dialect of the target database.
    pub dialect: Dialect,
    /// Target database connection string (wrapped until connection).
    pub database_url: SecretString,
    /// The schema the agent introspects and queries.
    pub schema: String,
    /// The app's bound components catalogue — both what the model may reference
    /// and the type checker its answer is parsed against.
    pub components: Catalogue,
    /// Per-call AI provider override (`None` = the boot-env default).
    pub ai: Option<AiConfig>,
}

/// The result of compiling an intent: the validated layout node plus the
/// read-only query whose result fed it.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// The parsed, validated SDUI layout root.
    pub layout: SduiNode,
    /// The winning `query_db` SQL (empty when the model produced a layout
    /// without querying).
    pub query: String,
}

impl Cherry {
    /// Start building a `Cherry`.
    pub fn builder() -> CherryBuilder {
        CherryBuilder::default()
    }

    /// Compile an intent into a server-driven UI layout.
    ///
    /// Runs the agentic tool loop (the model may call any of the four tools),
    /// then parses the final answer against the app's [`Catalogue`]. With a
    /// retry budget configured, an invalid answer is re-asked with a corrective
    /// message until the budget is exhausted. The returned [`View`] pairs the
    /// typed layout with the winning query that produced its data. The
    /// database pool and toolset are built for this call and dropped when it
    /// returns.
    ///
    /// # Errors
    ///
    /// Returns an error if the provider fails, a tool fails, or the model
    /// cannot produce a layout the catalogue accepts (within the attempt
    /// budget, if retries are configured).
    pub async fn generate_text(
        &self,
        prompt: impl Into<String>,
        args: GenerateArgs,
    ) -> Result<View> {
        let prompt = prompt.into();
        let ai = args.ai.clone().unwrap_or_else(|| self.ai.clone());
        let catalogue = args.components.clone();
        let (tools, dialect) = session(args).await?;

        let output = Output::with_tool_calls("sdui_layout", cherry_sdui::node_schema(), {
            let catalogue = catalogue.clone();
            move |text: &str, calls: &[cherry_ai::ToolCall]| {
                let layout = parse_layout(&catalogue, text)?;
                verify_query_params(&catalogue, &layout, &winning_query(calls), dialect)?;
                Ok(layout)
            }
        });

        let request = cherry_ai::Request {
            ai,
            system: system_prompt(dialect),
            prompt,
            tools: to_tools(&tools),
            output,
            stop_when: None,
            max_retries: None,
            max_output_attempts: u32::from(self.max_attempts.unwrap_or(1)),
            corrective: Some(corrective_message().to_string()),
        };

        let result = cherry_ai::generate(request).await?;

        Ok(View {
            layout: result.output,
            query: winning_query(&result.tool_calls),
        })
    }
}

/// Builder for [`Cherry`]. Only boot-env configuration is accepted; tenant
/// inputs travel per invocation via [`GenerateArgs`].
#[derive(Default)]
pub struct CherryBuilder {
    ai: Option<AiConfig>,
    max_attempts: Option<u8>,
}

impl CherryBuilder {
    /// Set the AI provider configuration (base URL, API key, model).
    pub fn ai(mut self, ai: AiConfig) -> Self {
        self.ai = Some(ai);
        self
    }

    /// Cap the validation attempts. Without this, a single attempt is made and
    /// an invalid response is returned as an error.
    pub fn max_attempts(mut self, max_attempts: u8) -> Self {
        self.max_attempts = Some(max_attempts);
        self
    }

    /// Build the `Cherry`. Synchronous — nothing is connected at build time;
    /// the database and catalogue are resolved per invocation.
    ///
    /// # Errors
    ///
    /// Returns an error if the AI config is missing.
    pub fn build(self) -> Result<Cherry> {
        Ok(Cherry {
            ai: self
                .ai
                .ok_or_else(|| Error::Tool("an AI config is required".into()))?,

            max_attempts: self.max_attempts,
        })
    }
}

/// Parse the model's answer as a node tree and type-check it against the
/// catalogue (parse, don't validate).
fn parse_layout(catalogue: &Catalogue, text: &str) -> Result<SduiNode> {
    let value: Value = serde_json::from_str(text)?;
    Ok(catalogue.parse_node(&value)?)
}

/// Every query parameter a layout filters by must be declared by the catalogue
/// and referenced as a `{{name}}` token in the winning query, so a request value
/// is actually bound rather than silently ignored.
fn verify_query_params(
    catalogue: &Catalogue,
    layout: &SduiNode,
    query: &str,
    dialect: Dialect,
) -> Result<()> {
    let referenced = crate::params::referenced(query, dialect).map_err(Error::Tool)?;
    let mut params = Vec::new();

    collect_query_params(layout, &mut params);

    for param in params {
        if !catalogue.params().contains_key(&param) {
            return Err(Error::UnknownParam { param });
        }

        if !referenced.contains(&param) {
            return Err(Error::UnboundParam { param });
        }
    }

    Ok(())
}

/// Collect the query parameters a layout's nodes filter by (`param` props),
/// descending through children and node/array/object-valued props.
fn collect_query_params(node: &SduiNode, out: &mut Vec<String>) {
    if let Some(PropValue::Scalar(Scalar::String(param))) = node.props.get(QUERY_PARAM_PROP) {
        out.push(param.clone());
    }

    for value in node.props.values() {
        collect_value_params(value, out);
    }

    for child in &node.children {
        collect_query_params(child, out);
    }
}

/// Collect query parameters from a nested prop value.
fn collect_value_params(value: &PropValue, out: &mut Vec<String>) {
    match value {
        PropValue::Node(node) => collect_query_params(node, out),

        PropValue::Array(items) => {
            for item in items {
                collect_value_params(item, out);
            }
        }

        PropValue::Object(fields) => {
            for value in fields.values() {
                collect_value_params(value, out);
            }
        }

        PropValue::Scalar(_) => {}
    }
}

/// Build the per-call machinery for a [`GenerateArgs`]: the database pool and
/// the four-tool toolset. The component tools are derived from the app's
/// catalogue here — the index is a lightweight `name -> description` map, and
/// the by-name tool serves a single component's full definition. All of it is
/// dropped when the call returns.
async fn session(args: GenerateArgs) -> Result<(Toolset, Dialect)> {
    let dialect = args.dialect;
    let schema = args.schema;
    let params = args.components.params().clone();

    // The index is derived at runtime, not read from disk.
    let index = args
        .components
        .iter()
        .map(|(slug, definition)| (slug.as_str().to_owned(), definition.description.clone()))
        .collect::<BTreeMap<String, String>>();

    let index = serde_json::to_string(&index)?;

    // The by-name tool resolves one component against the same catalogue.
    let catalogue = args.components.clone();

    let pool = crate::db::connect(&args.database_url).await?;
    let schema_pool = pool.clone();
    let query_pool = pool;

    let tools = Toolset::builder()
        .get_db_schema(async move || crate::db::introspect(&schema_pool, &schema).await)
        .get_ui_components_index(async move || Ok(index.clone()))
        .get_ui_component(async move |name: String| {
            let slug = match ComponentsSlug::new(name.clone()) {
                Ok(slug) => slug,
                Err(_) => return Err(format!("unknown component `{name}`")),
            };

            match catalogue.get(&slug) {
                Some(definition) => {
                    serde_json::to_string(definition).map_err(|err| err.to_string())
                }
                None => Err(format!("unknown component `{name}`")),
            }
        })
        .query_db(async move |sql| {
            crate::db::fetch_layout(&query_pool, &sql, dialect, &params, &Params::new()).await
        })
        .build()?;

    Ok((tools, dialect))
}

/// The SQL of the last `query_db` tool call — the one whose result fed the
/// validated layout. Empty when the model produced a layout without querying.
fn winning_query(calls: &[cherry_ai::ToolCall]) -> String {
    calls
        .iter()
        .rev()
        .find(|call| call.name == ToolName::QueryDb.as_str())
        .and_then(|call| call.input.get("sql").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_default()
}

/// The system prompt: the single-node envelope plus tool-driven education —
/// the model discovers the app's components via `get_ui_components_index` and
/// `get_ui_component`.
///
/// Kept as a raw string so the JSON examples and the `{{name}}` token read
/// literally; [`system_prompt`] substitutes the dialect-dependent fragments.
const SYSTEM_PROMPT: &str = r#"You are a server-driven UI compiler. You have access to these tools:
- get_db_schema: returns the database schema
- get_ui_components_index: returns the available UI components and a short description of each
- get_ui_component: returns one component's exact prop definitions, by name
- query_db: runs a read-only SQL query and returns its JSON result

The response must be a single UI node object: {"type": <component>, "props": {<name>: <value>}, "children": [<child nodes>]}.
Call get_ui_components_index to discover the available components, then get_ui_component for each component you plan to use to learn its exact props; emit only props those definitions allow. Child nodes go in `children`; a `node`-typed prop holds a nested node object.

INTERACTIVITY: to share client state, emit a `CherryStore` node whose `props` are the shared keys and their initial scalar values, e.g. {"type":"CherryStore","props":{"query":""},"children":[...]}. Descendant nodes attach to a key with a `bind` map from prop name to key, e.g. {"type":"input","props":{},"bind":{"value":"query"}}. A key is visible only inside its `CherryStore` subtree; nested stores inherit their ancestors' keys. Never bind a key that no enclosing `CherryStore` declares.

SQL DIALECT: write the query in {DIALECT} SQL, and {JSON_HINT}.

SQL PARAMETERS: a component may declare view `params` (shown by get_ui_component). To filter by one, write its token `{{name}}` directly in the query — never inside quotes or a string literal: `WHERE status = {{search}}`, not `'{{search}}'`. A declared default of `''` matches nothing, so guard an empty filter to show all rows, e.g. `WHERE ({{search}} = '' OR status = {{search}})`. Filter with an exact comparison only (no LIKE or ILIKE).

WORKFLOW:
1. Call get_db_schema and get_ui_components_index to understand what is available, then get_ui_component for the components you will use.
2. Draft a single SQL query that returns the complete layout node as a JSON text column. Call query_db with it.
3. Respond with ONLY the returned layout JSON — no prose, no markdown."#;

/// Build the system prompt for a dialect by substituting its two dependent
/// fragments into [`SYSTEM_PROMPT`].
fn system_prompt(dialect: Dialect) -> String {
    SYSTEM_PROMPT
        .replace("{DIALECT}", dialect.label())
        .replace("{JSON_HINT}", dialect.json_text_hint())
}

/// The message appended on retry attempts.
fn corrective_message() -> &'static str {
    "Your previous response did not satisfy the schema, or a `filter` did not bind its query \
     parameter. Call query_db with a corrected query that returns the layout node JSON and \
     references every filter `param` as a bare `{{name}}` token (never inside quotes), then \
     respond with ONLY that JSON object — no other text."
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn builder_builds_synchronously() {
        let cherry = Cherry::builder()
            .ai(AiConfig {
                base_url: "http://localhost".into(),
                api_key: "k".into(),
                model: "m".into(),
                provider_name: "t".into(),
            })
            .max_attempts(3)
            .build()
            .unwrap();

        assert_eq!(cherry.max_attempts, Some(3));
    }

    #[test]
    fn parse_layout_type_checks_against_the_catalogue() {
        let catalogue = Catalogue::parse(&serde_json::json!({
            "schemaVersion": "1",
            "components": {
                "screen": {
                    "description": "root",
                    "props": { "title": { "description": "t", "required": true, "type": "string" } }
                }
            }
        }))
        .unwrap();

        let ok = parse_layout(&catalogue, r#"{"type":"screen","props":{"title":"x"}}"#);
        assert!(ok.is_ok());

        let missing = parse_layout(&catalogue, r#"{"type":"screen"}"#);
        assert!(matches!(missing, Err(Error::Sdui(_))));

        let not_json = parse_layout(&catalogue, "oops");
        assert!(matches!(not_json, Err(Error::Serde(_))));
    }

    #[test]
    fn system_prompt_renders_literal_tokens_and_dialect_hints() {
        let prompt = system_prompt(Dialect::Postgres);

        // Literal `{{name}}`, not a doubled-format artifact or a raw marker.
        assert!(prompt.contains("`{{name}}`"));
        assert!(!prompt.contains("{DIALECT}"));
        assert!(!prompt.contains("{JSON_HINT}"));

        // The dialect fragments are substituted, period intact.
        assert!(prompt.contains("write the query in PostgreSQL SQL"));
        assert!(prompt.contains("json_build_object"));
    }

    fn filter_catalogue() -> Catalogue {
        Catalogue::parse(&serde_json::json!({
            "schemaVersion": "1",
            "components": {
                "screen": { "description": "root", "props": {} },
                "filter": {
                    "description": "filter",
                    "props": { "param": { "description": "p", "required": true, "type": "string" } },
                    "params": {
                        "search": { "description": "s", "type": "string", "default": "" },
                        "status": { "description": "st", "type": "string", "default": "" }
                    }
                }
            }
        }))
        .unwrap()
    }

    fn filter_layout(catalogue: &Catalogue) -> SduiNode {
        catalogue
            .parse_node(&serde_json::json!({
                "type": "screen",
                "children": [{ "type": "filter", "props": { "param": "search" } }]
            }))
            .unwrap()
    }

    #[test]
    fn filter_param_must_be_bound_by_the_query() {
        let catalogue = filter_catalogue();
        let layout = filter_layout(&catalogue);

        assert!(
            verify_query_params(
                &catalogue,
                &layout,
                "SELECT * FROM t WHERE name = {{search}}",
                Dialect::Postgres
            )
            .is_ok()
        );

        let error =
            verify_query_params(&catalogue, &layout, "SELECT 1", Dialect::Postgres).unwrap_err();

        assert!(matches!(error, Error::UnboundParam { param } if param == "search"));
    }

    #[test]
    fn layout_without_filter_params_is_unconstrained() {
        let catalogue = filter_catalogue();

        let layout = catalogue
            .parse_node(&serde_json::json!({ "type": "screen" }))
            .unwrap();

        assert!(verify_query_params(&catalogue, &layout, "SELECT 1", Dialect::Postgres).is_ok());
    }

    #[test]
    fn every_filter_param_must_be_bound() {
        let catalogue = filter_catalogue();

        let layout = catalogue
            .parse_node(&serde_json::json!({
                "type": "screen",
                "children": [
                    { "type": "filter", "props": { "param": "search" } },
                    { "type": "filter", "props": { "param": "status" } }
                ]
            }))
            .unwrap();

        // Binding one of two is not enough: the missing `status` is rejected.
        let error = verify_query_params(
            &catalogue,
            &layout,
            "SELECT * FROM t WHERE name = {{search}}",
            Dialect::Postgres,
        )
        .unwrap_err();

        assert!(matches!(error, Error::UnboundParam { param } if param == "status"));

        // Binding every filter param is accepted.
        assert!(
            verify_query_params(
                &catalogue,
                &layout,
                "SELECT * FROM t WHERE name = {{search}} AND status = {{status}}",
                Dialect::Postgres
            )
            .is_ok()
        );
    }
}
