// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The generation entry point: drive the agent loop and return a typed,
//! schema-conformant value.

use serde_json::Value;
use tracing::debug;

use crate::client::{
    ChatMessage, Client, ClientToolCall, DEFAULT_RETRIES, OutboundFunction, OutboundToolCall,
};

use crate::config::AiConfig;
use crate::error::Error;
use crate::output::Output;
use crate::stop::{StepState, StopWhen};
use crate::tool::Tool;

/// A structured generation request.
pub struct Request<T, E> {
    /// Provider configuration.
    pub ai: AiConfig,
    /// The domain system prompt.
    pub system: String,
    /// The user prompt.
    pub prompt: String,
    /// Tools available to the model.
    pub tools: Vec<Tool>,
    /// The expected response shape.
    pub output: Output<T, E>,
    /// Extra stop conditions.
    pub stop_when: Option<StopWhen>,
    /// Transport retries for transient provider failures; the transport's
    /// default when `None`.
    pub max_retries: Option<u32>,
    /// Total output attempts (`1` means no emulation retries).
    pub max_output_attempts: u32,
    /// Domain-specific message appended when a retry is needed. When `None`, a
    /// generic schema-correction message is used.
    pub corrective: Option<String>,
}

/// A tool call the model made.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// The tool's name.
    pub name: String,
    /// The arguments the model supplied.
    pub input: Value,
}

/// A successful structured generation.
#[derive(Debug, Clone)]
pub struct GenerateResult<T> {
    /// The parsed, schema-conformant value.
    pub output: T,
    /// The raw text of the final model answer.
    pub text: String,
    /// Every tool call made over the conversation, in order.
    pub tool_calls: Vec<ToolCall>,
}

/// One attempt's outcome: the conversation as it stands plus the final text and
/// the tool calls made along the way.
struct Run {
    messages: Vec<ChatMessage>,
    text: String,
    tool_calls: Vec<ToolCall>,
}

/// Generate a typed value, driving tools and (in emulated mode) re-asking until
/// the answer satisfies the requested schema.
///
/// # Errors
///
/// Returns [`Error::Provider`] if the provider call fails and
/// [`Error::NoOutput`] if the model never produces schema-conformant output
/// within the attempt budget.
pub async fn generate<T, E>(request: Request<T, E>) -> Result<GenerateResult<T>, Error<E>>
where
    E: std::error::Error + Send + Sync + 'static,
{
    let attempts = request.max_output_attempts.max(1);
    let mut attempt = 0u32;

    let mut messages: Vec<ChatMessage> = vec![
        ChatMessage::System {
            content: system_message(&request),
        },
        ChatMessage::User {
            content: request.prompt.clone(),
        },
    ];

    // Tool calls accumulate across attempts: a retry resumes the conversation,
    // so the final answer may rely on a query from an earlier attempt.
    let mut tool_calls: Vec<ToolCall> = Vec::new();

    loop {
        attempt += 1;

        debug!(attempt, "structured output attempt");

        let run = run(&request, &messages).await?;
        let text = run.text;

        tool_calls.extend(run.tool_calls);

        match request.output.parse(&text, &tool_calls) {
            Ok(output) => {
                debug!(attempt, "structured output accepted");

                return Ok(GenerateResult {
                    output,
                    text,
                    tool_calls,
                });
            }

            Err(source) if attempt >= attempts => {
                return Err(Error::NoOutput { attempts, source });
            }

            Err(source) => {
                debug!(attempt, attempts, error = ?source, "structured output rejected; re-asking");

                // Resume from the conversation so far so the model sees its own
                // invalid answer and a correction that includes the actual reason.
                let detail = error_chain(&source);

                messages = run.messages;

                messages.push(ChatMessage::User {
                    content: correction_message(&request, &detail),
                });
            }
        }
    }
}

