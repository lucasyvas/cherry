// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Crate-wide extractors: today, the request id the middleware sets on every
//! request (see [`crate::middleware`]).

use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::request::Parts;

use crate::middleware::REQUEST_ID_HEADER;

/// The request id, from the `x-request-id` header the middleware sets.
///
/// The middleware sets the header on every request, so a missing one is an
/// internal wiring bug — a bare 500, outside any versioned envelope.
pub struct RequestId(pub String);

impl<S> FromRequestParts<S> for RequestId
where
    S: Send + Sync,
{
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .headers
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(|value| Self(value.to_string()))
            .ok_or(StatusCode::INTERNAL_SERVER_ERROR)
    }
}
