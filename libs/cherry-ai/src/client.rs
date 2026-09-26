// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! A minimal OpenAI-compatible chat-completions client.
//!
//! cherry-ai speaks HTTP directly because the agent loop needs control that a
//! generic SDK hides. The one field outside the OpenAI shape is DeepSeek's
//! `thinking: {"type": "disabled"}`, sent on every request to every provider:
//! a bet that DeepSeek would otherwise reason and that other endpoints ignore
//! an unknown field. We never parse `reasoning_content`, so a provider that
//! ignores the flag leaves the tool loop malformed, with no fallback. Sending
//! it unconditionally is the deliberate trade for not sniffing the base URL.
//!
//! Only the shapes the facade needs are modelled; unknown response fields are
//! ignored, and the transport retries transient failures.

use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use tracing::debug;

use crate::config::AiConfig;
use crate::tool::Tool;

/// Transport retries used when the caller leaves
/// [`crate::Request::max_retries`] unset.
pub(crate) const DEFAULT_RETRIES: u32 = 2;

/// Base backoff between transport retries, doubled per attempt.
const RETRY_BACKOFF: Duration = Duration::from_millis(250);

/// The most a backoff may double.
const MAX_BACKOFF_SHIFT: u32 = 5;

/// A message in the OpenAI chat-completions shape.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub(crate) enum ChatMessage {
    /// A system instruction.
    System { content: String },
    /// A user turn.
    User { content: String },
    /// An assistant turn, optionally requesting tool calls.
    Assistant {
        #[serde(skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_calls: Option<Vec<OutboundToolCall>>,
    },
    /// The result of a tool call, keyed back to the request.
    Tool {
        tool_call_id: String,
        content: String,
    },
}

/// A tool call echoed back to the provider on the assistant turn.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct OutboundToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: OutboundFunction,
}

/// The function name and arguments of an outbound tool call.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct OutboundFunction {
    pub name: String,
    pub arguments: String,
}

/// A tool call parsed from a provider response.
#[derive(Debug, Clone)]
pub(crate) struct ClientToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// One model completion: its text and any requested tool calls.
#[derive(Debug, Clone)]
pub(crate) struct Completion {
    pub content: String,
    pub tool_calls: Vec<ClientToolCall>,
}

/// An OpenAI-compatible chat-completions client bound to one provider.
pub(crate) struct Client {
    http: reqwest::Client,
    ai: AiConfig,
}

impl Client {
    /// Build a client for the given provider configuration.
    pub(crate) fn new(ai: AiConfig) -> Self {
        Self {
            http: reqwest::Client::new(),
            ai,
        }
    }

    /// Run one completion request, retrying transient transport failures.
    ///
    /// # Errors
    ///
    /// Returns the provider's error message when the request fails, the
    /// response is malformed, or the retry budget is exhausted.
    pub(crate) async fn complete(
        &self,
        messages: &[ChatMessage],
        tools: &[Tool],
        max_retries: u32,
    ) -> Result<Completion, String> {
        let attempts = max_retries.saturating_add(1);
        let mut last = String::new();

        for attempt in 0..attempts {
            debug!(
                attempt,
                model = %self.ai.model,
                messages = messages.len(),
                tools = tools.len(),
                "provider request"
            );

            match self.send_once(messages, tools).await {
                Ok(completion) => {
                    debug!(
                        chars = completion.content.len(),
                        tool_calls = completion.tool_calls.len(),
                        "provider response"
                    );

                    return Ok(completion);
                }

                Err(err) if err.retryable && attempt + 1 < attempts => {
                    debug!(
                        attempt,
                        attempts,
                        error = %err.message,
                        "provider request failed; retrying"
                    );

                    last = err.message;
                    let shift = attempt.min(MAX_BACKOFF_SHIFT);
                    tokio::time::sleep(RETRY_BACKOFF * (1u32 << shift)).await;
                }

                Err(err) => return Err(err.message),
            }
        }

        Err(last)
    }

    /// Send a single request, mapping failures to a retryable/fatal error.
    async fn send_once(
        &self,
        messages: &[ChatMessage],
        tools: &[Tool],
    ) -> Result<Completion, SendError> {
        let body = ChatRequest {
            model: &self.ai.model,
            messages,
            tools: tool_definitions(tools),
            tool_choice: (!tools.is_empty()).then_some("auto"),
            thinking: Some(Thinking { kind: "disabled" }),
        };

        let url = format!(
            "{}/chat/completions",
            self.ai.base_url.trim_end_matches('/')
        );

        let response = self
            .http
            .post(&url)
            .bearer_auth(self.ai.api_key.expose_secret())
            .json(&body)
            .send()
            .await
            .map_err(|err| SendError::retryable(format!("request failed: {err}")))?;

        let status = response.status();

        debug!(status = status.as_u16(), "provider http status");

        let text = response
            .text()
            .await
            .map_err(|err| SendError::retryable(format!("reading the response failed: {err}")))?;

        if !status.is_success() {
            let message = serde_json::from_str::<ErrorEnvelope>(&text)
                .map(|envelope| envelope.error.message)
                .unwrap_or(text);

            return Err(SendError {
                retryable: is_transient(status),
                message: format!("provider returned {status}: {message}"),
            });
        }

        let parsed: ChatResponse = serde_json::from_str(&text)
            .map_err(|err| SendError::fatal(format!("invalid provider response: {err}")))?;

        if let Some(error) = parsed.error {
            return Err(SendError::fatal(error.message));
        }

        let choice = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| SendError::fatal("provider returned no choices".into()))?;

