// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The common v1 response envelope: `{"data": ...}` on success and
//! `{"error": {"message", "context"}}` on failure.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{self, IntoResponse};
use cherry_core::auth::AuthorizationError as CoreAuthorizationError;
use cherry_core::{Cursor, Page};
use serde::Serialize;
use serde_json::{Value, json};

use crate::api::v1::auth::ScopeDenied;
use crate::error::Error;

/// An error's optional machine-readable context.
pub type ErrorContext = Value;

/// A versioned API response.
pub enum Response<T>
where
    T: Serialize,
{
    /// `{"data": <T>}` with the given status.
    Success(StatusCode, T),
    /// `{"error": {"message", "context"}}` with the given status.
    Error(StatusCode, ResponseError),
}

impl<T> Response<T>
where
    T: Serialize,
{
    /// An error envelope: a static message plus optional machine-readable
    /// context, rendered with the given status.
    pub fn error(status: StatusCode, message: &str, context: Option<ErrorContext>) -> Self {
        Response::Error(
            status,
            ResponseError {
                message: message.to_string(),
                context,
            },
        )
    }
}

impl<T> IntoResponse for Response<T>
where
    T: Serialize,
{
    fn into_response(self) -> response::Response {
        match self {
            Response::Success(status, data) => {
                (status, Json(json!({ "data": data }))).into_response()
            }
            Response::Error(status, error) => {
                (status, Json(json!({ "error": error }))).into_response()
            }
        }
    }
}

/// A versioned list response: `{"data": [...], "meta": {...}}` on success and
/// `{"error": {...}}` on an expected failure.
pub enum ResponseList<T>
where
    T: Serialize,
{
    /// `{"data": [...], "meta": {"next_cursor": <cursor|null>}}`.
    Success(StatusCode, Vec<T>, ListMeta),
    /// `{"error": {"message", "context"}}` with the given status.
    Error(StatusCode, ResponseError),
}

/// A list's pagination metadata.
#[derive(Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(
    feature = "openapi",
    schema(description = "Pagination metadata for a list response.")
)]
pub struct ListMeta {
    /// The cursor to pass as `after` for the next page, if any.
    pub next_cursor: Option<Cursor>,
}

/// The success envelope's OpenAPI shape: `{"data": ...}`. The handlers render
/// this by hand, so the type exists only to document it.
#[cfg(feature = "openapi")]
#[derive(utoipa::ToSchema)]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[schema(description = "A success response wrapping the resource in a `data` field.")]
pub struct DataResponse<T> {
    /// The resource.
    pub data: T,
}

/// The list envelope's OpenAPI shape: `{"data": [...], "meta": {...}}`.
#[cfg(feature = "openapi")]
#[derive(utoipa::ToSchema)]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[schema(
    description = "A success response wrapping a page of resources in `data` and pagination metadata in `meta`."
)]
pub struct ListResponse<T> {
    /// The page's rows.
    pub data: Vec<T>,
    /// The pagination metadata.
    pub meta: ListMeta,
}

/// The error envelope's OpenAPI shape: `{"error": {...}}`.
#[cfg(feature = "openapi")]
#[derive(utoipa::ToSchema)]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[schema(description = "An error response wrapping an `error` object.")]
pub struct ErrorResponse {
    /// The error body.
    pub error: ErrorBody,
}

/// The error body's OpenAPI shape: a static message plus optional context.
#[cfg(feature = "openapi")]
#[derive(utoipa::ToSchema)]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[schema(description = "The error body: a static message plus optional machine-readable context.")]
pub struct ErrorBody {
    /// The static error message.
    pub message: String,
    /// Optional machine-readable detail (ids, offending values).
    pub context: Option<serde_json::Value>,
}

/// The `{"status": "..."}` body used by deletes and background accepts.
#[cfg(feature = "openapi")]
#[derive(utoipa::ToSchema)]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
#[schema(description = "A status acknowledgement for operations that do not return a resource.")]
pub struct StatusResponse {
    /// The status token (e.g. `deleted`, `accepted`).
    pub status: String,
}

