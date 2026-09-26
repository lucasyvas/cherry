// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! AI provider configuration. Any OpenAI-compatible chat-completions
//! endpoint works.

use secrecy::SecretString;

/// Configuration for the AI provider.
#[derive(Debug, Clone)]
pub struct AiConfig {
    /// OpenAI-compatible base URL, e.g. `https://api.deepseek.com`.
    pub base_url: String,
    /// API key for the endpoint (wrapped until the provider call).
    pub api_key: SecretString,
    /// Model identifier as served by the endpoint.
    pub model: String,
    /// Provider label for observability.
    pub provider_name: String,
}
