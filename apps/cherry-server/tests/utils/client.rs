// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! A `reqwest`-shaped client over the real router. [`Client`] carries the verb
//! surface and exposes one endpoint object per subdomain as a property, so
//! `session.apps.get(id).send()` reads like the API it drives. Every endpoint
//! bakes in its path and returns the same [`RequestBuilder`] the raw verbs do.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode};
use cherry_core::{AppId, ComponentsId, DatabaseId, ModelId, OrgId, ViewId};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::fmt::Debug;
use std::str::FromStr;
use std::sync::Arc;
use tower::ServiceExt;
use tower_http::normalize_path::NormalizePath;

/// The shared transport: one router and the org applied to every request.
struct Inner {
    router: NormalizePath<Router>,
    org: Option<OrgId>,
    bearer: Option<String>,
}

impl Inner {
    /// Begin a request sharing this transport.
    fn request(self: &Arc<Self>, method: Method, uri: impl Into<String>) -> RequestBuilder {
        RequestBuilder {
            inner: self.clone(),
            method,
            uri: uri.into(),
            headers: Vec::new(),
            org: self.org,
            bearer: self.bearer.clone(),
            body: None,
        }
    }
}

/// A `reqwest`-shaped client over the real router. The subdomain endpoints are
/// properties, so no borrow is needed to reach them.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
    /// Organizations endpoints.
    pub organizations: Organizations,
    /// Components catalogue endpoints.
    pub components: Components,
    /// Apps and their nested views.
    pub apps: Apps,
    /// Database definition endpoints.
    pub databases: Databases,
    /// Model binding endpoints.
    pub models: Models,
}

impl Client {
    /// Wrap a router in a client with no default org.
    pub fn new(router: NormalizePath<Router>) -> Self {
        Self::from_inner(Arc::new(Inner {
            router,
            org: None,
            bearer: None,
        }))
    }

    /// A client that applies `org` to every request.
    pub fn with_org(&self, org: OrgId) -> Self {
        Self::from_inner(Arc::new(Inner {
            router: self.inner.router.clone(),
            org: Some(org),
            bearer: self.inner.bearer.clone(),
        }))
    }

    /// A client that sends `Authorization: Bearer <token>` on every request.
    pub fn with_bearer(&self, token: impl Into<String>) -> Self {
        Self::from_inner(Arc::new(Inner {
            router: self.inner.router.clone(),
            org: self.inner.org,
            bearer: Some(token.into()),
        }))
    }

    /// A copy of this client without an `Authorization` header.
    pub fn without_bearer(&self) -> Self {
        Self::from_inner(Arc::new(Inner {
            router: self.inner.router.clone(),
            org: self.inner.org,
            bearer: None,
        }))
    }

    /// Begin a request with an explicit method.
    pub fn request(&self, method: Method, uri: impl Into<String>) -> RequestBuilder {
        self.inner.request(method, uri)
    }

    pub fn get(&self, uri: impl Into<String>) -> RequestBuilder {
        self.request(Method::GET, uri)
    }

    pub fn post(&self, uri: impl Into<String>) -> RequestBuilder {
        self.request(Method::POST, uri)
    }

    pub fn patch(&self, uri: impl Into<String>) -> RequestBuilder {
        self.request(Method::PATCH, uri)
    }

    pub fn delete(&self, uri: impl Into<String>) -> RequestBuilder {
        self.request(Method::DELETE, uri)
    }

    fn from_inner(inner: Arc<Inner>) -> Self {
        Self {
            organizations: Organizations(inner.clone()),
            components: Components(inner.clone()),
            apps: Apps(inner.clone()),
            databases: Databases(inner.clone()),
            models: Models(inner.clone()),
            inner,
        }
    }
}

/// A request builder: set the org, headers, query, and body, then `send`.
pub struct RequestBuilder {
    inner: Arc<Inner>,
    method: Method,
    uri: String,
    headers: Vec<(HeaderName, HeaderValue)>,
    org: Option<OrgId>,
    bearer: Option<String>,
    body: Option<Vec<u8>>,
}

impl RequestBuilder {
    /// Override the org for this request (defaults to the client's).
    pub fn org(mut self, org: OrgId) -> Self {
        self.org = Some(org);
        self
    }

