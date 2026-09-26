// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! # cherry-ai
//!
//! A tiny, provider-agnostic facade over any OpenAI-compatible
//! chat-completions endpoint. Callers describe *what* they want — a system
//! prompt, a prompt, tools, stop conditions, and an [`Output`] shape — and
//! cherry-ai drives the agent loop and hands back a typed value.
//!
//! ## Structured output
//!
//! [`Output`] pairs a JSON Schema with a parser. The schema is sent to the
//! model as an instruction, the answer is parsed, and the model is re-asked
//! until it validates (or the attempt budget is exhausted). This works on any
//! OpenAI-compatible endpoint — the lowest common denominator — rather than
//! relying on provider-specific native structured output.
//!
//! ## Retries
//!
//! Two independent budgets exist, mirroring the Vercel AI SDK:
//!
//! - [`Request::max_retries`] retries *transient provider failures* (rate
//!   limits, 5xx, timeouts) over the same request.
//! - [`Request::max_output_attempts`] bounds the structured-output loop: how
//!   many times the model may be re-asked when its answer does not validate.
//!
//! ## Provider quirks
//!
//! The transport is a small OpenAI-compatible client, so provider differences
//! are absorbed here rather than leaking to callers. The one quirk we handle is
//! DeepSeek's reasoning switch: every request sends
//! `thinking: {"type": "disabled"}`. The field is provider-specific and sent
//! unconditionally, assuming other endpoints ignore it; the `reasoning_content`
//! half is not parsed, so a provider that ignores the flag breaks the loop.
//! Hardcoded, no config knob.

mod client;
mod config;
mod error;
mod generate;
mod output;
mod stop;
mod tool;

pub use config::AiConfig;
pub use error::Error;
pub use generate::{GenerateResult, Request, ToolCall, generate};
pub use output::Output;
pub use stop::{StepState, StopWhen, has_tool_call, step_count_is};
pub use tool::{Tool, ToolExecute};
