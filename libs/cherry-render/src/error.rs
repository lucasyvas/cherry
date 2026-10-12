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
    /// The model's response did not satisfy the app's components catalogue
    /// (the underlying SDUI error is carried as the source, not interpolated).
    #[error("the tree did not satisfy the components catalogue")]
    Sdui(#[from] cherry_sdui::Error),
    /// JSON (de)serialization failed.
    #[error(transparent)]
    Serde(#[from] serde_json::Error),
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
    fn sdui_failures_convert_and_display() {
        let error = Error::from(cherry_sdui::Error::UnknownComponents {
            components: "ghost".into(),
        });

        assert!(matches!(error, Error::Sdui(_)));
        assert_eq!(
            error.to_string(),
            "the tree did not satisfy the components catalogue"
        );
    }
}
