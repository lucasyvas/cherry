// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The primary entry point: [`Cherry`], a single-purpose engine that compiles
//! an intent into an A2UI v1.0 surface via [`cherry_ai`]'s structured
//! generation loop.
//!
//! A `Cherry` is **stateless**: it holds only the process-boot configuration
//! (AI provider default + retry cap). Everything tenant-specific — the
//! database to talk to, the schema to introspect, the A2UI catalog, and
//! (optionally) the AI provider to call — is carried per invocation in
//! [`GenerateArgs`], so a single `Cherry` (and a single axum state slot) serves
//! every tenant.

use cherry_a2ui::{Catalog, SurfaceLayout};
use cherry_ai::{AiConfig, Output};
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
    ai: Option<AiConfig>,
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
    /// The app's bound A2UI catalog — both what the model may reference and
    /// the validator its answer is parsed against.
    pub components: Catalog,
    /// Per-call AI provider override (`None` = the boot-env default).
    pub ai: Option<AiConfig>,
}

/// The result of compiling an intent: the validated A2UI surface layout plus
/// the read-only data query that feeds it.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// The parsed, validated A2UI surface layout.
    pub layout: SurfaceLayout,
    /// The winning `query_db` SQL, validated by re-running it during output
    /// validation.
    pub query: String,
}

impl Cherry {
    /// Start building a `Cherry`.
    pub fn builder() -> CherryBuilder {
        CherryBuilder::default()
    }

