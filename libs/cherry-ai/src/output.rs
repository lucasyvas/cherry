// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The expected response shape: a JSON Schema plus the parser that turns raw
//! model text into a typed value.

use schemars::{JsonSchema, schema_for};
use serde::de::DeserializeOwned;
use std::sync::Arc;

use crate::generate::ToolCall;

/// The parser signature for an output contract. The parser sees the final
/// answer text and every tool call made over the conversation, so a whole-result
/// check can reject an answer that is internally inconsistent (e.g. a layout
/// that does not reference the SQL a tool returned).
type ParseFn<T, E> = Arc<dyn Fn(&str, &[ToolCall]) -> Result<T, E> + Send + Sync>;

/// An output contract: a named JSON Schema and the parser that validates the
/// model's text against it.
pub struct Output<T, E> {
    name: String,
    schema: serde_json::Value,
    parse: ParseFn<T, E>,
}

impl<T, E> Output<T, E> {
    /// Build an output contract from a JSON Schema and a text-only parser. The
    /// parser is the final type check (and, for the emulated mode, the
    /// instruction the model is told to satisfy).
    pub fn new(
        name: impl Into<String>,
        schema: serde_json::Value,
        parse: impl Fn(&str) -> Result<T, E> + Send + Sync + 'static,
    ) -> Self {
        Self::with_tool_calls(name, schema, move |text, _calls| parse(text))
    }

    /// Build an output contract whose parser also receives every tool call made
    /// over the conversation. Use this when validity depends on the tools as
    /// well as the final answer.
    pub fn with_tool_calls(
        name: impl Into<String>,
        schema: serde_json::Value,
        parse: impl Fn(&str, &[ToolCall]) -> Result<T, E> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            schema,
            parse: Arc::new(parse),
        }
    }

    /// The schema's name, used in the system prompt.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The JSON Schema describing the expected value.
    pub fn schema(&self) -> &serde_json::Value {
        &self.schema
    }

    /// Parse model text into the expected value, with the conversation's tool
    /// calls available to the parser.
    pub(crate) fn parse(&self, text: &str, tool_calls: &[ToolCall]) -> Result<T, E> {
        (self.parse)(text, tool_calls)
    }
}

impl<T> Output<T, serde_json::Error>
where
    T: DeserializeOwned + JsonSchema + 'static,
{
    /// Derive the schema from `T` and parse with serde.
    pub fn object() -> Self {
        let schema = serde_json::to_value(schema_for!(T)).unwrap_or(serde_json::Value::Null);

        Self::new(T::schema_name(), schema, |text: &str| {
            serde_json::from_str(text)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_with_the_supplied_parser() {
        let output: Output<serde_json::Value, serde_json::Error> = Output::new(
            "thing",
            serde_json::json!({ "type": "object" }),
            |text: &str| serde_json::from_str(text),
        );

        assert_eq!(output.name(), "thing");
        assert!(output.parse(r#"{"a":1}"#, &[]).is_ok());
        assert!(output.parse("not json", &[]).is_err());
    }

    #[test]
    fn with_tool_calls_passes_the_calls_to_the_parser() {
        let output: Output<usize, serde_json::Error> = Output::with_tool_calls(
            "thing",
            serde_json::json!({ "type": "object" }),
            |_text: &str, calls: &[ToolCall]| Ok(calls.len()),
        );

        let calls = vec![ToolCall {
            name: "query_db".into(),
            input: serde_json::json!({}),
        }];

        assert!(matches!(output.parse("{}", &calls), Ok(1)));
    }

    #[test]
    fn object_derives_a_named_schema() {
        #[derive(serde::Serialize, serde::Deserialize, JsonSchema)]
        struct Thing {
            name: String,
        }

        let output: Output<Thing, serde_json::Error> = Output::object();

        assert_eq!(output.name(), "Thing");
        assert_eq!(output.schema()["type"], "object");
        assert!(output.parse(r#"{"name":"x"}"#, &[]).is_ok());
        assert!(output.parse("not json", &[]).is_err());
    }
}
