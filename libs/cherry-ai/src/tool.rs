// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tool contract: a name, a description, a JSON Schema, and a synchronous
//! executor.

use serde_json::Value;
use std::sync::Arc;

/// A tool's execution closure: takes the model's JSON arguments and returns
/// the string result the model will see.
pub type ToolExecute = Arc<dyn Fn(Value) -> Result<String, String> + Send + Sync>;

/// A model-callable tool.
#[derive(Clone)]
pub struct Tool {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) input_schema: Value,
    pub(crate) execute: ToolExecute,
}

impl Tool {
    /// Build a tool from its wire contract and its executor. `input_schema` is
    /// a JSON Schema object.
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
        execute: impl Fn(Value) -> Result<String, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            input_schema,
            execute: Arc::new(execute),
        }
    }

    /// The tool's name.
    pub fn name(&self) -> &str {
        &self.name
    }
}