impl<T> ResponseList<T>
where
    T: Serialize,
{
    /// A `200 OK` list response from a keyset [`Page`].
    pub fn page(page: Page<T>) -> Self {
        let (items, next_cursor) = page.into_parts();
        ResponseList::Success(StatusCode::OK, items, ListMeta { next_cursor })
    }

    /// An error envelope: a static message plus optional machine-readable
    /// context, rendered with the given status.
    pub fn error(status: StatusCode, message: &str, context: Option<ErrorContext>) -> Self {
        ResponseList::Error(
            status,
            ResponseError {
                message: message.to_string(),
                context,
            },
        )
    }
}

impl<T> IntoResponse for ResponseList<T>
where
    T: Serialize,
{
    fn into_response(self) -> response::Response {
        match self {
            ResponseList::Success(status, data, meta) => (
                status,
                Json(json!({
                    "data": data,
                    "meta": { "next_cursor": meta.next_cursor },
                })),
            ),

            ResponseList::Error(status, error) => (status, Json(json!({ "error": error }))),
        }
        .into_response()
    }
}

/// The error body: a message plus optional machine-readable context.
#[derive(Serialize)]
pub struct ResponseError {
    /// The static error message.
    pub message: String,
    /// Optional machine-readable context.
    pub context: Option<ErrorContext>,
}

/// Render an error envelope with the given status.
pub fn error_response(status: StatusCode, error: ResponseError) -> response::Response {
    (status, Json(json!({ "error": error }))).into_response()
}

/// A handler's error channel: unexpected errors (see [`crate::error`]) are
/// logged and rendered as a generic 500 envelope. The one core authorization
/// error carrying an expected denial is rendered as the `403` scope envelope.
pub enum HandlerError {
    /// An internal error, rendered as a generic 500 unless it wraps a core
    /// authorization denial.
    Unexpected(Error),
}

impl IntoResponse for HandlerError {
    fn into_response(self) -> response::Response {
        let Self::Unexpected(error) = self;

        if let Some(CoreAuthorizationError::Denied(denied)) =
            error.downcast_ref::<CoreAuthorizationError>()
        {
            return ScopeDenied::from(denied.clone()).into_response();
        }

        tracing::error!("{:#}", error);

        error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            ResponseError {
                message: "An unexpected error occurred.".to_string(),
                context: None,
            },
        )
    }
}

impl<E> From<E> for HandlerError
where
    E: Into<Error>,
{
    fn from(err: E) -> Self {
        Self::Unexpected(err.into())
    }
}

/// A handler result: a versioned response, or an unexpected error (→ 500).
pub type HandlerResult<T> = Result<Response<T>, HandlerError>;

/// A list handler result: a versioned list response, or an unexpected error
/// (→ 500).
pub type HandlerListResult<T> = Result<ResponseList<T>, HandlerError>;

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn handler_error_renders_a_generic_500() {
        let error: HandlerError = anyhow::anyhow!("boom").into();

        assert_eq!(
            error.into_response().status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[tokio::test]
    async fn handler_error_renders_a_core_authorization_denial_as_403() {
        use cherry_core::OrgId;
        use cherry_core::auth::{AccessDenied, Scope};

        let org_id = OrgId::new();
        let denied = CoreAuthorizationError::Denied(AccessDenied {
            org_id,
            required_scopes: vec![Scope::AppsRead, Scope::ViewsRead],
            current_scopes: vec![Scope::AppsRead],
        });

        let error: HandlerError = denied.into();
        let response = error.into_response();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();

        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(body["error"]["context"]["org_id"], json!(org_id));

        assert_eq!(
            body["error"]["context"]["required_scopes"],
            json!([Scope::AppsRead, Scope::ViewsRead])
        );
    }

    #[test]
    fn a_list_error_renders_its_status() {
        let response = ResponseList::<u8>::error(
            StatusCode::NOT_FOUND,
            "app not found",
            Some(json!({ "app_id": "x" })),
        )
        .into_response();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
