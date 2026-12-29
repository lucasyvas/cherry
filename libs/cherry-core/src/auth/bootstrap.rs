// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Bootstrap for the local Zitadel development instance.
//!
//! The Zitadel `FirstInstance` setup step creates a `cherry-bootstrap` machine
//! user and an `admin@cherry.local` human admin, and prints the bootstrap PAT
//! once to the container logs. This module finds that PAT, uses the Management
//! API to provision a separate `cherry-dev` service account with JWT access
//! tokens and a generated client secret, resolves the seeded human admin's
//! subject, and writes the resulting `CHERRY_AUTH_*` settings (project audience
//! + admin subject) to `.env`.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::{Client, Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use thiserror::Error;

/// Zitadel issuer used by the local Compose stack.
const ISSUER: &str = "http://localhost:8080";
/// JWKS endpoint matching [`ISSUER`].
const JWKS_URL: &str = "http://localhost:8080/oauth/v2/keys";

/// Base URL for Zitadel API calls from the current environment (for example,
/// the container-facing Traefik service).
fn api_base() -> String {
    api_base_from(std::env::var("CHERRY_AUTH_API_URL").ok().as_deref())
}

fn api_base_from(configured: Option<&str>) -> String {
    configured.unwrap_or(ISSUER).to_owned()
}

/// Persisted first-instance provisioning PAT.
const PAT_STATE_PATH: &str = ".auth/pat";
/// Local environment file updated with the generated auth settings.
const ENV_PATH: &str = ".env";
/// Template used when `.env` does not exist yet.
const ENV_EXAMPLE_PATH: &str = ".env.example";
/// Machine user name of the separate local client-credentials service account.
const SERVICE_USERNAME: &str = "cherry-dev";
/// Username of the Zitadel first-instance human admin granted Cherry admin.
const ADMIN_USERNAME: &str = "admin@cherry.local";
/// Display name of the local service account.
const SERVICE_NAME: &str = "Cherry Dev";
/// Description of the local service account.
const SERVICE_DESCRIPTION: &str = "Local Cherry API service account";
/// Built-in Zitadel audience scope that includes the instance project id in
/// the access token's `aud` claim.
const AUDIENCE_SCOPE: &str = "urn:zitadel:iam:org:project:id:zitadel:aud";
/// How many times readiness polling runs before giving up.
const READY_ATTEMPTS: u32 = 60;
/// How many times the client-credentials token request retries while
/// projections catch up.
const TOKEN_ATTEMPTS: u32 = 30;
/// Delay between retry attempts.
const RETRY_DELAY: Duration = Duration::from_secs(1);

