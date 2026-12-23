// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Bootstrap the local development mail path.
//!
//! The local stack captures outgoing mail in Mailpit. This module points
//! Zitadel's SMTP provider at that container using the first-instance PAT saved
//! by the auth bootstrap. It is intentionally separate from auth bootstrap so
//! mail delivery remains its own infrastructure concern.

use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::time::Duration;
use thiserror::Error;

/// Zitadel issuer used by the local Compose stack.
const ISSUER: &str = "http://localhost:8080";

/// Base URL for Zitadel API calls from the current environment (for example,
/// the container-facing Traefik service).
fn api_base() -> String {
    std::env::var("CHERRY_AUTH_API_URL").unwrap_or_else(|_| ISSUER.to_owned())
}

/// Persisted first-instance provisioning PAT shared with the auth bootstrap.
const PAT_STATE_PATH: &str = ".auth/pat";
/// SMTP host of the local Mailpit container, on the shared Compose network.
const SMTP_HOST: &str = "mailpit:1025";
/// Sender address used by local Zitadel emails.
const SMTP_SENDER_ADDRESS: &str = "noreply@cherry.localhost";
/// Sender display name used by local Zitadel emails.
const SMTP_SENDER_NAME: &str = "Cherry";
/// Description of the local SMTP provider.
const SMTP_DESCRIPTION: &str = "Local Mailpit email capture";

