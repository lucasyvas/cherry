// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Library error type.

use thiserror::Error;

/// Errors produced by the library.
#[derive(Debug, Error)]
pub enum Error {
    /// The AI layer failed (provider or transport).
    #[error("ai error: {0}")]
    Ai(String),
    /// A tool implementation returned an error.
    #[error("tool error: {0}")]
    Tool(String),
    /// The generated view query could not be executed or returned invalid data.
    #[error("the view query is invalid: {0}")]
    Query(String),
    /// The model's response did not satisfy the app's A2UI catalog (the
    /// underlying error is carried as the source, not interpolated).
    #[error("the surface did not satisfy the components catalog")]
    A2ui(#[from] cherry_a2ui::Error),
    /// The model's final answer was not a raw JSON value (for example, it was
    /// wrapped in a markdown code fence or contained surrounding prose).
    #[error(
        "the response was not valid JSON (return only the raw JSON value, with no markdown fences or prose): {0}"
    )]
    InvalidJson(#[source] serde_json::Error),
    /// JSON (de)serialization failed.
    #[error(transparent)]
    Serde(#[from] serde_json::Error),
    /// The model finished without returning any text.
    #[error("the model returned an empty response")]
    EmptyResponse,
    /// A layout filtered by a query parameter the catalogue does not declare.
    #[error("the layout filters by an undeclared query parameter")]
    UnknownParam {
        /// The undeclared parameter name.
        param: String,
    },
    /// The winning query did not reference a parameter the layout filters by,
    /// so a request value would be silently ignored.
    #[error("the layout filters by a query parameter the query does not bind")]
    UnboundParam {
        /// The unbound parameter name.
        param: String,
    },
    /// A request supplied a query parameter the stored query does not bind, so
    /// the value would be silently ignored.
    #[error("the request used a query parameter the query does not bind")]
    UnusedParam {
        /// The unreferenced parameter name.
        param: String,
    },
    /// A generated data binding does not resolve in the query result.
    #[error("the layout binds to missing query data: {detail}")]
    InvalidBinding {
        /// The missing paths and available keys.
        detail: String,
    },
}

impl From<cherry_ai::Error<Error>> for Error {
    fn from(err: cherry_ai::Error<Error>) -> Self {
        match err {
            // The output parser already produced a library error; keep it
            // typed rather than flattening it into a string.
            cherry_ai::Error::NoOutput { source, .. } => source,
            cherry_ai::Error::Provider(err) => Error::Ai(err),
            cherry_ai::Error::Tool(message) => Error::Tool(message),
        }
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::Error;
    use cherry_ai::Error as AiError;

    #[test]
    fn a_parser_failure_keeps_its_typed_error() {
        let ai: AiError<Error> = AiError::NoOutput {
            attempts: 3,
            source: Error::UnknownParam { param: "q".into() },
        };

        assert!(matches!(
            Error::from(ai),
            Error::UnknownParam { param } if param == "q"
        ));
    }

    #[test]
    fn provider_and_tool_failures_map_to_their_variants() {
        assert!(matches!(
            Error::from(AiError::<Error>::Provider("boom".into())),
            Error::Ai(message) if message == "boom"
        ));
        assert!(matches!(
            Error::from(AiError::<Error>::Tool("nope".into())),
            Error::Tool(message) if message == "nope"
        ));
    }

    #[test]
    fn a2ui_failures_convert_and_display() {
        let error = Error::from(cherry_a2ui::Error::UnsupportedProtocol {
            found: "0.8".into(),
        });

        assert!(matches!(error, Error::A2ui(_)));

        assert_eq!(
            error.to_string(),
            "the surface did not satisfy the components catalog"
        );
    }

    #[test]
    fn every_variant_has_a_message() {
        let cases = [
            Error::Ai("provider".into()),
            Error::Tool("tool".into()),
            Error::Query("query".into()),
            Error::A2ui(cherry_a2ui::Error::UnknownComponent {
                component: "card".into(),
            }),
            Error::InvalidJson(serde_json::from_str::<serde_json::Value>("{").unwrap_err()),
            Error::Serde(serde_json::from_str::<serde_json::Value>("{").unwrap_err()),
            Error::EmptyResponse,
            Error::UnknownParam { param: "q".into() },
            Error::UnboundParam { param: "q".into() },
            Error::UnusedParam { param: "q".into() },
            Error::InvalidBinding {
                detail: "missing".into(),
            },
        ];

        for case in &cases {
            assert!(!case.to_string().is_empty());
        }

        assert_eq!(cases[0].to_string(), "ai error: provider");
        assert_eq!(cases[1].to_string(), "tool error: tool");
        assert_eq!(cases[2].to_string(), "the view query is invalid: query");
        assert!(cases[4].to_string().contains("not valid JSON"));
        assert_eq!(cases[6].to_string(), "the model returned an empty response");
    }
}
