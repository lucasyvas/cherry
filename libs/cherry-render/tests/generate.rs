// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Generation integration: drive [`Cherry::generate_text`] through a real
//! tool-calling loop against a local OpenAI-compatible stub and the migrated
//! test database.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

use cherry_render::{AiConfig, Catalog, Cherry, Dialect, Error, GenerateArgs};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

/// The app-role connection URL, assembled from the process environment.
fn database_url() -> secrecy::SecretString {
    format!(
        "postgres://{}:{}@{}:{}/{}",
        std::env::var("CHERRY_PG_USERNAME").expect("CHERRY_PG_USERNAME"),
        std::env::var("CHERRY_PG_PASSWORD").expect("CHERRY_PG_PASSWORD"),
        std::env::var("CHERRY_PG_HOST").expect("CHERRY_PG_HOST"),
        std::env::var("CHERRY_PG_PORT").expect("CHERRY_PG_PORT"),
        std::env::var("CHERRY_PG_DATABASE").expect("CHERRY_PG_DATABASE"),
    )
    .into()
}

/// An A2UI catalog with `screen`, `text`, and `filter`.
fn catalog() -> Catalog {
    Catalog::parse(&json!({
        "protocolVersion": "1.0",
        "catalogId": "urn:cherry:catalog:test",
        "components": {
            "screen": {
                "type": "object",
                "allowedParents": ["Surface"],
                "properties": {
                    "component": { "const": "screen" },
                    "children": { "$ref": "https://a2ui.org/specification/v1_0/common_types.json#/$defs/ChildList" }
                },
                "required": ["component"],
                "additionalProperties": false
            },
            "text": {
                "type": "object",
                "properties": {
                    "component": { "const": "text" },
                    "text": { "$ref": "https://a2ui.org/specification/v1_0/common_types.json#/$defs/DynamicString" }
                },
                "required": ["component", "text"],
                "additionalProperties": false
            },
            "filter": {
                "type": "object",
                "properties": {
                    "component": { "const": "filter" },
                    "param": { "type": "string" },
                    "label": { "$ref": "https://a2ui.org/specification/v1_0/common_types.json#/$defs/DynamicString" },
                    "value": { "$ref": "https://a2ui.org/specification/v1_0/common_types.json#/$defs/DynamicString" },
                    "action": { "$ref": "https://a2ui.org/specification/v1_0/common_types.json#/$defs/Action" }
                },
                "required": ["component", "param", "label"],
                "additionalProperties": false
            }
        },
        "metadata": {
            "extensions": {
                "cherryQueryParams": {
                    "search": { "description": "search", "type": "string", "default": "" }
                }
            }
        }
    }))
    .expect("catalog")
}

fn ai_config(base_url: String) -> AiConfig {
    AiConfig {
        base_url,
        api_key: "test-key".into(),
        model: "test-model".into(),
        provider_name: "test-provider".into(),
    }
}

fn tool_call(id: &str, name: &str, arguments: Value) -> Value {
    json!({
        "id": id,
        "type": "function",
        "function": {
            "name": name,
            "arguments": arguments.to_string()
        }
    })
}

fn completion(content: Option<&str>, tool_calls: Value) -> Value {
    let mut message = json!({ "content": content });

    if !tool_calls.is_null() {
        message["tool_calls"] = tool_calls;
    }

    json!({ "choices": [{ "message": message }] })
}

fn headers_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn read_request(stream: &mut TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];

    loop {
        let read = stream.read(&mut chunk).unwrap();

        if read == 0 {
            return;
        }

        buffer.extend_from_slice(&chunk[..read]);

        let Some(headers_end) = headers_end(&buffer) else {
            continue;
        };

        let headers = String::from_utf8_lossy(&buffer[..headers_end]).to_ascii_lowercase();

        let content_length = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);

        if buffer.len() >= headers_end + 4 + content_length {
            return;
        }
    }
}

/// Serve fixed completion responses on a local ephemeral port.
fn start_provider(responses: Vec<Value>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();

    std::thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();

            read_request(&mut stream);

            let body = response.to_string();

            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );

            stream.write_all(reply.as_bytes()).unwrap();
            stream.flush().unwrap();
        }
    });

    format!("http://{address}")
}