    /// Add a header.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((
            HeaderName::try_from(name).expect("header name"),
            HeaderValue::try_from(value).expect("header value"),
        ));
        self
    }

    /// Append query parameters.
    pub fn query(mut self, params: &[(&str, &str)]) -> Self {
        let query = params
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join("&");

        self.uri = format!("{}?{query}", self.uri);
        self
    }

    /// Serialize `body` as the JSON request body.
    pub fn json<T: Serialize + ?Sized>(mut self, body: &T) -> Self {
        self.headers.push((
            HeaderName::try_from("content-type").expect("header name"),
            HeaderValue::try_from("application/json").expect("header value"),
        ));

        self.body = Some(serde_json::to_vec(body).expect("json body"));

        self
    }

    /// Drive the request through the router and collect the response.
    pub async fn send(self) -> Response {
        let mut request = Request::builder().method(self.method).uri(&self.uri);

        if let Some(org) = self.org {
            request = request.header("x-organization-id", org.to_string());
        }

        if let Some(token) = self.bearer {
            request = request.header("authorization", format!("Bearer {token}"));
        }

        for (name, value) in self.headers {
            request = request.header(name, value);
        }

        let request = request
            .body(self.body.map_or_else(Body::empty, Body::from))
            .expect("request");

        let response = self
            .inner
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("router response");

        let status = response.status();
        let headers = response.headers().clone();

        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("response body")
            .to_vec();

        Response {
            status,
            headers,
            bytes,
        }
    }
}

/// A collected response: status, headers, and the fully-read body.
pub struct Response {
    /// The response status.
    pub status: StatusCode,
    /// The response headers.
    pub headers: HeaderMap,
    /// The raw response body.
    pub bytes: Vec<u8>,
}

impl Response {
    /// Deserialize the body.
    pub fn json<T: DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.bytes).expect("json body")
    }

    /// Read a typed id from the `{"data": { field: "..." }}` envelope.
    pub fn id<T: FromStr>(&self, field: &str) -> T
    where
        T::Err: Debug,
    {
        self.json::<Value>()["data"][field]
            .as_str()
            .expect("id field")
            .parse()
            .expect("typed id")
    }

    /// Assert `201 Created` and return the `data.<field>` id.
    #[track_caller]
    pub fn created<T: FromStr>(&self, field: &str) -> T
    where
        T::Err: Debug,
    {
        assert_eq!(
            self.status,
            StatusCode::CREATED,
            "{}",
            String::from_utf8_lossy(&self.bytes)
        );
        self.id(field)
    }

    /// Assert `200 OK`.
    #[track_caller]
    pub fn ok(&self) -> &Self {
        assert_eq!(
            self.status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&self.bytes)
        );
        self
    }
}

/// Organizations endpoints.
#[derive(Clone)]
pub struct Organizations(Arc<Inner>);

impl Organizations {
    /// `POST /v1/organizations`.
    pub fn create<T: Serialize + ?Sized>(&self, body: &T) -> RequestBuilder {
        self.0.request(Method::POST, "/v1/organizations").json(body)
    }

    /// `GET /v1/organizations`.
    pub fn list(&self) -> RequestBuilder {
        self.0.request(Method::GET, "/v1/organizations")
    }

    /// `GET /v1/organizations/{id}`.
    pub fn get(&self, id: OrgId) -> RequestBuilder {
        self.0
            .request(Method::GET, format!("/v1/organizations/{id}"))
    }

    /// `PATCH /v1/organizations/{id}`.
    pub fn update<T: Serialize + ?Sized>(&self, id: OrgId, body: &T) -> RequestBuilder {
        self.0
            .request(Method::PATCH, format!("/v1/organizations/{id}"))
            .json(body)
    }

    /// `DELETE /v1/organizations/{id}`.
    pub fn delete(&self, id: OrgId) -> RequestBuilder {
        self.0
            .request(Method::DELETE, format!("/v1/organizations/{id}"))
    }
}

/// Components catalogue endpoints.
#[derive(Clone)]
pub struct Components(Arc<Inner>);

