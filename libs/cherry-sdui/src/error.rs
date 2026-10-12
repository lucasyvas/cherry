// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Errors from parsing a catalogue or a tree against one.
//!
//! Every variant carries the offending data as fields and keeps the message
//! static — the machine-readable detail is for the catalogue author (or the
//! model's corrective retry), never interpolated into a user-facing string.

pub use thiserror::Error;

use crate::scalar::Scalar;

/// A failure parsing a catalogue definition or a tree against a catalogue.
#[derive(Debug, Error)]
pub enum Error {
    /// The catalogue JSON does not match the catalogue shape (a malformed
    /// definition, a bad type tag, a malformed enum, ...).
    #[error("the components catalogue is invalid")]
    InvalidCatalogue {
        /// What was wrong with the catalogue.
        detail: String,
    },

    /// The catalogue declares a `schemaVersion` this crate does not support.
    #[error("unsupported catalogue schema version")]
    UnsupportedSchemaVersion {
        /// The version string the catalogue declared.
        found: String,
    },

    /// A components slug is empty or contains characters outside the allowed
    /// set (`A-Z`, `a-z`, `0-9`, `_`, `-`), or exceeds 64 characters.
    #[error("invalid components name")]
    InvalidSlug {
        /// The offending slug.
        slug: String,
    },

    /// A node referenced a components that is not in the catalogue.
    #[error("unknown components")]
    UnknownComponents {
        /// The unknown slug.
        components: String,
    },

    /// A node omitted a prop the definition marks `required`.
    #[error("missing required property")]
    MissingProp {
        /// The path to the missing property.
        path: String,
    },

    /// A node (or nested object) carried a prop the definition does not
    /// declare.
    #[error("unknown property")]
    UnknownProp {
        /// The path to the unknown property.
        path: String,
    },

    /// A component's `param` prop named a view query parameter the component
    /// does not declare in `params`.
    #[error("unknown query parameter")]
    UnknownParam {
        /// The path to the offending prop.
        path: String,
        /// The undeclared parameter name.
        param: String,
    },

    /// A value did not match the property's declared type.
    #[error("property type mismatch")]
    TypeMismatch {
        /// The path to the offending value.
        path: String,
        /// The expected type (a JSON type name).
        expected: String,
        /// The found type (a JSON type name).
        found: String,
    },

    /// A value was not one of the property's declared enum values.
    #[error("property value is not an allowed enum variant")]
    EnumMismatch {
        /// The path to the offending value.
        path: String,
        /// The allowed values.
        allowed: Vec<Scalar>,
        /// The value that was found.
        found: Scalar,
    },

    /// A node carried a `bind` that is not allowed in its position (a store
    /// cannot bind to itself).
    #[error("invalid binding")]
    InvalidBind {
        /// The path to the offending binding.
        path: String,
    },

    /// A `bind` referenced a store key no enclosing store declares.
    #[error("unknown store key")]
    UnknownStoreKey {
        /// The path to the offending binding.
        path: String,
        /// The undeclared key.
        key: String,
    },
}

impl Error {
    /// A human-readable description of the specific failure, including the
    /// offending path or value. Unlike [`std::fmt::Display`] (the static
    /// message), this is safe to use for diagnostics and API `context`.
    pub fn detail(&self) -> String {
        match self {
            Error::InvalidCatalogue { detail } => detail.clone(),

            Error::UnsupportedSchemaVersion { found } => {
                format!("unsupported catalogue schema version `{found}`")
            }

            Error::InvalidSlug { slug } => format!("invalid components name `{slug}`"),

            Error::UnknownComponents { components } => format!("unknown components `{components}`"),

            Error::MissingProp { path } => format!("missing required property `{path}`"),

            Error::UnknownProp { path } => format!("unknown property `{path}`"),

            Error::UnknownParam { path, param } => {
                format!("`{path}` references undeclared query parameter `{param}`")
            }

            Error::TypeMismatch {
                path,
                expected,
                found,
            } => format!("`{path}` expected {expected}, found {found}"),

            Error::EnumMismatch { path, .. } => format!("`{path}` is not an allowed enum value"),

            Error::InvalidBind { path } => format!("`{path}` is not a valid binding"),

            Error::UnknownStoreKey { path, key } => {
                format!("`{path}` references undeclared store key `{key}`")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_reports_the_offending_data() {
        let cases = vec![
            (
                Error::InvalidCatalogue {
                    detail: "unknown type tag".into(),
                },
                "unknown type tag",
            ),
            (
                Error::UnsupportedSchemaVersion { found: "9".into() },
                "unsupported catalogue schema version `9`",
            ),
            (
                Error::InvalidSlug {
                    slug: "Bad Slug".into(),
                },
                "invalid components name `Bad Slug`",
            ),
            (
                Error::UnknownComponents {
                    components: "ghost".into(),
                },
                "unknown components `ghost`",
            ),
            (
                Error::MissingProp {
                    path: "node.text".into(),
                },
                "missing required property `node.text`",
            ),
            (
                Error::UnknownProp {
                    path: "node.extra".into(),
                },
                "unknown property `node.extra`",
            ),
            (
                Error::UnknownParam {
                    path: "node.param".into(),
                    param: "q".into(),
                },
                "`node.param` references undeclared query parameter `q`",
            ),
            (
                Error::TypeMismatch {
                    path: "node.text".into(),
                    expected: "string".into(),
                    found: "number".into(),
                },
                "`node.text` expected string, found number",
            ),
            (
                Error::EnumMismatch {
                    path: "node.size".into(),
                    allowed: vec![Scalar::String("sm".into())],
                    found: Scalar::String("xl".into()),
                },
                "`node.size` is not an allowed enum value",
            ),
            (
                Error::InvalidBind {
                    path: "node.bind".into(),
                },
                "`node.bind` is not a valid binding",
            ),
            (
                Error::UnknownStoreKey {
                    path: "node.bind".into(),
                    key: "query".into(),
                },
                "`node.bind` references undeclared store key `query`",
            ),
        ];

        for (error, expected) in cases {
            assert_eq!(error.detail(), expected);
        }
    }

    #[test]
    fn display_is_the_static_message() {
        let error = Error::UnknownComponents {
            components: "ghost".into(),
        };

        assert_eq!(error.to_string(), "unknown components");
    }
}