fn surface() -> String {
    json!({
        "components": [
            { "id": "root", "component": "screen", "children": ["message"] },
            {
                "id": "message",
                "component": "text",
                "text": { "@path": "/data/message" }
            }
        ]
    })
    .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn generates_a_surface_through_the_real_tool_loop() {
    let sql = "SELECT json_build_object('message', 'hi')::text";

    let base_url = start_provider(vec![
        completion(
            None,
            json!([
                tool_call("call_1", "get_db_schema", json!({})),
                tool_call("call_2", "get_ui_components_index", json!({})),
                tool_call("call_3", "get_ui_component", json!({ "name": "screen" })),
                tool_call("call_4", "get_ui_component", json!({ "name": "missing" })),
                tool_call("call_5", "query_db", json!({ "sql": sql }))
            ]),
        ),
        completion(Some(&surface()), Value::Null),
    ]);

    let cherry = Cherry::builder().ai(ai_config(base_url)).build().unwrap();

    let view = cherry
        .generate_text(
            "show a message",
            GenerateArgs {
                dialect: Dialect::Postgres,
                database_url: database_url(),
                schema: "public".into(),
                components: catalog(),
                ai: None,
            },
        )
        .await
        .unwrap();

    assert_eq!(view.query, sql);
    assert_eq!(view.layout.components.len(), 2);
    assert_eq!(view.layout.components[0]["id"], "root");
}

#[tokio::test(flavor = "multi_thread")]
async fn retries_an_invalid_answer_with_the_corrective_message() {
    let sql = "SELECT json_build_object('message', 'hi')::text";
    let fenced = format!("```json\n{}\n```", surface());

    let base_url = start_provider(vec![
        completion(
            None,
            json!([tool_call("call_1", "query_db", json!({ "sql": sql }))]),
        ),
        completion(Some(&fenced), Value::Null),
        completion(Some(&surface()), Value::Null),
    ]);

    let cherry = Cherry::builder()
        .ai(ai_config("http://127.0.0.1:1".into()))
        .max_attempts(2)
        .build()
        .unwrap();

    let view = cherry
        .generate_text(
            "show a message",
            GenerateArgs {
                dialect: Dialect::Postgres,
                database_url: database_url(),
                schema: "public".into(),
                components: catalog(),
                ai: Some(ai_config(base_url)),
            },
        )
        .await
        .unwrap();

    assert_eq!(view.query, sql);
    assert_eq!(view.layout.components.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_filter_that_the_winning_query_does_not_bind() {
    let sql = "SELECT json_build_object('message', 'hi')::text";
    let filtered = json!({
        "components": [
            { "id": "root", "component": "screen", "children": ["f"] },
            { "id": "f", "component": "filter", "param": "search", "label": "Search" }
        ]
    })
    .to_string();

    let base_url = start_provider(vec![
        completion(
            None,
            json!([tool_call("call_1", "query_db", json!({ "sql": sql }))]),
        ),
        completion(Some(&filtered), Value::Null),
    ]);

    let cherry = Cherry::builder().ai(ai_config(base_url)).build().unwrap();

    let error = cherry
        .generate_text(
            "show a filtered message",
            GenerateArgs {
                dialect: Dialect::Postgres,
                database_url: database_url(),
                schema: "public".into(),
                components: catalog(),
                ai: None,
            },
        )
        .await
        .unwrap_err();

    assert!(matches!(error, Error::UnboundParam { param } if param == "search"));
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_surface_binding_missing_from_the_query_result() {
    let sql = "SELECT json_build_object('message', 'hi')::text";

    let invalid_binding = json!({
        "components": [
            { "id": "root", "component": "screen", "children": ["message"] },
            {
                "id": "message",
                "component": "text",
                "text": { "@path": "/data/missing" }
            }
        ]
    })
    .to_string();

    let base_url = start_provider(vec![
        completion(
            None,
            json!([tool_call("call_1", "query_db", json!({ "sql": sql }))]),
        ),
        completion(Some(&invalid_binding), Value::Null),
    ]);

    let cherry = Cherry::builder().ai(ai_config(base_url)).build().unwrap();

    let error = cherry
        .generate_text(
            "show a message",
            GenerateArgs {
                dialect: Dialect::Postgres,
                database_url: database_url(),
                schema: "public".into(),
                components: catalog(),
                ai: None,
            },
        )
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        Error::InvalidBinding { detail } if detail.contains("/data/missing")
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_winning_query_that_fails_to_execute() {
    let sql = "SELECT * FROM cherry.missing_table_for_generate_test";

    let base_url = start_provider(vec![
        completion(
            None,
            json!([tool_call("call_1", "query_db", json!({ "sql": sql }))]),
        ),
        completion(Some(&surface()), Value::Null),
    ]);

    let cherry = Cherry::builder().ai(ai_config(base_url)).build().unwrap();

    let error = cherry
        .generate_text(
            "show a message",
            GenerateArgs {
                dialect: Dialect::Postgres,
                database_url: database_url(),
                schema: "public".into(),
                components: catalog(),
                ai: None,
            },
        )
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Query(_)));
}