/// Errors produced while bootstrapping local mail delivery.
#[derive(Debug, Error)]
pub enum BootstrapError {
    /// The saved first-instance PAT could not be read.
    #[error("could not read the Zitadel PAT at {path}: {source}")]
    Pat {
        /// Path that failed.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The saved first-instance PAT is empty.
    #[error("empty Zitadel PAT at {0}; run 'mise run auth:up' first")]
    EmptyPat(String),
    /// The Admin API returned a non-success status.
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
    /// JSON from Zitadel could not be decoded.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

/// Ensure the local Zitadel instance has an active SMTP provider pointing at Mailpit.
///
/// # Errors
///
/// Returns [`BootstrapError`] when the saved PAT is missing, the Admin API
/// request fails, or Zitadel's response cannot be decoded.
pub async fn run() -> Result<(), BootstrapError> {
    run_at(PAT_STATE_PATH).await
}

async fn run_at(pat_path: &str) -> Result<(), BootstrapError> {
    let client = Client::builder().timeout(Duration::from_secs(15)).build()?;
    let base = api_base();
    let pat = read_pat(pat_path)?;

    run_with(&client, &base, &pat).await
}

async fn run_with(client: &Client, base: &str, pat: &str) -> Result<(), BootstrapError> {
    ensure_local_smtp(client, base, pat).await?;

    tracing::info!(host = SMTP_HOST, "local mail bootstrap complete");

    Ok(())
}

/// Read the PAT saved by the auth bootstrap.
fn read_pat(path: &str) -> Result<String, BootstrapError> {
    let pat = fs::read_to_string(path).map_err(|source| BootstrapError::Pat {
        path: path.to_owned(),
        source,
    })?;

    let pat = pat.trim();

    if pat.is_empty() {
        return Err(BootstrapError::EmptyPat(path.to_owned()));
    }

    Ok(pat.to_owned())
}

/// Ensure the local Zitadel instance has an SMTP provider pointing at Mailpit.
///
/// The provider is only added when none exists; Zitadel persists it in its
/// database, so repeated bootstrap runs are no-ops.
async fn ensure_local_smtp(client: &Client, base: &str, pat: &str) -> Result<(), BootstrapError> {
    let existing = api(
        client,
        base,
        pat,
        "/admin/v1/email/_search",
        Some(&json!({})),
    )
    .await?;

    let existing: EmailProvidersResponse = serde_json::from_value(existing)?;

    if let Some(provider) = existing.result.first() {
        if provider.state != "EMAIL_PROVIDER_ACTIVE" {
            activate_email_provider(client, base, pat, &provider.id).await?;
        }

        return Ok(());
    }

    let body = json!({
        "senderAddress": SMTP_SENDER_ADDRESS,
        "senderName": SMTP_SENDER_NAME,
        "tls": false,
        "host": SMTP_HOST,
        "description": SMTP_DESCRIPTION,
        "none": {},
    });

    let created = api(client, base, pat, "/admin/v1/email/smtp", Some(&body)).await?;
    let created: CreatedEmailProvider = serde_json::from_value(created)?;

    activate_email_provider(client, base, pat, &created.id).await?;

    tracing::info!(
        provider_id = %created.id,
        host = SMTP_HOST,
        "local SMTP email provider configured and activated"
    );

    Ok(())
}

/// Activate an email provider so Zitadel uses it for notifications.
async fn activate_email_provider(
    client: &Client,
    base: &str,
    pat: &str,
    provider_id: &str,
) -> Result<(), BootstrapError> {
    let path = format!("/admin/v1/email/{provider_id}/_activate");

    api(client, base, pat, &path, None).await?;

    tracing::info!(provider_id = %provider_id, "local SMTP email provider activated");

    Ok(())
}

/// Send a POST request to the Zitadel Admin API with PAT auth and return JSON.
async fn api(
    client: &Client,
    base: &str,
    pat: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, BootstrapError> {
    let mut request = client.post(format!("{base}{path}")).bearer_auth(pat);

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

/// Shape of an Admin API email-provider search result.
#[derive(Debug, Deserialize)]
struct EmailProvidersResponse {
    #[serde(default)]
    result: Vec<EmailProviderSummary>,
}

/// Minimal email-provider summary needed to activate an existing provider.
#[derive(Debug, Deserialize)]
struct EmailProviderSummary {
    id: String,
    #[serde(default)]
    state: String,
}

/// Generated id of a newly created email provider.
#[derive(Debug, Deserialize)]
struct CreatedEmailProvider {
    id: String,
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn serve<F>(requests: usize, handler: F) -> (String, thread::JoinHandle<()>)
    where
        F: Fn(&str) -> (u16, String) + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();

        let handle = thread::spawn(move || {
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let path = read_request(&mut stream);
                let (status, body) = handler(&path);
                write_response(&mut stream, status, &body);
            }
        });

        (format!("http://{address}"), handle)
    }

    fn read_request(stream: &mut std::net::TcpStream) -> String {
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

        String::from_utf8_lossy(&buffer)
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_owned()
    }

    fn write_response(stream: &mut std::net::TcpStream, status: u16, body: &str) {
        write!(
            stream,
            "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();

        stream.flush().unwrap();
    }

    #[test]
    fn reads_pat_and_reports_missing_or_empty_files() {
        let path = std::env::temp_dir().join(format!("cherry-mail-{}", uuid::Uuid::new_v4()));
        let path_text = path.to_string_lossy().into_owned();

        assert!(matches!(
            read_pat(&path_text),
            Err(BootstrapError::Pat { .. })
        ));

        fs::write(&path, "  token\n").unwrap();

        assert_eq!(read_pat(&path_text).unwrap(), "token");

        fs::write(&path, " \n").unwrap();

        assert!(matches!(
            read_pat(&path_text),
            Err(BootstrapError::EmptyPat(_))
        ));

        fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn existing_provider_is_a_noop_when_active_and_activated_when_inactive() {
        let client = Client::new();

        let (base, handle) = serve(1, |_| {
            (
                200,
                r#"{"result":[{"id":"p1","state":"EMAIL_PROVIDER_ACTIVE"}]}"#.to_owned(),
            )
        });

        ensure_local_smtp(&client, &base, "pat").await.unwrap();

        handle.join().unwrap();

        let (base, handle) = serve(2, |path| {
            if path.ends_with("/_search") {
                (
                    200,
                    r#"{"result":[{"id":"p1","state":"EMAIL_PROVIDER_INACTIVE"}]}"#.to_owned(),
                )
            } else {
                assert_eq!(path, "/admin/v1/email/p1/_activate");
                (200, "{}".to_owned())
            }
        });

        ensure_local_smtp(&client, &base, "pat").await.unwrap();

        handle.join().unwrap();
    }

    #[tokio::test]
    async fn missing_provider_is_created_and_activated_and_api_errors_propagate() {
        let client = Client::new();

        let (base, handle) = serve(3, |path| match path {
            "/admin/v1/email/_search" => (200, r#"{"result":[]}"#.to_owned()),
            "/admin/v1/email/smtp" => (200, r#"{"id":"new-id"}"#.to_owned()),
            "/admin/v1/email/new-id/_activate" => (200, "{}".to_owned()),
            _ => (404, "{}".to_owned()),
        });

        ensure_local_smtp(&client, &base, "pat").await.unwrap();

        handle.join().unwrap();

        let (base, handle) = serve(1, |_| (403, "forbidden".to_owned()));

        let error = api(&client, &base, "pat", "/admin/v1/email/_search", None)
            .await
            .unwrap_err();

        handle.join().unwrap();

        assert!(matches!(
            error,
            BootstrapError::Api {
                status: StatusCode::FORBIDDEN,
                ..
            }
        ));
    }
    #[tokio::test]
    async fn run_with_configures_mail_and_invalid_responses_are_reported() {
        let client = Client::new();

        let (base, handle) = serve(1, |_| {
            (
                200,
                r#"{"result":[{"id":"p1","state":"EMAIL_PROVIDER_ACTIVE"}]}"#.to_owned(),
            )
        });

        run_with(&client, &base, "pat").await.unwrap();

        handle.join().unwrap();

        let (base, handle) = serve(1, |_| (200, "not json".to_owned()));
        let error = ensure_local_smtp(&client, &base, "pat").await.unwrap_err();

        handle.join().unwrap();

        assert!(matches!(error, BootstrapError::Json(_)));

        let (base, handle) = serve(2, |path| {
            if path.ends_with("/_search") {
                (
                    200,
                    r#"{"result":[{"id":"p1","state":"EMAIL_PROVIDER_INACTIVE"}]}"#.to_owned(),
                )
            } else {
                (500, "activation failed".to_owned())
            }
        });

        let error = ensure_local_smtp(&client, &base, "pat").await.unwrap_err();

        handle.join().unwrap();

        assert!(matches!(error, BootstrapError::Api { .. }));

        let (base, handle) = serve(2, |path| {
            if path.ends_with("/_search") {
                (200, r#"{"result":[]}"#.to_owned())
            } else {
                (200, r#"{"unexpected":true}"#.to_owned())
            }
        });

        let error = ensure_local_smtp(&client, &base, "pat").await.unwrap_err();

        handle.join().unwrap();

        assert!(matches!(error, BootstrapError::Json(_)));

        let error = ensure_local_smtp(&client, "http://127.0.0.1:1", "pat")
            .await
            .unwrap_err();

        assert!(matches!(error, BootstrapError::Http(_)));
    }

    #[tokio::test]
    async fn run_at_reports_a_missing_pat() {
        let error = run_at("/nonexistent/cherry-pat").await.unwrap_err();
        assert!(matches!(error, BootstrapError::Pat { .. }));
    }
}
