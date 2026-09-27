// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Request extractors: the `OrgId` org-header extractor and the
//! `ValidJson`/`ValidPath`/`ValidQuery` wrappers that funnel deserialization
//! failures into one 400 envelope.

use axum::extract::FromRequest;
use axum::extract::FromRequestParts;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Json, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{self, IntoResponse, Response};
use serde::de::DeserializeOwned;
use thiserror::Error;

use crate::api::v1::responses::{ResponseError, error_response};

/// The header carrying the org id.
const ORG_HEADER: &str = "x-organization-id";

/// The required org header, described for the OpenAPI spec. A schema-only type:
/// the real extraction is [`OrgId`].
#[cfg(feature = "openapi")]
#[derive(utoipa::IntoParams)]
#[into_params(parameter_in = Header)]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
pub struct OrgHeaderParam {
    /// The organization id (UUID).
    #[param(rename = "x-organization-id")]
    pub organization_id: String,
}

/// The list query parameters (`limit`/`after`), described for the OpenAPI spec.
/// A schema-only type: the real extraction is `ValidQuery<cherry_core::Pagination<_>>`.
#[cfg(feature = "openapi")]
#[derive(utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
#[allow(dead_code, reason = "OpenAPI schema type; never instantiated")]
pub struct PaginationParams {
    /// The maximum number of rows to return.
    #[param(required = false, default = 25, minimum = 1, maximum = 100)]
    pub limit: u8,
    /// An opaque cursor: pass the previous response's `meta.next_cursor` back
    /// unchanged to fetch the next page.
    #[param(required = false)]
    pub after: Option<String>,
}

/// The org from the `x-organization-id` header (v7; 400 on missing/malformed).
pub struct OrgId(pub cherry_core::OrgId);

impl<S> FromRequestParts<S> for OrgId
where
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let org = parts
            .headers
            .get(ORG_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| cherry_core::OrgId::try_from(value).ok())
            .ok_or_else(|| {
                error_response(
                    StatusCode::BAD_REQUEST,
                    ResponseError {
                        message: "x-organization-id is missing or not a uuid v7".to_string(),
                        context: None,
                    },
                )
            })?;

        Ok(Self(org))
    }
}

/// A deserialized JSON body, with every parse failure rendered as the 400
/// envelope by [`ExtractionError`].
pub struct ValidJson<T>(pub T);

impl<T, S> FromRequest<S> for ValidJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
{
    type Rejection = ExtractionError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(value) = Json::<T>::from_request(req, state).await?;
        Ok(ValidJson(value))
    }
}

/// Deserialized path parameters, with every parse failure rendered as the
/// 400 envelope by [`ExtractionError`].
pub struct ValidPath<T>(pub T);

impl<T, S> FromRequestParts<S> for ValidPath<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
    Path<T>: FromRequestParts<S, Rejection = PathRejection>,
{
    type Rejection = ExtractionError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Path(value) = Path::<T>::from_request_parts(parts, state).await?;
        Ok(ValidPath(value))
    }
}

/// Deserialized query parameters, with every parse failure rendered as the
/// 400 envelope by [`ExtractionError`].
pub struct ValidQuery<T>(pub T);

impl<T, S> FromRequestParts<S> for ValidQuery<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
    Query<T>: FromRequestParts<S, Rejection = QueryRejection>,
{
    type Rejection = ExtractionError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(value) = Query::<T>::from_request_parts(parts, state).await?;
        Ok(ValidQuery(value))
    }
}

/// A `Valid*` extraction failure: a malformed, missing, or type-invalid
/// body/path/query value, rendered uniformly as a 400 envelope.
#[derive(Debug, Error)]
pub enum ExtractionError {
    /// The JSON body was malformed or failed to deserialize.
    #[error(transparent)]
    Json(#[from] JsonRejection),
    /// The path parameters failed to deserialize.
    #[error(transparent)]
    Path(#[from] PathRejection),
    /// The query parameters failed to deserialize.
    #[error(transparent)]
    Query(#[from] QueryRejection),
}

impl IntoResponse for ExtractionError {
    fn into_response(self) -> response::Response {
        tracing::debug!("{self}");

        error_response(
            StatusCode::BAD_REQUEST,
            ResponseError {
                message: "Invalid, missing, or malformed parameters.".to_string(),
                context: None,
            },
        )
    }
}
