// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Errors from parsing an A2UI catalog or validating a surface against one.

pub use thiserror::Error;

/// A failure parsing a catalog or validating a surface.
#[derive(Debug, Error)]
pub enum Error {
    /// The catalog JSON does not conform to A2UI v1.0's catalog schema or
    /// Cherry's extension rules.
    #[error("invalid A2UI catalog: {detail}")]
    InvalidCatalog {
        /// What was wrong with the catalog.
        detail: String,
    },

    /// The catalog declares a protocol version other than `1.0`.
    #[error("unsupported A2UI protocol version `{found}`")]
    UnsupportedProtocol {
        /// The version string the catalog declared.
        found: String,
    },

    /// A generated or stored surface failed A2UI/Cherry validation.
    #[error("invalid A2UI surface: {detail}")]
    InvalidSurface {
        /// What was wrong with the surface.
        detail: String,
    },

    /// A component referenced a type the catalog does not define.
    #[error("unknown A2UI component `{component}`")]
    UnknownComponent {
        /// The unknown component name.
        component: String,
    },

    /// A filter referenced a query parameter the catalog does not declare.
    #[error("unknown query parameter `{param}`")]
    UnknownParam {
        /// The undeclared parameter name.
        param: String,
    },

    /// A declared query parameter was not referenced by the stored query.
    #[error("query parameter `{param}` is not referenced by the query")]
    UnboundParam {
        /// The unbound parameter name.
        param: String,
    },

    /// A request supplied a value that does not parse as its declared type.
    #[error("invalid value for query parameter `{param}`: {detail}")]
    InvalidParamValue {
        /// The parameter name.
        param: String,
        /// The underlying parse failure.
        detail: String,
    },

    /// A JSON value could not be serialized or deserialized.
    #[error("invalid JSON")]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// The specific failure, including the offending value or path. Useful for
    /// diagnostics and corrective model retries.
    pub fn detail(&self) -> String {
        match self {
            Self::InvalidCatalog { detail } => detail.clone(),

            Self::UnsupportedProtocol { found } => {
                format!("unsupported A2UI protocol version `{found}`")
            }

            Self::InvalidSurface { detail } => detail.clone(),

            Self::UnknownComponent { component } => {
                format!("unknown A2UI component `{component}`")
            }

            Self::UnknownParam { param } => format!("unknown query parameter `{param}`"),

            Self::UnboundParam { param } => {
                format!("query parameter `{param}` is not referenced by the query")
            }

            Self::InvalidParamValue { param, detail } => {
                format!("invalid value for query parameter `{param}`: {detail}")
            }

            Self::Json(err) => err.to_string(),
        }
    }
}