/// Errors produced while bootstrapping local Zitadel.
#[derive(Debug, Error)]
pub enum BootstrapError {
    /// Zitadel did not answer discovery within the startup window.
    #[error("Zitadel did not become ready at {0}")]
    NotReady(String),
    /// No valid first-instance PAT could be found.
    #[error(
        "could not find a valid first-instance PAT in Zitadel logs; run 'mise run auth:reset && mise run auth:up'"
    )]
    MissingPat,
    /// `docker compose logs` could not be run successfully.
    #[error("failed to read Zitadel logs with docker compose (status {0})")]
    DockerLogs(String),
    /// The seeded Zitadel human admin user could not be found.
    #[error(
        "could not find the seeded Zitadel admin user `{0}`; run 'mise run auth:reset && mise run auth:up'"
    )]
    MissingAdminUser(String),
    /// A token request failed after the projection catch-up retries.
    #[error("could not obtain a client-credentials token for {user}: {detail}")]
    Token {
        /// Service account username.
        user: String,
        /// Last HTTP or transport error.
        detail: String,
    },
    /// The access token was not a JWT with usable `sub` and `aud` claims.
    #[error("client-credentials access token is not a usable JWT: {0}")]
    InvalidToken(String),
    /// The Management or token endpoint returned a non-success status.
    #[error("Zitadel returned {status} for {path}: {body}")]
    Api {
        /// HTTP status returned by Zitadel.
        status: StatusCode,
        /// Request path.
        path: String,
        /// Response body, for diagnostics.
        body: String,
    },
    /// An HTTP request failed at the transport layer.
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    /// JSON from Zitadel or a JWT payload could not be decoded.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// A local file could not be read or written.
    #[error("failed to access {path}: {source}")]
    Io {
        /// Path that failed.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// Could not run the docker compose logs command.
    #[error("failed to run docker compose: {0}")]
    Command(#[from] std::io::Error),
}

/// Run the local Zitadel bootstrap and update `.env`.
///
/// # Errors
///
/// Returns [`BootstrapError`] when Zitadel is unreachable, the PAT is missing,
/// an API call fails, or the access-token claims cannot be parsed.
pub async fn run() -> Result<(), BootstrapError> {
    let client = Client::builder().timeout(Duration::from_secs(15)).build()?;
    let base = api_base();

    run_inner(
        &client,
        &base,
        Path::new(PAT_STATE_PATH),
        Path::new(ENV_PATH),
        Path::new(ENV_EXAMPLE_PATH),
        docker_logs,
    )
    .await
}

async fn run_inner<F>(
    client: &Client,
    api_base: &str,
    pat_path: &Path,
    env_path: &Path,
    example_path: &Path,
    logs: F,
) -> Result<(), BootstrapError>
where
    F: FnOnce() -> Result<String, BootstrapError>,
{
    wait_for_ready(client, api_base).await?;

    let pat = load_pat_at(client, api_base, pat_path, logs).await?;

    let (client_id, audience, service_subject) =
        ensure_service_account(client, api_base, &pat).await?;

    let admin_subject = find_user(client, api_base, &pat, ADMIN_USERNAME)
        .await?
        .ok_or_else(|| BootstrapError::MissingAdminUser(ADMIN_USERNAME.to_owned()))?;

    update_env_file_at(env_path, example_path, &audience, &admin_subject)?;

    tracing::info!(
        issuer = ISSUER,
        service_account = SERVICE_USERNAME,
        service_subject = %service_subject,
        admin_subject = %admin_subject,
        client_id = %client_id,
        audience = %audience,
        "local Zitadel bootstrap complete"
    );

    Ok(())
}

/// Poll the OIDC discovery document until Zitadel answers or the timeout expires.
async fn wait_for_ready(client: &Client, api_base: &str) -> Result<(), BootstrapError> {
    wait_for_ready_with_attempts(client, api_base, READY_ATTEMPTS, RETRY_DELAY).await
}

async fn wait_for_ready_with_attempts(
    client: &Client,
    api_base: &str,
    attempts: u32,
    delay: Duration,
) -> Result<(), BootstrapError> {
    let discovery = format!("{api_base}/.well-known/openid-configuration");

    for _ in 0..attempts {
        if let Ok(response) = client.get(&discovery).send().await
            && response.status().is_success()
        {
            return Ok(());
        }

        tokio::time::sleep(delay).await;
    }

    Err(BootstrapError::NotReady(api_base.to_owned()))
}

fn docker_logs() -> Result<String, BootstrapError> {
    let output = Command::new("docker")
        .args(["compose", "logs", "--no-log-prefix", "zitadel"])
        .output()?;

    if !output.status.success() {
        return Err(BootstrapError::DockerLogs(output.status.to_string()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

async fn load_pat_at<F>(
    client: &Client,
    api_base: &str,
    path: &Path,
    logs: F,
) -> Result<String, BootstrapError>
where
    F: FnOnce() -> Result<String, BootstrapError>,
{
    if let Ok(saved) = fs::read_to_string(path) {
        let saved = saved.trim();

        if !saved.is_empty() && pat_is_valid(client, api_base, saved).await {
            secure_pat_file(path)?;
            return Ok(saved.to_owned());
        }
    }

    let stdout = logs()?;
    let pat = extract_pat(&stdout).ok_or(BootstrapError::MissingPat)?;

    if !pat_is_valid(client, api_base, pat).await {
        return Err(BootstrapError::MissingPat);
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| BootstrapError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }

    fs::write(path, format!("{pat}\n")).map_err(|source| BootstrapError::Io {
        path: path.display().to_string(),
        source,
    })?;

    secure_pat_file(path)?;

    Ok(pat.to_owned())
}

fn extract_pat(logs: &str) -> Option<&str> {
    logs.lines()
        .map(str::trim)
        .find(|line| is_pat_candidate(line))
}

/// Restrict the persisted PAT to the file owner.
fn secure_pat_file(path: &Path) -> Result<(), BootstrapError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|source| {
            BootstrapError::Io {
                path: path.display().to_string(),
                source,
            }
        })?;
    }

    #[cfg(not(unix))]
    let _ = path;

    Ok(())
}

/// A Zitadel PAT printed by setup is a single long, whitespace-free token.
fn is_pat_candidate(line: &str) -> bool {
    line.len() >= 64
        && line
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

/// Check whether `pat` can call the Management API.
async fn pat_is_valid(client: &Client, api_base: &str, pat: &str) -> bool {
    let response = client
        .post(format!("{api_base}/management/v1/projects/_search"))
        .bearer_auth(pat)
        .json(&json!({}))
        .send()
        .await;

    matches!(response, Ok(response) if response.status().is_success())
}

/// Find or create `cherry-dev`, configure it for JWT access tokens, rotate its
/// client secret, and obtain a client-credentials token.
async fn ensure_service_account(
    client: &Client,
    api_base: &str,
    pat: &str,
) -> Result<(String, String, String), BootstrapError> {
    let user_id = match find_user(client, api_base, pat, SERVICE_USERNAME).await? {
        Some(id) => {
            let path = format!("/management/v1/users/{id}/machine");

            let body = json!({
                "name": SERVICE_NAME,
                "description": SERVICE_DESCRIPTION,
                "accessTokenType": "ACCESS_TOKEN_TYPE_JWT",
            });

            match api(client, api_base, pat, Method::PUT, &path, Some(&body)).await {
                Ok(_) => {}

                Err(BootstrapError::Api { status, body, .. })
                    if status == StatusCode::BAD_REQUEST && body.contains("NotChanged") => {}

                Err(error) => return Err(error),
            }

            id
        }

        None => {
            let body = json!({
                "userName": SERVICE_USERNAME,
                "name": SERVICE_NAME,
                "description": SERVICE_DESCRIPTION,
                "accessTokenType": "ACCESS_TOKEN_TYPE_JWT",
            });

            let created = api(
                client,
                api_base,
                pat,
                Method::POST,
                "/management/v1/users/machine",
                Some(&body),
            )
            .await?;

            let created: CreatedUser = serde_json::from_value(created)?;

            created.user_id
        }
    };

    let secret_path = format!("/management/v1/users/{user_id}/secret");

    let secret = api(
        client,
        api_base,
        pat,
        Method::PUT,
        &secret_path,
        Some(&json!({})),
    )
    .await?;

    let secret: MachineSecret = serde_json::from_value(secret)?;
    let access_token = request_client_credentials_token(client, api_base, &secret).await?;
    let (audience, subject) = parse_access_token_claims(&access_token, &secret.client_id)?;

    Ok((secret.client_id, audience, subject))
}

/// Fetch the first user matching a username query.
async fn find_user(
    client: &Client,
    api_base: &str,
    pat: &str,
    username: &str,
) -> Result<Option<String>, BootstrapError> {
    let body = json!({
        "queries": [{
            "userNameQuery": {
                "userName": username,
                "method": "TEXT_QUERY_METHOD_EQUALS",
            }
        }]
    });

    let response = api(
        client,
        api_base,
        pat,
        Method::POST,
        "/management/v1/users/_search",
        Some(&body),
    )
    .await?;

    let response: SearchUsersResponse = serde_json::from_value(response)?;

    Ok(response.result.into_iter().next().map(|user| user.id))
}

/// Request a client-credentials token, retrying while Zitadel's projections
/// catch up with the just-created service account and secret.
async fn request_client_credentials_token(
    client: &Client,
    api_base: &str,
    secret: &MachineSecret,
) -> Result<String, BootstrapError> {
    request_client_credentials_token_with(client, api_base, secret, TOKEN_ATTEMPTS, RETRY_DELAY)
        .await
}

async fn request_client_credentials_token_with(
    client: &Client,
    api_base: &str,
    secret: &MachineSecret,
    attempts: u32,
    delay: Duration,
) -> Result<String, BootstrapError> {
    let token_url = format!("{api_base}/oauth/v2/token");
    let scope = format!("openid {AUDIENCE_SCOPE}");
    let mut last_error = String::new();

    for _ in 0..attempts {
        let response = client
            .post(&token_url)
            .basic_auth(&secret.client_id, Some(&secret.client_secret))
            .form(&[("grant_type", "client_credentials"), ("scope", &scope)])
            .send()
            .await;

        match response {
            Ok(response) if response.status().is_success() => {
                let body: TokenResponse = response.json().await?;
                return Ok(body.access_token);
            }

            Ok(response) => {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                last_error = format!("HTTP {status}: {body}");
            }

            Err(error) => last_error = error.to_string(),
        }

        tokio::time::sleep(delay).await;
    }

    Err(BootstrapError::Token {
        user: SERVICE_USERNAME.to_owned(),
        detail: last_error,
    })
}

/// Decode and validate `sub` and the project audience from a JWT access token.
///
/// Zitadel may include the client id (the machine user's username) alongside
/// the project id in `aud`; the project id is the audience other tokens share.
fn parse_access_token_claims(
    token: &str,
    client_id: &str,
) -> Result<(String, String), BootstrapError> {
    let mut parts = token.split('.');

    let (_header, Some(payload), Some(_signature)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(BootstrapError::InvalidToken(
            "expected a three-part JWT".to_owned(),
        ));
    };

    if parts.next().is_some() {
        return Err(BootstrapError::InvalidToken(
            "expected a three-part JWT".to_owned(),
        ));
    }

    let payload = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|err| BootstrapError::InvalidToken(err.to_string()))?;

    let claims: Value = serde_json::from_slice(&payload)
        .map_err(|error| BootstrapError::InvalidToken(error.to_string()))?;

    let subject = claims
        .get("sub")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| BootstrapError::InvalidToken("missing sub claim".to_owned()))?;

    let audiences: Vec<&str> = match claims.get("aud") {
        Some(Value::String(audience)) => vec![audience.as_str()],

        Some(Value::Array(audiences)) => audiences.iter().filter_map(Value::as_str).collect(),

        _ => Vec::new(),
    };

    let audience = audiences
        .into_iter()
        .find(|audience| !audience.is_empty() && *audience != client_id)
        .ok_or_else(|| {
            BootstrapError::InvalidToken(
                "access token has no audience distinct from the client id".to_owned(),
            )
        })?;

    Ok((audience.to_owned(), subject.to_owned()))
}

/// Send a Management API request with PAT auth and return the JSON body.
async fn api(
    client: &Client,
    api_base: &str,
    pat: &str,
    method: Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, BootstrapError> {
    let mut request = client
        .request(method, format!("{api_base}{path}"))
        .bearer_auth(pat);

    if let Some(body) = body {
        request = request.json(body);
    }

    let response = request.send().await?;
    let status = response.status();
    let text = response.text().await?;

    if !status.is_success() {
        return Err(BootstrapError::Api {
            status,
            path: path.to_owned(),
            body: text,
        });
    }

    Ok(serde_json::from_str(&text)?)
}

/// Update the auth keys in `.env`, creating it from `.env.example` if absent.
fn update_env_file_at(
    path: &Path,
    example_path: &Path,
    audience: &str,
    subject: &str,
) -> Result<(), BootstrapError> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,

        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::read_to_string(example_path).map_err(|source| BootstrapError::Io {
                path: example_path.display().to_string(),
                source,
            })?
        }

        Err(source) => {
            return Err(BootstrapError::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };

    let updated = render_env(&contents, audience, subject);

    fs::write(path, updated).map_err(|source| BootstrapError::Io {
        path: path.display().to_string(),
        source,
    })
}

/// Compute the updated `.env` contents in memory.
fn render_env(contents: &str, audience: &str, subject: &str) -> String {
    upsert_env(
        contents,
        &[
            ("CHERRY_AUTH_ISSUER", ISSUER),
            ("CHERRY_AUTH_JWKS_URL", JWKS_URL),
            ("CHERRY_AUTH_AUDIENCE", audience),
            ("CHERRY_AUTH_ADMIN_SUBJECT", subject),
        ],
    )
}

/// Replace or append `KEY=value` entries while preserving unrelated lines.
fn upsert_env(contents: &str, updates: &[(&str, &str)]) -> String {
    let mut output = Vec::new();
    let mut seen = Vec::new();

    for line in contents.lines() {
        let stripped = line.trim_start();

        if !stripped.starts_with('#') && line.contains('=') {
            let key = line
                .split_once('=')
                .map(|(key, _)| key.trim())
                .unwrap_or("");

            if let Some((_, value)) = updates.iter().find(|(candidate, _)| *candidate == key) {
                if !seen.contains(&key) {
                    output.push(format!("{key}={value}"));
                    seen.push(key);
                }

                continue;
            }
        }

        output.push(line.to_owned());
    }

    for (key, value) in updates {
        if !seen.contains(key) {
            output.push(format!("{key}={value}"));
        }
    }

    let mut output = output.join("\n");
    output.push('\n');
    output
}

/// Shape of a Management API user search result.
#[derive(Debug, Deserialize)]
struct SearchUsersResponse {
    #[serde(default)]
    result: Vec<UserSummary>,
}

/// Minimal user summary needed to find seeded and service-account ids.
#[derive(Debug, Deserialize)]
struct UserSummary {
    id: String,
}

/// Response from creating a machine user.
#[derive(Debug, Deserialize)]
struct CreatedUser {
    #[serde(rename = "userId")]
    user_id: String,
}

/// Generated service-account client credentials.
#[derive(Debug, Deserialize)]
struct MachineSecret {
    #[serde(rename = "clientId")]
    client_id: String,
    #[serde(rename = "clientSecret")]
    client_secret: String,
}

/// OAuth token endpoint response.
#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use uuid::Uuid;

    #[test]
    fn upsert_env_replaces_existing_keys_and_appends_missing() {
        let contents =
            "# comment\nCHERRY_AUTH_AUDIENCE=old\nOTHER=1\nCHERRY_AUTH_AUDIENCE=duplicate\n";

        let updated = upsert_env(
            contents,
            &[
                ("CHERRY_AUTH_AUDIENCE", "cherry-dev"),
                ("CHERRY_AUTH_ADMIN_SUBJECT", "42"),
            ],
        );

        assert_eq!(
            updated,
            "# comment\nCHERRY_AUTH_AUDIENCE=cherry-dev\nOTHER=1\nCHERRY_AUTH_ADMIN_SUBJECT=42\n"
        );
    }

    #[test]
    fn parse_access_token_claims_selects_project_audience_over_client_id() {
        let payload = URL_SAFE_NO_PAD
            .encode(br#"{"sub":"user-1","aud":["cherry-dev","405257627338145797"]}"#);

        let token = format!("header.{payload}.signature");
        let (audience, subject) = parse_access_token_claims(&token, "cherry-dev").unwrap();

        assert_eq!(audience, "405257627338145797");
        assert_eq!(subject, "user-1");
    }

    #[test]
    fn parse_access_token_claims_rejects_client_only_audience() {
        let payload = URL_SAFE_NO_PAD.encode(br#"{"sub":"user-1","aud":["cherry-dev"]}"#);
        let token = format!("header.{payload}.signature");

        assert!(matches!(
            parse_access_token_claims(&token, "cherry-dev"),
            Err(BootstrapError::InvalidToken(_))
        ));
    }

    #[test]
    fn parse_access_token_claims_handles_audience_shapes_and_malformed_tokens() {
        let encode = |claims: &str| {
            let payload = URL_SAFE_NO_PAD.encode(claims.as_bytes());
            format!("header.{payload}.signature")
        };

        assert_eq!(
            parse_access_token_claims(&encode(r#"{"sub":"u","aud":"project"}"#), "cid").unwrap(),
            ("project".to_owned(), "u".to_owned())
        );

        assert_eq!(
            parse_access_token_claims(
                &encode(r#"{"sub":"u","aud":["", "cid", "project"]}"#),
                "cid"
            )
            .unwrap(),
            ("project".to_owned(), "u".to_owned())
        );

        for token in [
            "header.payload",
            "header.payload.signature.extra",
            "header.!!!.signature",
            &encode("not-json"),
            &encode(r#"{"aud":"project"}"#),
            &encode(r#"{"sub":"","aud":"project"}"#),
            &encode(r#"{"sub":"u","aud":42}"#),
            &encode(r#"{"sub":"u","aud":["cid",""]}"#),
        ] {
            assert!(
                matches!(
                    parse_access_token_claims(token, "cid"),
                    Err(BootstrapError::InvalidToken(_))
                ),
                "unexpectedly accepted token: {token}"
            );
        }
    }

    #[test]
    fn env_helpers_cover_creation_updates_and_errors() {
        let created = render_env(
            "# example\nCHERRY_AUTH_ISSUER=old\nOTHER=1\nCHERRY_AUTH_ISSUER=duplicate\n",
            "audience",
            "subject",
        );

        assert!(created.contains("CHERRY_AUTH_ISSUER=http://localhost:8080"));
        assert!(created.contains("CHERRY_AUTH_AUDIENCE=audience"));
        assert!(created.contains("CHERRY_AUTH_ADMIN_SUBJECT=subject"));
        assert!(created.contains("OTHER=1"));

        let updated = render_env("# keep\nCHERRY_AUTH_AUDIENCE=old\n", "next", "next-subject");

        assert!(updated.starts_with("# keep\nCHERRY_AUTH_AUDIENCE=next\n"));
        assert!(updated.contains("CHERRY_AUTH_ISSUER=http://localhost:8080"));

        let directory = std::env::temp_dir().join(format!("cherry-auth-{}", Uuid::new_v4()));

        fs::create_dir_all(&directory).unwrap();

        let pat = directory.join("pat");

        assert!(secure_pat_file(&pat).is_err());

        fs::write(&pat, "token").unwrap();

        secure_pat_file(&pat).unwrap();

        assert!(is_pat_candidate(&"a".repeat(64)));
        assert!(!is_pat_candidate(&"a".repeat(63)));
        assert!(!is_pat_candidate(&"a".repeat(70).replace('a', "!")));
        assert!(!is_pat_candidate(&format!("{} ", "a".repeat(64))));

        fs::remove_dir_all(directory).unwrap();
    }

    fn serve<F>(requests: usize, handler: F) -> (String, std::thread::JoinHandle<()>)
    where
        F: Fn(&str, &str) -> (u16, String) + Send + 'static,
    {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();

        let handle = std::thread::spawn(move || {
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let (method, path) = read_request(&mut stream);
                let (status, body) = handler(&method, &path);
                write_response(&mut stream, status, &body);
            }
        });

        (format!("http://{address}"), handle)
    }

    fn read_request(stream: &mut std::net::TcpStream) -> (String, String) {
        use std::io::Read;
        let mut buffer = Vec::new();

        loop {
            let mut chunk = [0_u8; 4096];
            let read = stream.read(&mut chunk).unwrap();

            assert!(read > 0);

            buffer.extend_from_slice(&chunk[..read]);

            if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }

        let text = String::from_utf8_lossy(&buffer);
        let mut parts = text.lines().next().unwrap().split_whitespace();
        let method = parts.next().unwrap().to_owned();
        let path = parts.next().unwrap().to_owned();
        (method, path)
    }

    fn write_response(stream: &mut std::net::TcpStream, status: u16, body: &str) {
        use std::io::Write;

        write!(
            stream,
            "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();

        stream.flush().unwrap();
    }

    fn token(claims: &str) -> String {
        let payload = URL_SAFE_NO_PAD.encode(claims.as_bytes());
        format!("header.{payload}.signature")
    }

    #[tokio::test]
    async fn ensure_service_account_creates_user_and_reads_claims() {
        let access_token = token(r#"{"sub":"user-1","aud":["cid","project"]}"#);

        let (base, handle) = serve(4, move |method, path| match (method, path) {
            ("POST", "/management/v1/users/_search") => (200, r#"{"result":[]}"#.to_owned()),
            ("POST", "/management/v1/users/machine") => {
                (200, r#"{"userId":"created-id"}"#.to_owned())
            }
            ("PUT", "/management/v1/users/created-id/secret") => (
                200,
                r#"{"clientId":"cid","clientSecret":"secret"}"#.to_owned(),
            ),
            ("POST", "/oauth/v2/token") => (200, json!({"access_token": access_token}).to_string()),
            _ => (404, "{}".to_owned()),
        });

        let client = Client::new();
        let result = ensure_service_account(&client, &base, "pat").await.unwrap();

        handle.join().unwrap();

        assert_eq!(
            result,
            ("cid".to_owned(), "project".to_owned(), "user-1".to_owned())
        );
    }

    #[tokio::test]
    async fn ensure_service_account_updates_existing_user_and_tolerates_not_changed() {
        let access_token = token(r#"{"sub":"user-1","aud":"project"}"#);

        for (update_status, update_body) in [(200, "{}"), (400, r#"{"message":"NotChanged"}"#)] {
            let access_token = access_token.clone();

            let (base, handle) = serve(4, move |method, path| match (method, path) {
                ("POST", "/management/v1/users/_search") => {
                    (200, r#"{"result":[{"id":"existing-id"}]}"#.to_owned())
                }
                ("PUT", "/management/v1/users/existing-id/machine") => {
                    (update_status, update_body.to_owned())
                }
                ("PUT", "/management/v1/users/existing-id/secret") => (
                    200,
                    r#"{"clientId":"cid","clientSecret":"secret"}"#.to_owned(),
                ),
                ("POST", "/oauth/v2/token") => {
                    (200, json!({"access_token": access_token}).to_string())
                }
                _ => (404, "{}".to_owned()),
            });

            let client = Client::new();
            let result = ensure_service_account(&client, &base, "pat").await.unwrap();

            handle.join().unwrap();

            assert_eq!(result.0, "cid");
        }
    }

    #[tokio::test]
    async fn polling_validation_find_and_api_errors_use_the_configured_base() {
        let (base, handle) = serve(1, |_, _| (200, "{}".to_owned()));

        wait_for_ready(&Client::new(), &base).await.unwrap();

        handle.join().unwrap();

        let (base, handle) = serve(2, |_, path| {
            if path == "/management/v1/projects/_search" {
                (204, String::new())
            } else {
                (200, r#"{"result":[{"id":"found-id"}]}"#.to_owned())
            }
        });

        let client = Client::new();

        assert!(pat_is_valid(&client, &base, "pat").await);

        assert_eq!(
            find_user(&client, &base, "pat", "name").await.unwrap(),
            Some("found-id".to_owned())
        );

        handle.join().unwrap();

        let (base, handle) = serve(2, |_, path| {
            if path.contains("search") {
                (200, r#"{"result":[]}"#.to_owned())
            } else {
                (400, "bad request".to_owned())
            }
        });

        let client = Client::new();

        assert_eq!(
            find_user(&client, &base, "pat", "name").await.unwrap(),
            None
        );

        let error = api(&client, &base, "pat", Method::GET, "/fail", None)
            .await
            .unwrap_err();

        assert!(matches!(error, BootstrapError::Api { .. }));

        handle.join().unwrap();
    }
    #[test]
    fn api_base_and_logs_helpers_cover_fallbacks() {
        assert_eq!(api_base_from(Some("http://traefik")), "http://traefik");
        assert_eq!(api_base_from(None), ISSUER);

        let pat = "a".repeat(64);
        let valid = format!("noise\n  {pat}  \nmore");

        assert_eq!(extract_pat(&valid), Some(pat.as_str()));
        assert_eq!(extract_pat("no pat here"), None);
    }

    #[tokio::test]
    async fn readiness_failure_reports_not_ready() {
        let client = Client::new();

        let error = wait_for_ready_with_attempts(&client, "http://127.0.0.1:1", 1, Duration::ZERO)
            .await
            .unwrap_err();

        assert!(matches!(error, BootstrapError::NotReady(_)));
    }

    #[tokio::test]
    async fn pat_validation_rejects_errors_and_loads_saved_or_logged_pats() {
        let client = Client::new();
        let (base, handle) = serve(1, |_, _| (403, "{}".to_owned()));

        assert!(!pat_is_valid(&client, &base, "pat").await);

        handle.join().unwrap();

        let directory = std::env::temp_dir().join(format!("cherry-pat-{}", Uuid::new_v4()));
        let path = directory.join("nested").join("pat");
        let saved_pat = "a".repeat(64);

        let (base, handle) = serve(1, |_, _| (200, "{}".to_owned()));

        fs::create_dir_all(directory.join("nested")).unwrap();
        fs::write(&path, format!("{saved_pat}\n")).unwrap();

        let saved = load_pat_at(&client, &base, &path, || Err(BootstrapError::MissingPat))
            .await
            .unwrap();

        assert_eq!(saved, saved_pat);

        handle.join().unwrap();

        fs::remove_file(&path).unwrap();

        let logged_pat = "b".repeat(64);
        let logs = format!("starting\n{logged_pat}\nready");
        let (base, handle) = serve(1, |_, _| (200, "{}".to_owned()));

        let loaded = load_pat_at(&client, &base, &path, || Ok(logs.clone()))
            .await
            .unwrap();

        assert_eq!(loaded, logged_pat);

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{logged_pat}\n")
        );

        handle.join().unwrap();

        let (base, handle) = serve(1, |_, _| (403, "{}".to_owned()));

        let error = load_pat_at(&client, &base, &path, || Ok("bad".to_owned()))
            .await
            .unwrap_err();

        assert!(matches!(error, BootstrapError::MissingPat));

        handle.join().unwrap();

        fs::write(&path, " ").unwrap();

        let (base, handle) = serve(0, |_, _| (200, "{}".to_owned()));

        let error = load_pat_at(&client, &base, &path, || {
            Err(BootstrapError::DockerLogs("failed".to_owned()))
        })
        .await
        .unwrap_err();

        assert!(matches!(error, BootstrapError::DockerLogs(_)));

        handle.join().unwrap();

        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn token_requests_retry_failures_and_report_exhaustion() {
        let client = Client::new();

        let secret = MachineSecret {
            client_id: "cid".to_owned(),
            client_secret: "secret".to_owned(),
        };

        let (base, handle) = serve(2, |_, path| {
            assert_eq!(path, "/oauth/v2/token");
            (500, "busy".to_owned())
        });

        let error =
            request_client_credentials_token_with(&client, &base, &secret, 2, Duration::ZERO)
                .await
                .unwrap_err();

        assert!(matches!(error, BootstrapError::Token { .. }));

        handle.join().unwrap();

        let (base, handle) = serve(2, |_, _| {
            static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

            if CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                (500, "busy".to_owned())
            } else {
                (200, json!({"access_token": "token"}).to_string())
            }
        });

        let token =
            request_client_credentials_token_with(&client, &base, &secret, 2, Duration::ZERO)
                .await
                .unwrap();

        assert_eq!(token, "token");

        handle.join().unwrap();
    }

    #[test]
    fn update_env_file_updates_creates_and_reports_io_errors() {
        let directory = std::env::temp_dir().join(format!("cherry-env-{}", Uuid::new_v4()));
        fs::create_dir_all(&directory).unwrap();
        let env_path = directory.join("env");
        let example_path = directory.join("env.example");

        fs::write(&env_path, "KEEP=1\nCHERRY_AUTH_AUDIENCE=old\n").unwrap();
        update_env_file_at(&env_path, &example_path, "aud", "sub").unwrap();
        let updated = fs::read_to_string(&env_path).unwrap();
        assert!(updated.contains("KEEP=1"));
        assert!(updated.contains("CHERRY_AUTH_AUDIENCE=aud"));
        assert!(updated.contains("CHERRY_AUTH_ADMIN_SUBJECT=sub"));

        fs::remove_file(&env_path).unwrap();
        fs::write(&example_path, "FROM_EXAMPLE=1\n").unwrap();
        update_env_file_at(&env_path, &example_path, "aud", "sub").unwrap();
        assert!(
            fs::read_to_string(&env_path)
                .unwrap()
                .starts_with("FROM_EXAMPLE=1\n")
        );

        fs::remove_file(&env_path).unwrap();
        fs::remove_file(&example_path).unwrap();
        assert!(matches!(
            update_env_file_at(&env_path, &example_path, "aud", "sub").unwrap_err(),
            BootstrapError::Io { .. }
        ));

        fs::create_dir_all(&env_path).unwrap();
        assert!(matches!(
            update_env_file_at(&env_path, &example_path, "aud", "sub").unwrap_err(),
            BootstrapError::Io { .. }
        ));

        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn run_inner_bootstraps_service_account_and_writes_env() {
        let directory = std::env::temp_dir().join(format!("cherry-run-{}", Uuid::new_v4()));

        fs::create_dir_all(&directory).unwrap();

        let env_path = directory.join("env");
        let example_path = directory.join("env.example");

        fs::write(&env_path, "KEEP=1\n").unwrap();

        let access_token = token(r#"{"sub":"user-1","aud":"project"}"#);

        let user_searches = std::sync::atomic::AtomicUsize::new(0);

        let (base, handle) = serve(7, move |method, path| match (method, path) {
            ("GET", "/.well-known/openid-configuration") => (200, "{}".to_owned()),
            ("POST", "/management/v1/projects/_search") => (204, String::new()),
            ("POST", "/management/v1/users/_search") => {
                let id = if user_searches.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    "existing-id"
                } else {
                    "admin-id"
                };

                (200, json!({"result": [{"id": id}]}).to_string())
            }
            ("PUT", "/management/v1/users/existing-id/machine") => (200, "{}".to_owned()),
            ("PUT", "/management/v1/users/existing-id/secret") => (
                200,
                r#"{"clientId":"cid","clientSecret":"secret"}"#.to_owned(),
            ),
            ("POST", "/oauth/v2/token") => (200, json!({"access_token": access_token}).to_string()),
            _ => (404, "{}".to_owned()),
        });

        let pat = "p".repeat(64);
        let logs = format!("initializing\n{pat}\nready");
        let missing_pat = directory.join("missing-pat");

        run_inner(
            &Client::new(),
            &base,
            &missing_pat,
            &env_path,
            &example_path,
            move || Ok(logs.clone()),
        )
        .await
        .unwrap();

        handle.join().unwrap();

        let updated = fs::read_to_string(&env_path).unwrap();

        assert!(updated.contains("KEEP=1"));
        assert!(updated.contains("CHERRY_AUTH_AUDIENCE=project"));
        assert!(updated.contains("CHERRY_AUTH_ADMIN_SUBJECT=admin-id"));

        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn load_pat_reports_missing_invalid_and_unwritable_state() {
        let client = Client::new();
        let directory = std::env::temp_dir().join(format!("cherry-pat-errors-{}", Uuid::new_v4()));

        fs::create_dir_all(&directory).unwrap();

        let path = directory.join("pat");

        fs::write(&path, "bad").unwrap();

        let (base, handle) = serve(2, |_, _| (403, "{}".to_owned()));

        let error = load_pat_at(&client, &base, &path, || Ok("b".repeat(64)))
            .await
            .unwrap_err();

        assert!(matches!(error, BootstrapError::MissingPat));

        handle.join().unwrap();

        let blocker = directory.join("blocker");

        fs::write(&blocker, "file").unwrap();

        let nested = blocker.join("nested").join("pat");
        let (base, handle) = serve(1, |_, _| (200, "{}".to_owned()));

        let error = load_pat_at(&client, &base, &nested, || Ok("c".repeat(64)))
            .await
            .unwrap_err();

        assert!(matches!(error, BootstrapError::Io { .. }));

        handle.join().unwrap();

        let unwritable = directory.join("unwritable");

        fs::create_dir_all(&unwritable).unwrap();

        let (base, handle) = serve(1, |_, _| (200, "{}".to_owned()));

        let error = load_pat_at(&client, &base, &unwritable, || Ok("d".repeat(64)))
            .await
            .unwrap_err();

        assert!(matches!(error, BootstrapError::Io { .. }));

        handle.join().unwrap();

        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn token_transport_failures_are_reported() {
        let secret = MachineSecret {
            client_id: "cid".to_owned(),
            client_secret: "secret".to_owned(),
        };

        let error = request_client_credentials_token_with(
            &Client::new(),
            "http://127.0.0.1:1",
            &secret,
            1,
            Duration::ZERO,
        )
        .await
        .unwrap_err();

        assert!(matches!(error, BootstrapError::Token { .. }));
    }
}
