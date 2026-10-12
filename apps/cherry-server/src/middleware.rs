// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Request logging: one top-level `TraceLayer` over the whole app.
//!
//! The layer opens an `http` span carrying only the method, path, and request
//! id — never the query string, bodies, or headers — so every log a handler
//! emits is correlated to its request, and reports each outcome: `info` for
//! 2xx/3xx, `debug` for client errors, `error` for 5xx and inner-service
//! failures. A request id is honored from `x-request-id` when present and a
//! uuid v7 is generated otherwise; it is propagated onto the response.

use axum::Router;
use axum::http::header::HeaderName;
use std::time::Duration;
use tower::ServiceBuilder;
use tower_http::classify::ServerErrorsFailureClass;

use tower_http::request_id::{
    MakeRequestId, PropagateRequestIdLayer, RequestId, SetRequestIdLayer,
};

use tower_http::trace::TraceLayer;
use tracing::{Span, debug, error, info};
use uuid::Uuid;

/// The header carrying the request id.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Generates a uuid v7 request id when the client did not send one.
#[derive(Clone, Default)]
struct MakeRequestV7;

impl MakeRequestId for MakeRequestV7 {
    fn make_request_id<B>(&mut self, _request: &axum::http::Request<B>) -> Option<RequestId> {
        Uuid::now_v7().to_string().parse().ok().map(RequestId::new)
    }
}

/// Wrap `router` so every request is logged at its boundary.
pub fn trace(router: Router) -> Router {
    let layers = ServiceBuilder::new()
        // Set the id before `TraceLayer` builds the span; an inbound value wins.
        .layer(SetRequestIdLayer::new(
            HeaderName::from_static(REQUEST_ID_HEADER),
            MakeRequestV7,
        ))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &axum::http::Request<_>| {
                    let request_id = request
                        .headers()
                        .get(REQUEST_ID_HEADER)
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or_default();

                    tracing::info_span!(
                        "http",
                        method = %request.method(),
                        path = %request.uri().path(),
                        request_id = %request_id,
                    )
                })
                .on_request(|_request: &axum::http::Request<_>, _span: &Span| {
                    info!("request started");
                })
                .on_response(
                    |response: &axum::http::Response<_>, duration: Duration, _span: &Span| {
                        let status = response.status().as_u16();

                        if response.status().is_client_error() {
                            debug!(status, duration = ?duration, "request rejected");
                        } else {
                            info!(status, duration = ?duration, "request completed");
                        }
                    },
                )
                .on_failure(
                    |failure: ServerErrorsFailureClass, duration: Duration, _span: &Span| {
                        match failure {
                            ServerErrorsFailureClass::StatusCode(status) => {
                                error!(
                                    status = status.as_u16(),
                                    duration = ?duration,
                                    "request failed"
                                );
                            }

                            ServerErrorsFailureClass::Error(error) => {
                                error!(error = %error, duration = ?duration, "request failed");
                            }
                        }
                    },
                )
                .on_eos(()),
        )
        // Echo the id onto the response so callers can quote it.
        .layer(PropagateRequestIdLayer::new(HeaderName::from_static(
            REQUEST_ID_HEADER,
        )))
        .into_inner();

    router.layer(layers)
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use tower::ServiceExt;

    #[tokio::test]
    async fn logs_a_server_error_and_propagates_the_request_id() {
        let app = trace(
            Router::new().route("/boom", get(|| async { StatusCode::INTERNAL_SERVER_ERROR })),
        );

        let response = app
            .oneshot(Request::builder().uri("/boom").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(response.headers().contains_key(REQUEST_ID_HEADER));
    }
}