impl Components {
    /// `POST /v1/components`.
    pub fn create<T: Serialize + ?Sized>(&self, body: &T) -> RequestBuilder {
        self.0.request(Method::POST, "/v1/components").json(body)
    }

    /// `GET /v1/components`.
    pub fn list(&self) -> RequestBuilder {
        self.0.request(Method::GET, "/v1/components")
    }

    /// `GET /v1/components/{id}`.
    pub fn get(&self, id: ComponentsId) -> RequestBuilder {
        self.0.request(Method::GET, format!("/v1/components/{id}"))
    }

    /// `PATCH /v1/components/{id}`.
    pub fn update<T: Serialize + ?Sized>(&self, id: ComponentsId, body: &T) -> RequestBuilder {
        self.0
            .request(Method::PATCH, format!("/v1/components/{id}"))
            .json(body)
    }

    /// `DELETE /v1/components/{id}`.
    pub fn delete(&self, id: ComponentsId) -> RequestBuilder {
        self.0
            .request(Method::DELETE, format!("/v1/components/{id}"))
    }

    /// A catalogue's version endpoints.
    pub fn versions(&self, id: ComponentsId) -> ComponentsVersions {
        ComponentsVersions(self.0.clone(), id)
    }
}

/// A catalogue's version endpoints.
#[derive(Clone)]
pub struct ComponentsVersions(Arc<Inner>, ComponentsId);

impl ComponentsVersions {
    /// `POST /v1/components/{id}/versions`.
    pub fn create<T: Serialize + ?Sized>(&self, body: &T) -> RequestBuilder {
        self.0
            .request(Method::POST, format!("/v1/components/{}/versions", self.1))
            .json(body)
    }

    /// `GET /v1/components/{id}/versions`.
    pub fn list(&self) -> RequestBuilder {
        self.0
            .request(Method::GET, format!("/v1/components/{}/versions", self.1))
    }

    /// `GET /v1/components/{id}/versions/{version}`.
    pub fn get(&self, version: u32) -> RequestBuilder {
        self.0.request(
            Method::GET,
            format!("/v1/components/{}/versions/{version}", self.1),
        )
    }

    /// `DELETE /v1/components/{id}/versions/{version}`.
    pub fn delete(&self, version: u32) -> RequestBuilder {
        self.0.request(
            Method::DELETE,
            format!("/v1/components/{}/versions/{version}", self.1),
        )
    }
}

/// Apps and their nested views.
#[derive(Clone)]
pub struct Apps(Arc<Inner>);

impl Apps {
    /// `POST /v1/apps`.
    pub fn create<T: Serialize + ?Sized>(&self, body: &T) -> RequestBuilder {
        self.0.request(Method::POST, "/v1/apps").json(body)
    }

    /// `GET /v1/apps`.
    pub fn list(&self) -> RequestBuilder {
        self.0.request(Method::GET, "/v1/apps")
    }

    /// `GET /v1/apps/{id}`.
    pub fn get(&self, id: AppId) -> RequestBuilder {
        self.0.request(Method::GET, format!("/v1/apps/{id}"))
    }

    /// `PATCH /v1/apps/{id}`.
    pub fn update<T: Serialize + ?Sized>(&self, id: AppId, body: &T) -> RequestBuilder {
        self.0
            .request(Method::PATCH, format!("/v1/apps/{id}"))
            .json(body)
    }

    /// `DELETE /v1/apps/{id}`.
    pub fn delete(&self, id: AppId) -> RequestBuilder {
        self.0.request(Method::DELETE, format!("/v1/apps/{id}"))
    }

    /// An app's view endpoints.
    pub fn views(&self, app_id: AppId) -> Views {
        Views(self.0.clone(), app_id)
    }
}

/// An app's view endpoints.
#[derive(Clone)]
pub struct Views(Arc<Inner>, AppId);

impl Views {
    /// `GET /v1/apps/{app_id}/views`.
    pub fn list(&self) -> RequestBuilder {
        self.0
            .request(Method::GET, format!("/v1/apps/{}/views", self.1))
    }

    /// `POST /v1/apps/{app_id}/views`.
    pub fn create<T: Serialize + ?Sized>(&self, body: &T) -> RequestBuilder {
        self.0
            .request(Method::POST, format!("/v1/apps/{}/views", self.1))
            .json(body)
    }