    /// Compile an intent into an A2UI v1.0 surface layout.
    ///
    /// Runs the agentic tool loop (the model may call any of the four tools),
    /// then parses the final answer against the app's [`Catalog`]. With a
    /// retry budget configured, an invalid answer is re-asked with a corrective
    /// message until the budget is exhausted. The returned [`View`] pairs the
    /// validated surface with the winning query whose result is mounted at
    /// `/data` when the view is rendered. The database pool and toolset are
    /// built for this call and dropped when it returns.
    ///
    /// # Errors
    ///
    /// Returns an error if no AI provider is available (neither a tenant model
    /// nor a boot-env default), the provider fails, a tool fails, or the model
    /// cannot produce a surface the catalog accepts (within the attempt
    /// budget, if retries are configured).
    pub async fn generate_text(
        &self,
        prompt: impl Into<String>,
        args: GenerateArgs,
    ) -> Result<View> {
        let prompt = prompt.into();

        let ai = args
            .ai
            .clone()
            .or_else(|| self.ai.clone())
            .ok_or_else(|| Error::Tool("an AI config is required".into()))?;

        let catalog = args.components.clone();

        let Session {
            tools,
            dialect,
            pool,
            params,
        } = session(args).await?;

        let output = Output::with_tool_calls("a2ui_surface", cherry_a2ui::output_schema(), {
            let catalog = catalog.clone();
            let pool = pool.clone();
            let params = params.clone();

            move |text: &str, calls: &[cherry_ai::ToolCall]| {
                let layout = parse_layout(&catalog, text)?;
                let query = winning_query(calls);

                verify_query_params(&catalog, &layout, &query, dialect)?;
                verify_query_result(&pool, &layout, &query, dialect, &params)?;

                Ok(layout)
            }
        });

        let request = cherry_ai::Request {
            ai,
            system: system_prompt(dialect, &catalog)?,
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
    /// the database, catalog, and optional boot-env AI default are resolved per
    /// invocation.
    pub fn build(self) -> Cherry {
        Cherry {
            ai: self.ai,
            max_attempts: self.max_attempts,
        }
    }
}

/// Parse the model's answer as an A2UI surface and validate it against the
/// pinned catalog. The model must return a pure JSON object; malformed
/// responses are rejected and corrected through the retry loop.
fn parse_layout(catalog: &Catalog, text: &str) -> Result<SurfaceLayout> {
    let trimmed = text.trim();

    if trimmed.is_empty() {
        return Err(Error::EmptyResponse);
    }

    let value: Value = serde_json::from_str(trimmed).map_err(Error::InvalidJson)?;

    Ok(catalog.parse_surface(value)?)
}

/// Every query parameter a surface filters by must be declared by the catalog
/// and referenced as a `{{name}}` token in the winning query, so a request value
/// is actually bound rather than silently ignored.
fn verify_query_params(
    catalog: &Catalog,
    layout: &SurfaceLayout,
    query: &str,
    dialect: Dialect,
) -> Result<()> {
    let referenced = crate::params::referenced(query, dialect).map_err(Error::Tool)?;

    for param in layout.query_params() {
        if !catalog.params().contains_key(&param) {
            return Err(Error::UnknownParam { param });
        }

        if !referenced.contains(&param) {
            return Err(Error::UnboundParam { param });
        }
    }

    Ok(())
}

/// Build the per-call machinery for a [`GenerateArgs`]: the database pool and
/// the four-tool toolset. The component tools are derived from the app's
/// catalog here — the index is a lightweight `name -> description` map, and the
/// by-name tool serves a single component's full A2UI JSON Schema definition.
/// All of it is dropped when the call returns.
struct Session {
    tools: Toolset,
    dialect: Dialect,
    pool: sqlx::AnyPool,
    params: BTreeMap<String, cherry_a2ui::ParamDefinition>,
}

async fn session(args: GenerateArgs) -> Result<Session> {
    let dialect = args.dialect;
    let schema = args.schema;
    let params = args.components.params().clone();

    // The index is derived at runtime, not read from disk.
    let index = args
        .components
        .iter()
        .map(|(name, definition)| (name.to_owned(), definition.description().to_owned()))
        .collect::<BTreeMap<String, String>>();

    let index = serde_json::to_string(&index)?;

    // The by-name tool resolves one component against the same catalog.
    let catalog = args.components.clone();

    let pool = crate::db::connect(&args.database_url).await?;
    let schema_pool = pool.clone();
    let query_pool = pool.clone();
    let query_params = params.clone();

    let tools = Toolset::builder()
        .get_db_schema(async move || crate::db::introspect(&schema_pool, &schema).await)
        .get_ui_components_index(async move || Ok(index.clone()))
        .get_ui_component(async move |name: String| match catalog.component(&name) {
            Some(definition) => {
                serde_json::to_string(definition.schema()).map_err(|err| err.to_string())
            }
            None => Err(format!("unknown component `{name}`")),
        })
        .query_db(async move |sql| {
            crate::db::fetch_data(&query_pool, &sql, dialect, &query_params, &Params::new()).await
        })
        .build()?;

    Ok(Session {
        tools,
        dialect,
        pool,
        params,
    })
}

/// Re-run the winning SQL during output validation, parse its JSON payload, and
/// verify that every surface binding resolves against the actual result. This
/// catches invalid SQL and invented/renamed fields before a layout is stored.
fn verify_query_result(
    pool: &sqlx::AnyPool,
    layout: &SurfaceLayout,
    query: &str,
    dialect: Dialect,
    definitions: &BTreeMap<String, cherry_a2ui::ParamDefinition>,
) -> Result<()> {
    if query.trim().is_empty() {
        return Err(Error::Query("no SQL query was produced".into()));
    }

    let handle = tokio::runtime::Handle::current();

    let output = tokio::task::block_in_place(|| {
        handle.block_on(crate::db::fetch_data(
            pool,
            query,
            dialect,
            definitions,
            &Params::new(),
        ))
    })
    .map_err(Error::Query)?;

    let data: Value = serde_json::from_str(&output)?;

    crate::bindings::verify(layout, &data)
}

/// The SQL of the last `query_db` tool call — the one whose result feeds the
/// validated surface. Empty when the model produced a surface without querying.
fn winning_query(calls: &[cherry_ai::ToolCall]) -> String {
    calls
        .iter()
        .rev()
        .find(|call| call.name == ToolName::QueryDb.as_str())
        .and_then(|call| call.input.get("sql").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_default()
}

/// The system prompt: the A2UI surface envelope plus tool-driven education —
/// the model discovers the app's components via `get_ui_components_index` and
/// `get_ui_component`.
///
/// Kept as a raw string so the JSON examples and the `{{name}}` token read
/// literally; [`system_prompt`] substitutes the dialect-dependent fragments.
const SYSTEM_PROMPT: &str = r#"You are a server-driven UI compiler. You have access to these tools:
- get_db_schema: returns the database schema
- get_ui_components_index: returns the available UI components and a short description of each
- get_ui_component: returns one component's exact A2UI JSON Schema definition, by name
- query_db: runs a read-only SQL query and returns its JSON result

The response must be one A2UI v1.0 surface layout: {"components": [<flat component objects>], "dataModel": {<optional static defaults>}}.
Components form a flat graph keyed by `id`: include exactly one component with id "root", and it must be a `screen`. Every component needs `id` and `component` fields. Component ids must be ASCII identifiers: start with a letter or `_`, followed only by letters, digits, or `_` (for example `customersTable`, never `customers-table`). Container components reference their children by those exact ids through `children` (an array of ids), or through a dynamic list template {"path": "/data/<list>", "componentId": "<id>"} as the `children` value itself (never wrap the template object in an array) to repeat a template component over a data list. Call get_ui_components_index to discover the available components, then get_ui_component for each component you plan to use and follow its exact JSON Schema properties.

DATA BINDING: the SQL query result is mounted at `/data` when the view renders. Bind a prop to it with {"@path": "/data/<field>"} (or a relative path inside a repeated template item; relative template paths have no leading `/`, e.g. {"@path": "name"}, NOT {"@path": "/name"}). Every binding path MUST match a key actually present in the query_db JSON result (for a template item, a key present on that item's object). Never invent field names or assume an aggregate alias: if query_db did not return a key, either change the SQL so it does or bind an existing key. Use the query_db result to learn the actual shape. Static `dataModel` is only for literal defaults or local state, and must never contain a top-level `data` key. Client interaction state for filters lives at `/ui/<param>`.

INTERACTIVITY: to filter, emit a `filter` component with `param` and `label` (and optional `placeholder`). Do NOT emit its `value` or `action`: the server supplies the `/ui/<param>` binding and the `cherry.reloadView` action. Every filter `param` must be declared by the catalog and referenced in the SQL query.

SQL DIALECT: write the query in {DIALECT} SQL, and {JSON_HINT}.

{QUERY_PARAMS}

SQL PARAMETERS: to filter by a declared query parameter, write its token `{{name}}` directly in the query — never inside quotes or a string literal: `WHERE status = {{search}}`, not `'{{search}}'`. A declared default of `''` matches nothing, so guard an empty filter to show all rows, e.g. `WHERE ({{search}} = '' OR status = {{search}})`. Filter with an exact comparison only (no LIKE or ILIKE).

WORKFLOW:
1. Call get_db_schema and get_ui_components_index to understand what is available, then get_ui_component for the components you will use.
2. Draft a single SQL query that returns exactly one row with one JSON text column containing the data the surface needs. Call query_db with it to verify the result shape. If the result is empty, missing keys you plan to bind, or lacks the rows the surface needs, fix the SQL (for example guard an empty filter default) and call query_db again before answering.
3. Respond with ONLY the A2UI surface layout JSON — no prose, no markdown."#;

/// Build the system prompt by substituting the dialect-dependent fragments and
/// the catalog's declared query parameters into [`SYSTEM_PROMPT`].
fn system_prompt(dialect: Dialect, catalog: &Catalog) -> Result<String> {
    Ok(SYSTEM_PROMPT
        .replace("{DIALECT}", dialect.label())
        .replace("{JSON_HINT}", dialect.json_text_hint())
        .replace("{QUERY_PARAMS}", &query_params_section(catalog)?))
}

/// Tell the model exactly which filter parameters the catalog declares. A
/// filter may only name one of these, so naming an undeclared one (for example
/// `status` in a catalog that only declares `search`) is rejected.
fn query_params_section(catalog: &Catalog) -> Result<String> {
    if catalog.params().is_empty() {
        return Ok(
            "QUERY PARAMETERS: this catalog declares no filter parameters. Do not emit \
             `filter` components or `{{name}}` tokens."
                .to_owned(),
        );
    }

    let params = serde_json::to_string(catalog.params())?;

    Ok(format!(
        "QUERY PARAMETERS: these are the ONLY view query parameters declared by the catalog. \
         A `filter` component's `param` and its SQL `{{{{name}}}}` token must use one of these \
         names; if none fit the request, omit filters.\n{params}"
    ))
}

/// The message appended on retry attempts.
fn corrective_message() -> &'static str {
    "Your previous response did not satisfy the A2UI surface schema, or a `filter` did not \
     bind its query parameter. Call query_db again if the data query needs fixing, then respond \
     with ONLY the corrected A2UI surface JSON object (rooted at a `screen` with id \"root\") — \
     no prose, no markdown code fences. Use ASCII component ids (letters, digits, underscores \
     only; e.g. `customersTable`, not `customers-table`). A dynamic `children` template is a \
     single template object, not an array-wrapped object. Every filter `param` must appear in the \
     winning SQL query as a bare `{{name}}` token, never inside quotes."
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    const COMMON: &str = "https://a2ui.org/specification/v1_0/common_types.json";

    fn screen_catalog() -> Catalog {
        Catalog::parse(&serde_json::json!({
            "protocolVersion": "1.0",
            "catalogId": "urn:cherry:catalog:test",
            "components": {
                "screen": {
                    "type": "object",
                    "allowedParents": ["Surface"],
                    "properties": {
                        "component": { "const": "screen" },
                        "title": { "$ref": format!("{COMMON}#/$defs/DynamicString") },
                        "children": { "$ref": format!("{COMMON}#/$defs/ChildList") }
                    },
                    "required": ["component", "title"],
                    "additionalProperties": false
                }
            }
        }))
        .unwrap()
    }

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
            .build();

        assert_eq!(cherry.max_attempts, Some(3));
    }

    #[test]
    fn parse_layout_type_checks_against_the_catalog() {
        let catalog = screen_catalog();

        let ok = parse_layout(
            &catalog,
            r#"{"components":[{"id":"root","component":"screen","title":"x"}]}"#,
        );

        assert!(ok.is_ok());

        let missing = parse_layout(
            &catalog,
            r#"{"components":[{"id":"root","component":"screen"}]}"#,
        );

        assert!(matches!(missing, Err(Error::A2ui(_))));

        let not_json = parse_layout(&catalog, "oops");

        assert!(matches!(not_json, Err(Error::InvalidJson(_))));
    }

    #[test]
    fn parse_layout_rejects_markdown_fences_and_surrounding_prose() {
        let catalog = screen_catalog();
        let json = r#"{"components":[{"id":"root","component":"screen","title":"x"}]}"#;

        let fenced = format!("```json\n{json}\n```");
        let prose = format!("Here is the surface:\n\n{json}\n");

        assert!(matches!(
            parse_layout(&catalog, &fenced),
            Err(Error::InvalidJson(_))
        ));
        assert!(matches!(
            parse_layout(&catalog, &prose),
            Err(Error::InvalidJson(_))
        ));
    }

    #[test]
    fn parse_layout_reports_an_empty_response() {
        let catalog = screen_catalog();

        assert!(matches!(
            parse_layout(&catalog, "  \n "),
            Err(Error::EmptyResponse)
        ));
    }

    #[test]
    fn system_prompt_renders_literal_tokens_and_dialect_hints() {
        let prompt = system_prompt(Dialect::Postgres, &screen_catalog()).unwrap();

        // Literal `{{name}}`, not a doubled-format artifact or a raw marker.
        assert!(prompt.contains("`{{name}}`"));
        assert!(!prompt.contains("{DIALECT}"));
        assert!(!prompt.contains("{JSON_HINT}"));
        assert!(!prompt.contains("{QUERY_PARAMS}"));
        assert!(prompt.contains("declares no filter parameters"));

        // The dialect fragments are substituted, period intact.
        assert!(prompt.contains("write the query in PostgreSQL SQL"));
        assert!(prompt.contains("json_build_object"));

        // A2UI surface guidance replaces the old node-tree/CherryStore prompt.
        assert!(prompt.contains("\"components\""));
        assert!(prompt.contains("/data"));
        assert!(prompt.contains("cherry.reloadView"));
        assert!(prompt.contains("ASCII identifiers"));
        assert!(!prompt.contains("CherryStore"));
    }

    fn filter_catalog() -> Catalog {
        Catalog::parse(&serde_json::json!({
            "protocolVersion": "1.0",
            "catalogId": "urn:cherry:catalog:test",
            "components": {
                "screen": {
                    "type": "object",
                    "allowedParents": ["Surface"],
                    "properties": {
                        "component": { "const": "screen" },
                        "children": { "$ref": format!("{COMMON}#/$defs/ChildList") }
                    },
                    "required": ["component"],
                    "additionalProperties": false
                },
                "filter": {
                    "type": "object",
                    "properties": {
                        "component": { "const": "filter" },
                        "param": { "type": "string" },
                        "label": { "$ref": format!("{COMMON}#/$defs/DynamicString") },
                        "value": { "$ref": format!("{COMMON}#/$defs/DynamicString") },
                        "action": { "$ref": format!("{COMMON}#/$defs/Action") }
                    },
                    "required": ["component", "param", "label"],
                    "additionalProperties": false
                }
            },
            "metadata": {
                "extensions": {
                    "cherryQueryParams": {
                        "search": { "description": "s", "type": "string", "default": "" },
                        "status": { "description": "st", "type": "string", "default": "" }
                    }
                }
            }
        }))
        .unwrap()
    }

    fn filter_layout(catalog: &Catalog) -> SurfaceLayout {
        catalog
            .parse_surface(serde_json::json!({
                "components": [
                    { "id": "root", "component": "screen", "children": ["f"] },
                    { "id": "f", "component": "filter", "param": "search", "label": "Search" }
                ]
            }))
            .unwrap()
    }

    #[test]
    fn filter_param_must_be_bound_by_the_query() {
        let catalog = filter_catalog();
        let layout = filter_layout(&catalog);

        assert!(
            verify_query_params(
                &catalog,
                &layout,
                "SELECT * FROM t WHERE name = {{search}}",
                Dialect::Postgres
            )
            .is_ok()
        );

        let error =
            verify_query_params(&catalog, &layout, "SELECT 1", Dialect::Postgres).unwrap_err();

        assert!(matches!(error, Error::UnboundParam { param } if param == "search"));
    }

    #[test]
    fn layout_without_filter_params_is_unconstrained() {
        let catalog = filter_catalog();

        let layout = catalog
            .parse_surface(serde_json::json!({
                "components": [{ "id": "root", "component": "screen" }]
            }))
            .unwrap();

        assert!(verify_query_params(&catalog, &layout, "SELECT 1", Dialect::Postgres).is_ok());
    }

    #[test]
    fn every_filter_param_must_be_bound() {
        let catalog = filter_catalog();

        let layout = catalog
            .parse_surface(serde_json::json!({
                "components": [
                    { "id": "root", "component": "screen", "children": ["a", "b"] },
                    { "id": "a", "component": "filter", "param": "search", "label": "Search" },
                    { "id": "b", "component": "filter", "param": "status", "label": "Status" }
                ]
            }))
            .unwrap();

        // Binding one of two is not enough: the missing `status` is rejected.
        let error = verify_query_params(
            &catalog,
            &layout,
            "SELECT * FROM t WHERE name = {{search}}",
            Dialect::Postgres,
        )
        .unwrap_err();

        assert!(matches!(error, Error::UnboundParam { param } if param == "status"));

        // Binding every filter param is accepted.
        assert!(
            verify_query_params(
                &catalog,
                &layout,
                "SELECT * FROM t WHERE name = {{search}} AND status = {{status}}",
                Dialect::Postgres
            )
            .is_ok()
        );
    }

    #[test]
    fn builder_builds_without_an_ai_config() {
        let cherry = Cherry::builder().build();
        assert!(cherry.ai.is_none());
    }

    #[tokio::test]
    async fn generate_text_requires_an_ai_config() {
        let cherry = Cherry::builder().build();

        let error = cherry
            .generate_text(
                "show customers",
                GenerateArgs {
                    dialect: Dialect::Postgres,
                    database_url: SecretString::from("not a database url".to_owned()),
                    schema: "public".into(),
                    components: screen_catalog(),
                    ai: None,
                },
            )
            .await
            .unwrap_err();

        assert!(matches!(error, Error::Tool(message) if message.contains("AI config")));
    }

    #[test]
    fn winning_query_is_the_last_sql_tool_call() {
        let calls = vec![
            cherry_ai::ToolCall {
                name: "get_ui_component".into(),
                input: serde_json::json!({ "sql": "SELECT 'ignored'" }),
            },
            cherry_ai::ToolCall {
                name: "query_db".into(),
                input: serde_json::json!({ "sql": "SELECT 1" }),
            },
            cherry_ai::ToolCall {
                name: "query_db".into(),
                input: serde_json::json!({ "sql": "SELECT 2" }),
            },
        ];

        assert_eq!(winning_query(&calls), "SELECT 2");
        assert_eq!(winning_query(&[]), "");

        assert_eq!(
            winning_query(&[cherry_ai::ToolCall {
                name: "query_db".into(),
                input: serde_json::json!({}),
            }]),
            ""
        );
    }

    #[test]
    fn system_prompt_lists_only_declared_query_params() {
        let prompt = system_prompt(Dialect::Postgres, &filter_catalog()).unwrap();

        assert!(prompt.contains("ONLY view query parameters"));
        assert!(prompt.contains(r#""search":{"description":"s","type":"string","default":""}"#));
        assert!(prompt.contains(r#""status":{"description":"st","type":"string","default":""}"#));
    }

    #[test]
    fn corrective_message_restates_the_contract() {
        let message = corrective_message();

        assert!(message.contains("A2UI surface"));
        assert!(message.contains("query_db"));
        assert!(message.contains("ASCII component ids"));
        assert!(message.contains("{{name}}"));
    }

    #[test]
    fn verify_query_params_rejects_unknown_and_malformed_input() {
        let catalog = filter_catalog();

        let layout = SurfaceLayout {
            components: vec![
                serde_json::json!({ "id": "root", "component": "screen", "children": ["f"] }),
                serde_json::json!({
                    "id": "f",
                    "component": "filter",
                    "param": "unknown",
                    "label": "Unknown"
                }),
            ],
            data_model: None,
        };

        assert!(matches!(
            verify_query_params(&catalog, &layout, "SELECT 1", Dialect::Postgres),
            Err(Error::UnknownParam { param }) if param == "unknown"
        ));

        let layout = filter_layout(&catalog);

        assert!(matches!(
            verify_query_params(&catalog, &layout, "SELECT {{search", Dialect::Postgres),
            Err(Error::Tool(_))
        ));
    }

    fn ai_config() -> AiConfig {
        AiConfig {
            base_url: "http://localhost".into(),
            api_key: "k".into(),
            model: "m".into(),
            provider_name: "t".into(),
        }
    }

    #[test]
    fn parse_layout_trims_surrounding_whitespace() {
        let catalog = screen_catalog();

        assert!(
            parse_layout(
                &catalog,
                "\n  {\"components\":[{\"id\":\"root\",\"component\":\"screen\",\"title\":\"x\"}]}  \n"
            )
            .is_ok()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn verify_query_result_rejects_an_empty_query_before_using_the_pool() {
        sqlx::any::install_default_drivers();

        let pool = sqlx::any::AnyPoolOptions::new()
            .connect_lazy("postgres://user:pass@127.0.0.1:1/cherry")
            .unwrap();

        let layout = SurfaceLayout {
            components: vec![
                serde_json::json!({ "id": "root", "component": "screen", "title": "x" }),
            ],
            data_model: None,
        };

        let error = verify_query_result(&pool, &layout, "   ", Dialect::Postgres, &BTreeMap::new())
            .unwrap_err();

        assert!(matches!(error, Error::Query(message) if message.contains("no SQL")));
    }

    #[tokio::test]
    async fn generate_text_reports_a_database_connection_failure() {
        let cherry = Cherry::builder().ai(ai_config()).max_attempts(2).build();

        let error = cherry
            .generate_text(
                "show customers",
                GenerateArgs {
                    dialect: Dialect::Postgres,
                    database_url: SecretString::from("not a database url".to_owned()),
                    schema: "public".into(),
                    components: screen_catalog(),
                    ai: None,
                },
            )
            .await
            .unwrap_err();

        assert!(matches!(error, Error::Tool(message) if message.contains("failed to connect")));
    }
}
