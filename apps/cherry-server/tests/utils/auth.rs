// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Real local Zitadel fixture for e2e tests.
//!
//! Machine users are provisioned dynamically through the Management API using
//! the local IAM_OWNER PAT in `.auth/pat`. Each identity gets a real JWT access
//! token from the client-credentials flow; tests grant Cherry's admin claim or
//! organization scopes explicitly in the database. The fixture requires
//! `mise run auth:up` and `mise run db:seed` to have been run.

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

/// Zitadel's built-in audience scope that includes the instance project id in
/// `aud` for role-less machine users.
const AUDIENCE_SCOPE: &str = "urn:zitadel:iam:org:project:id:zitadel:aud";
/// How many times token minting retries while Zitadel projections catch up.
const TOKEN_ATTEMPTS: u32 = 30;
/// Delay between token mint retries.
const RETRY_DELAY: Duration = Duration::from_secs(1);

/// A dynamically provisioned Zitadel machine user mapped to a Cherry
/// principal, with a live access token.
#[derive(Debug, Clone)]
pub struct TestPrincipal {
    /// The external subject (`sub`), which is also the Zitadel machine user id.
    pub subject: String,
    /// The real client-credentials JWT access token.
    pub token: String,
}

/// A client for provision and cleanup calls against local Zitadel.
#[derive(Clone)]
pub struct Zitadel {
    http: Client,
    issuer: String,
    audience: String,
    pat: String,
}

impl Zitadel {
    /// Connect using the configured issuer/audience and the local PAT.
    pub fn connect(issuer: &str, audience: &str) -> Result<Self> {
        let pat_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.auth/pat");

        let pat = fs::read_to_string(&pat_path)
            .with_context(|| {
                format!(
                    "missing local Zitadel PAT at {}; run 'mise run auth:up'",
                    pat_path.display()
                )
            })?
            .trim()
            .to_owned();

        if pat.is_empty() {
            bail!(
                "empty local Zitadel PAT at {}; run 'mise run auth:up'",
                pat_path.display()
            );
        }

        let http = Client::builder().timeout(Duration::from_secs(15)).build()?;

        Ok(Self {
            http,
            issuer: issuer.trim_end_matches('/').to_owned(),
            audience: audience.to_owned(),
            pat,
        })
    }

    /// Create a machine user, rotate its secret, and mint a real access token.
    pub async fn create_machine_user(&self, prefix: &str) -> Result<TestPrincipal> {
        let username = format!("{prefix}-{}", uuid::Uuid::new_v4().simple());

        let created = self
            .api(
                Method::POST,
                "/management/v1/users/machine",
                Some(json!({
                    "userName": username,
                    "name": format!("Cherry test {prefix}"),
                    "description": "Dynamic Cherry e2e test account",
                    "accessTokenType": "ACCESS_TOKEN_TYPE_JWT",
                })),
            )
            .await
            .with_context(|| format!("creating Zitadel machine user {username}"))?;

        let machine_user_id = string_field(&created, "userId")?;

        let secret = self
            .api(
                Method::PUT,
                &format!("/management/v1/users/{machine_user_id}/secret"),
                Some(json!({})),
            )
            .await
            .with_context(|| {
                format!("creating secret for Zitadel machine user {machine_user_id}")
            })?;

        let client_id = string_field(&secret, "clientId")?;
        let client_secret = string_field(&secret, "clientSecret")?;

        let token = self
            .token(&client_id, &client_secret)
            .await
            .with_context(|| format!("minting token for Zitadel machine user {machine_user_id}"))?;

        Ok(TestPrincipal {
            subject: machine_user_id,
            token,
        })
    }

    /// Delete a dynamically provisioned machine user. Best-effort cleanup.
    pub async fn delete_machine_user(&self, machine_user_id: &str) -> Result<()> {
        let response = self
            .http
            .delete(format!(
                "{}/management/v1/users/{machine_user_id}",
                self.issuer
            ))
            .bearer_auth(&self.pat)
            .send()
            .await?;

        if response.status().is_success() || response.status() == StatusCode::NOT_FOUND {
            return Ok(());
        }

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        bail!("Zitadel returned {status} deleting machine user {machine_user_id}: {body}");
    }

    async fn api(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.issuer))
            .bearer_auth(&self.pat);

        if let Some(body) = body {
            request = request.json(&body);
        }

        let response = request.send().await?;
        let status = response.status();
        let text = response.text().await?;

        if !status.is_success() {
            bail!("Zitadel returned {status} for {path}: {text}");
        }

        if text.trim().is_empty() {
            return Ok(Value::Null);
        }

        Ok(serde_json::from_str(&text)?)
    }

    async fn token(&self, client_id: &str, client_secret: &str) -> Result<String> {
        let token_url = format!("{}/oauth/v2/token", self.issuer);
        let scope = format!("openid {AUDIENCE_SCOPE}");

        let mut last_error = String::new();

        for _ in 0..TOKEN_ATTEMPTS {
            let response = self
                .http
                .post(&token_url)
                .basic_auth(client_id, Some(client_secret))
                .form(&[("grant_type", "client_credentials"), ("scope", &scope)])
                .send()
                .await;

            match response {
                Ok(response) if response.status().is_success() => {
                    let body: TokenResponse = response.json().await?;
                    validate_token(&body.access_token, &self.audience)?;
                    return Ok(body.access_token);
                }

                Ok(response) => {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    last_error = format!("HTTP {status}: {body}");
                }

                Err(error) => last_error = error.to_string(),
            }

            tokio::time::sleep(RETRY_DELAY).await;
        }

        Err(anyhow!(
            "could not mint a client-credentials token for {client_id}: {last_error}"
        ))
    }
}

/// Extract a required non-empty string field from a JSON object.
fn string_field(value: &Value, field: &str) -> Result<String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("missing {field} in Zitadel response"))
}

/// Decode a JWT payload and verify it is meant for the configured audience.
fn validate_token(token: &str, expected_audience: &str) -> Result<()> {
    let mut parts = token.split('.');

    let (Some(_header), Some(payload), Some(_signature)) =
        (parts.next(), parts.next(), parts.next())
    else {
        bail!("Zitadel returned a malformed JWT");
    };

    if parts.next().is_some() {
        bail!("Zitadel returned a malformed JWT");
    }

    let payload = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .context("decoding JWT payload")?;

    let claims: Value = serde_json::from_slice(&payload)?;

    let has_audience = match claims.get("aud") {
        Some(Value::String(audience)) => audience == expected_audience,

        Some(Value::Array(audiences)) => audiences
            .iter()
            .filter_map(Value::as_str)
            .any(|audience| audience == expected_audience),

        _ => false,
    };

    if !has_audience {
        bail!(
            "Zitadel access token does not contain expected audience {expected_audience:?}; \
             check CHERRY_AUTH_AUDIENCE and the built-in audience scope"
        );
    }

    if claims
        .get("sub")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        bail!("Zitadel access token is missing a subject");
    }

    Ok(())
}

#[derive(Debug, serde::Deserialize)]
struct TokenResponse {
    access_token: String,
}