/// Run one attempt: call the model, execute any requested tools, and repeat
/// until it answers or a stop condition fires.
async fn run<T, E>(request: &Request<T, E>, initial: &[ChatMessage]) -> Result<Run, Error<E>> {
    let client = Client::new(request.ai.clone());
    let retries = request.max_retries.unwrap_or(DEFAULT_RETRIES);

    let mut messages = initial.to_vec();
    let mut tool_calls = Vec::new();
    let mut step = 0usize;

    loop {
        step += 1;

        debug!(step, messages = messages.len(), "agent step");

        let completion = client
            .complete(&messages, &request.tools, retries)
            .await
            .map_err(Error::Provider)?;

        if completion.tool_calls.is_empty() {
            let text = completion.content;

            debug!(chars = text.len(), "agent answered");

            messages.push(ChatMessage::Assistant {
                content: Some(text.clone()),
                tool_calls: None,
            });

            return Ok(Run {
                messages,
                text,
                tool_calls,
            });
        }

        messages.push(ChatMessage::Assistant {
            content: (!completion.content.is_empty()).then(|| completion.content.clone()),
            tool_calls: Some(completion.tool_calls.iter().map(outbound_call).collect()),
        });

        let names: Vec<String> = completion
            .tool_calls
            .iter()
            .map(|call| call.name.clone())
            .collect();

        for call in &completion.tool_calls {
            tool_calls.push(ToolCall {
                name: call.name.clone(),
                input: parse_arguments(&call.arguments),
            });

            debug!(tool = %call.name, arguments_len = call.arguments.len(), "tool call");

            let output = execute_tool(&request.tools, call);

            debug!(tool = %call.name, result_len = output.len(), "tool result");

            messages.push(ChatMessage::Tool {
                tool_call_id: call.id.clone(),
                content: output,
            });
        }

        if should_stop(request, step, &names) {
            return Ok(Run {
                messages,
                text: completion.content,
                tool_calls,
            });
        }
    }
}

/// Execute a tool by name, returning the string the model will see. Unknown
/// tools and tool errors become model-visible messages so the loop can recover.
fn execute_tool(tools: &[Tool], call: &ClientToolCall) -> String {
    let Some(tool) = tools.iter().find(|tool| tool.name == call.name) else {
        debug!(tool = %call.name, "unknown tool requested");
        return format!("Error: unknown tool `{}`", call.name);
    };

    match (tool.execute)(parse_arguments(&call.arguments)) {
        Ok(output) => output,
        Err(err) => {
            debug!(tool = %call.name, error = %err, "tool call failed");
            format!("Error: {err}")
        }
    }
}

/// Decode a tool call's arguments, falling back to the raw string so the tool
/// (or the model) sees something usable.
fn parse_arguments(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()))
}

/// Echo a parsed tool call back to the provider.
fn outbound_call(call: &ClientToolCall) -> OutboundToolCall {
    OutboundToolCall {
        id: call.id.clone(),
        kind: "function".into(),
        function: OutboundFunction {
            name: call.name.clone(),
            arguments: call.arguments.clone(),
        },
    }
}

/// Whether the caller's stop conditions are satisfied.
fn should_stop<T, E>(request: &Request<T, E>, step: usize, names: &[String]) -> bool {
    let Some(stop) = &request.stop_when else {
        return false;
    };

    let state = StepState::new(step, names.to_vec());

    (stop.0)(&state)
}

/// The system prompt: the domain prompt plus the output-schema instruction.
fn system_message<T, E>(request: &Request<T, E>) -> String {
    format!(
        "{}\n\n{}",
        request.system,
        output_instructions(&request.output)
    )
}

/// The instruction that carries the schema to the model in emulated mode.
fn output_instructions<T, E>(output: &Output<T, E>) -> String {
    let schema = serde_json::to_string_pretty(output.schema()).unwrap_or_else(|_| "{}".into());

    format!(
        "FINAL ANSWER: reply with a single JSON value that conforms to the `{}` JSON Schema \
         below. Return only the JSON value — no prose and no markdown code fences.\n\n{schema}",
        output.name()
    )
}

/// The message appended before an emulation retry.
fn retry_message<T, E>(request: &Request<T, E>) -> String {
    request.corrective.clone().unwrap_or_else(|| {
        "Your previous response did not conform to the required JSON Schema. Reply with only a \
         corrected JSON value."
            .to_string()
    })
}

/// The correction message, including the parser's concrete failure detail so
/// the model can fix the actual problem instead of guessing.
fn correction_message<T, E>(request: &Request<T, E>, detail: &str) -> String {
    let message = retry_message(request);

    if detail.is_empty() {
        return message;
    }

    format!("{message}\n\nValidation error: {detail}")
}