    /// `GET /v1/apps/{app_id}/views/{view_id}`.
    pub fn get(&self, view_id: ViewId) -> RequestBuilder {
        self.0
            .request(Method::GET, format!("/v1/apps/{}/views/{view_id}", self.1))
    }

    /// `GET /v1/apps/{app_id}/views/{view_id}/{version}`.
    pub fn get_version(&self, view_id: ViewId, version: u32) -> RequestBuilder {
        self.0.request(
            Method::GET,
            format!("/v1/apps/{}/views/{view_id}/{version}", self.1),
        )
    }

    /// `PATCH /v1/apps/{app_id}/views/{view_id}`.
    pub fn update<T: Serialize + ?Sized>(&self, view_id: ViewId, body: &T) -> RequestBuilder {
        self.0
            .request(
                Method::PATCH,
                format!("/v1/apps/{}/views/{view_id}", self.1),
            )
            .json(body)
    }

    /// `DELETE /v1/apps/{app_id}/views/{view_id}`.
    pub fn delete(&self, view_id: ViewId) -> RequestBuilder {
        self.0.request(
            Method::DELETE,
            format!("/v1/apps/{}/views/{view_id}", self.1),
        )
    }

    /// `POST /v1/apps/{app_id}/views/{view_id}/render`.
    pub fn render(&self, view_id: ViewId) -> RequestBuilder {
        self.0.request(
            Method::POST,
            format!("/v1/apps/{}/views/{view_id}/render", self.1),
        )
    }

    /// `POST /v1/apps/{app_id}/views/{view_id}/{version}/render`.
    pub fn render_version(&self, view_id: ViewId, version: u32) -> RequestBuilder {
        self.0.request(
            Method::POST,
            format!("/v1/apps/{}/views/{view_id}/{version}/render", self.1),
        )
    }
}

/// Database definition endpoints.
#[derive(Clone)]
pub struct Databases(Arc<Inner>);

impl Databases {
    /// `POST /v1/databases`.
    pub fn create<T: Serialize + ?Sized>(&self, body: &T) -> RequestBuilder {
        self.0.request(Method::POST, "/v1/databases").json(body)
    }

    /// `GET /v1/databases`.
    pub fn list(&self) -> RequestBuilder {
        self.0.request(Method::GET, "/v1/databases")
    }

    /// `GET /v1/databases/{id}`.
    pub fn get(&self, id: DatabaseId) -> RequestBuilder {
        self.0.request(Method::GET, format!("/v1/databases/{id}"))
    }

    /// `PATCH /v1/databases/{id}`.
    pub fn update<T: Serialize + ?Sized>(&self, id: DatabaseId, body: &T) -> RequestBuilder {
        self.0
            .request(Method::PATCH, format!("/v1/databases/{id}"))
            .json(body)
    }

    /// `DELETE /v1/databases/{id}`.
    pub fn delete(&self, id: DatabaseId) -> RequestBuilder {
        self.0
            .request(Method::DELETE, format!("/v1/databases/{id}"))
    }
}

/// Model binding endpoints.
#[derive(Clone)]
pub struct Models(Arc<Inner>);

impl Models {
    /// `POST /v1/models`.
    pub fn create<T: Serialize + ?Sized>(&self, body: &T) -> RequestBuilder {
        self.0.request(Method::POST, "/v1/models").json(body)
    }

    /// `GET /v1/models`.
    pub fn list(&self) -> RequestBuilder {
        self.0.request(Method::GET, "/v1/models")
    }

    /// `GET /v1/models/{id}`.
    pub fn get(&self, id: ModelId) -> RequestBuilder {
        self.0.request(Method::GET, format!("/v1/models/{id}"))
    }

    /// `PATCH /v1/models/{id}`.
    pub fn update<T: Serialize + ?Sized>(&self, id: ModelId, body: &T) -> RequestBuilder {
        self.0
            .request(Method::PATCH, format!("/v1/models/{id}"))
            .json(body)
    }

    /// `DELETE /v1/models/{id}`.
    pub fn delete(&self, id: ModelId) -> RequestBuilder {
        self.0.request(Method::DELETE, format!("/v1/models/{id}"))
    }
}
