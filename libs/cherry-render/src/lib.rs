// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! # cherry-render
//!
//! Compiles an intent into a server-driven UI layout by driving an agentic
//! tool loop through [`cherry_ai`] and parsing the model's final answer against
//! the app's A2UI [`Catalog`].
//!
//! The library is agnostic of the AI provider, the database, and the UI
//! domain:
//!
//! - **AI provider** — configured via [`AiConfig`] (base URL, API key, model).
//!   Any OpenAI-compatible endpoint works (OpenRouter, OpenAI, Groq, DeepSeek,
//!   ...). Structured output is emulated, so endpoints without native
//!   JSON-schema support still yield a typed layout.
//! - **Database** — via [`GenerateArgs`], the library connects and provides
//!   the `get_db_schema` and `query_db` tools itself. It never executes SQL
//!   beyond its own read-only tool.
//! - **UI** — the surface schema lives in [`cherry_a2ui`]; the app's bound A2UI
//!   catalog is carried in [`GenerateArgs`] and served to the model via the
//!   `get_ui_components_index` and `get_ui_component` tools.
//!
//! The entry point is [`Cherry`], a **stateless** engine built once per
//! process from boot-env config. Everything tenant-specific travels per
//! invocation in [`GenerateArgs`]:
//!
//! ```no_run
//! use cherry_render::{AiConfig, Cherry, Dialect, GenerateArgs};
//! use cherry_a2ui::Catalog;
//! # fn example() -> Result<(), cherry_render::Error> {
//! let ai = AiConfig {
//!     base_url: "https://api.deepseek.com".into(),
//!     api_key: "sk-...".into(),
//!     model: "deepseek-flash".into(),
//!     provider_name: "cherry".into(),
//! };
//!
//! let cherry = Cherry::builder().ai(ai).max_attempts(3).build();
//!
//! let components = Catalog::parse(&serde_json::json!({
//!     "protocolVersion": "1.0",
//!     "catalogId": "urn:cherry:catalog:example",
//!     "components": {
//!         "screen": {
//!             "type": "object",
//!             "properties": { "component": { "const": "screen" } },
//!             "required": ["component"]
//!         }
//!     }
//! }))?;
//!
//! let args = GenerateArgs {
//!     dialect: Dialect::Postgres,
//!     database_url: "postgres://user:pass@localhost/db".into(),
//!     schema: "public".into(),
//!     components,
//!     ai: None, // falls back to the optional boot-env AiConfig
//! };
//!
//! # let runtime = tokio::runtime::Runtime::new().unwrap();
//! # runtime.block_on(async {
//! let layout = cherry.generate_text("show a grid of expenses", args).await?;
//! # Ok::<_, cherry_render::Error>(())
//! # })
//! # }
//! ```

mod bindings;
mod cherry;
mod config;
mod db;
mod error;
mod materialize;
mod params;
mod result;
mod schema;
mod toolset;

pub use cherry::{Cherry, CherryBuilder, GenerateArgs, View};
pub use cherry_ai::AiConfig;
pub use config::Dialect;
pub use error::Error;
pub use materialize::materialize;
pub use params::Params;
pub use result::Result;

pub use cherry_a2ui::{
    Catalog, ComponentDefinition, ParamDefinition, ParamType, RenderedSurface, Scalar,
    SurfaceLayout,
};