/// Format an error and its source chain for the corrective retry message.
fn error_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut parts = vec![error.to_string()];
    let mut source = error.source();

    while let Some(cause) = source {
        let message = cause.to_string();

        if !message.is_empty() && parts.last().is_none_or(|last| last != &message) {
            parts.push(message);
        }

        source = cause.source();
    }

    parts.join(": ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(corrective: Option<&str>) -> Request<Value, serde_json::Error> {
        Request {
            ai: AiConfig {
                base_url: "https://example.com".into(),
                api_key: "k".into(),
                model: "m".into(),
                provider_name: "t".into(),
            },
            system: "domain".into(),
            prompt: "intent".into(),
            tools: Vec::new(),
            output: Output::new(
                "layout",
                serde_json::json!({ "type": "object" }),
                |text: &str| serde_json::from_str(text),
            ),
            stop_when: None,
            max_retries: None,
            max_output_attempts: 1,
            corrective: corrective.map(str::to_string),
        }
    }

    #[test]
    fn the_schema_is_appended_to_the_system_prompt() {
        let request = request(None);
        let message = system_message(&request);

        assert!(message.starts_with("domain"));
        assert!(message.contains("JSON Schema"));
        assert!(message.contains("\"object\""));
    }

    #[test]
    fn the_corrective_message_beats_the_default() {
        let request = request(Some("try again"));

        assert_eq!(retry_message(&request), "try again");
    }

    #[test]
    fn arguments_decode_to_json_with_a_raw_fallback() {
        assert_eq!(parse_arguments(r#"{"a":1}"#), serde_json::json!({ "a": 1 }));
        assert_eq!(parse_arguments("oops"), Value::String("oops".into()));
    }

    #[derive(Debug)]
    struct Detail(&'static str);

    impl std::fmt::Display for Detail {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for Detail {}

    #[derive(Debug)]
    struct Outer(Detail);

    impl std::fmt::Display for Outer {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("outer")
        }
    }

    impl std::error::Error for Outer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    #[test]
    fn error_chain_includes_the_cause_in_the_retry_message() {
        let request = request(Some("try again"));
        let source = Outer(Detail("missing field"));

        assert_eq!(
            correction_message(&request, &error_chain(&source)),
            "try again\n\nValidation error: outer: missing field"
        );
    }

    #[test]
    fn stop_conditions_fire_on_the_tool() {
        let request = Request {
            stop_when: Some(crate::stop::has_tool_call("query_db")),
            ..request(None)
        };

        assert!(!should_stop(&request, 1, &["get_db_schema".into()]));
        assert!(should_stop(&request, 2, &["query_db".into()]));
    }

    #[test]
    fn stop_conditions_are_optional() {
        assert!(!should_stop(&request(None), 1, &["query_db".into()]));
    }

    #[test]
    fn default_retry_and_empty_details_are_handled() {
        let request = request(None);
        let default_message = retry_message(&request);

        assert!(default_message.contains("did not conform"));
        assert_eq!(correction_message(&request, ""), default_message);
        assert_eq!(error_chain(&Detail("alone")), "alone");
    }

    #[test]
    fn outbound_calls_echo_the_provider_shape() {
        let call = ClientToolCall {
            id: "call-1".into(),
            name: "query_db".into(),
            arguments: r#"{"sql":"SELECT 1"}"#.into(),
        };

        let outbound = outbound_call(&call);

        assert_eq!(outbound.id, "call-1");
        assert_eq!(outbound.kind, "function");
        assert_eq!(outbound.function.name, "query_db");
        assert_eq!(outbound.function.arguments, r#"{"sql":"SELECT 1"}"#);
    }

    #[test]
    fn execute_tool_returns_outputs_and_model_visible_errors() {
        let ok_tool = Tool::new("echo", "echo", serde_json::json!({}), |args| {
            Ok(format!("echoed {args}"))
        });
        let error_tool = Tool::new("fail", "fail", serde_json::json!({}), |_| {
            Err("tool exploded".into())
        });

        let tools = vec![ok_tool, error_tool];

        let call = |name: &str, arguments: &str| ClientToolCall {
            id: "id".into(),
            name: name.into(),
            arguments: arguments.into(),
        };

        assert_eq!(
            execute_tool(&tools, &call("echo", r#"{"x":1}"#)),
            r#"echoed {"x":1}"#
        );

        assert_eq!(
            execute_tool(&tools, &call("fail", "{}")),
            "Error: tool exploded"
        );

        assert_eq!(
            execute_tool(&tools, &call("missing", "{}")),
            "Error: unknown tool `missing`"
        );

        assert_eq!(
            execute_tool(&tools, &call("echo", "not-json")),
            r#"echoed "not-json""#
        );
    }
}