        Ok(Completion {
            content: choice.message.content.unwrap_or_default(),
            tool_calls: choice
                .message
                .tool_calls
                .unwrap_or_default()
                .into_iter()
                .map(|call| ClientToolCall {
                    id: call.id,
                    name: call.function.name,
                    arguments: call.function.arguments,
                })
                .collect(),
        })
    }
}

/// Map tools into the provider's function-calling shape. An empty list omits
/// the field entirely, so providers never receive an empty tool array.
fn tool_definitions(tools: &[Tool]) -> Option<Vec<ToolDefinition<'_>>> {
    if tools.is_empty() {
        return None;
    }

    Some(
        tools
            .iter()
            .map(|tool| ToolDefinition {
                kind: "function",
                function: FunctionDefinition {
                    name: &tool.name,
                    description: &tool.description,
                    parameters: &tool.input_schema,
                },
            })
            .collect(),
    )
}

/// Whether an HTTP status is worth retrying.
fn is_transient(status: reqwest::StatusCode) -> bool {
    status.is_server_error()
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status == reqwest::StatusCode::REQUEST_TIMEOUT
}

/// An outbound request body.
#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<ToolDefinition<'a>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<Thinking>,
}

/// A tool in the provider's function-calling shape.
#[derive(Debug, Serialize)]
struct ToolDefinition<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    function: FunctionDefinition<'a>,
}

/// A tool's name, description, and JSON Schema parameters.
#[derive(Debug, Serialize)]
struct FunctionDefinition<'a> {
    name: &'a str,
    description: &'a str,
    parameters: &'a Value,
}

/// DeepSeek's reasoning switch.
#[derive(Debug, Serialize)]
struct Thinking {
    #[serde(rename = "type")]
    kind: &'static str,
}

/// A provider response body.
#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    choices: Vec<Choice>,
    #[serde(default)]
    error: Option<ApiError>,
}

/// One completion choice.
#[derive(Debug, Deserialize)]
struct Choice {
    message: ResponseMessage,
}

/// The assistant message inside a choice.
#[derive(Debug, Deserialize)]
struct ResponseMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ResponseToolCall>>,
}

/// A tool call in a provider response.
#[derive(Debug, Deserialize)]
struct ResponseToolCall {
    id: String,
    function: ResponseFunction,
}

/// A function name and its JSON-encoded arguments.
#[derive(Debug, Deserialize)]
struct ResponseFunction {
    name: String,
    #[serde(default)]
    arguments: String,
}

/// A provider error payload.
#[derive(Debug, Deserialize)]
struct ApiError {
    message: String,
}

/// The `{"error": {...}}` envelope non-2xx responses use.
#[derive(Debug, Deserialize)]
struct ErrorEnvelope {
    error: ApiError,
}

/// A transport failure, annotated with whether it is worth retrying.
struct SendError {
    retryable: bool,
    message: String,
}

impl SendError {
    /// A failure worth retrying (network, 5xx, 429, timeout).
    fn retryable(message: String) -> Self {
        Self {
            retryable: true,
            message,
        }
    }

    /// A failure a retry cannot fix (malformed request or response).
    fn fatal(message: String) -> Self {
        Self {
            retryable: false,
            message,
        }
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn a_request_without_tools_omits_the_tool_fields() {
        let messages: [ChatMessage; 0] = [];
        let body = ChatRequest {
            model: "m",
            messages: &messages,
            tools: None,
            tool_choice: None,
            thinking: Some(Thinking { kind: "disabled" }),
        };

        let json = serde_json::to_value(&body).unwrap();
        assert!(json.get("tools").is_none());
        assert!(json.get("tool_choice").is_none());
        assert_eq!(json["thinking"]["type"], "disabled");
    }

    #[test]
    fn a_response_with_tool_calls_parses() {
        let raw = r#"{"choices":[{"message":{"content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"echo","arguments":"{\"a\":1}"}}]}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        let choice = parsed.choices.into_iter().next().unwrap();

        let call = choice
            .message
            .tool_calls
            .unwrap()
            .into_iter()
            .next()
            .unwrap();

        assert_eq!(call.id, "call_1");
        assert_eq!(call.function.name, "echo");
        assert_eq!(call.function.arguments, r#"{"a":1}"#);
    }

    #[test]
    fn a_response_without_content_defaults_to_empty() {
        let raw = r#"{"choices":[{"message":{}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();

        assert_eq!(parsed.choices[0].message.content, None);
        assert!(parsed.choices[0].message.tool_calls.is_none());
    }
}
