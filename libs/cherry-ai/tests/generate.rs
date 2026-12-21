// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! End-to-end generation tests against a local OpenAI-compatible HTTP stub.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

use cherry_ai::{AiConfig, Error, Output, Request, Tool, generate, has_tool_call};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn ai_config(base_url: String) -> AiConfig {
    AiConfig {
        base_url,
        api_key: "test-key".into(),
        model: "test-model".into(),
        provider_name: "test-provider".into(),
    }
}

fn tool_call(id: &str, name: &str, arguments: &str) -> Value {
    json!({
        "id": id,
        "type": "function",
        "function": { "name": name, "arguments": arguments }
    })
}

fn completion(content: Option<&str>, tool_calls: Value) -> String {
    let mut message = json!({ "content": content });

    if !tool_calls.is_null() {
        message["tool_calls"] = tool_calls;
    }

    json!({ "choices": [{ "message": message }] }).to_string()
}

fn headers_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn read_request(stream: &mut TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];

    loop {
        let read = stream.read(&mut chunk).unwrap();

        if read == 0 {
            return String::new();
        }

        buffer.extend_from_slice(&chunk[..read]);

        let Some(end) = headers_end(&buffer) else {
            continue;
        };

        let headers = String::from_utf8_lossy(&buffer[..end]).to_ascii_lowercase();

        let content_length = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);

        let body_start = end + 4;

        if buffer.len() >= body_start + content_length {
            return String::from_utf8_lossy(&buffer[body_start..body_start + content_length])
                .into_owned();
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        _ => "Error",
    }
}

/// Serve fixed HTTP responses on a local ephemeral port and capture request
/// bodies for assertions.
fn start_provider(responses: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();

    std::thread::spawn(move || {
        for (status, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&mut stream);

            captured.lock().unwrap().push(request);

            let reply = format!(
                "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                reason(status),
                body.len()
            );

            stream.write_all(reply.as_bytes()).unwrap();
            stream.flush().unwrap();
        }
    });

    (format!("http://{address}"), requests)
}

fn json_output() -> Output<Value, serde_json::Error> {
    Output::new("json", json!({ "type": "object" }), |text: &str| {
        serde_json::from_str(text)
    })
}

fn request(
    base_url: String,
    tools: Vec<Tool>,
    stop_when: Option<cherry_ai::StopWhen>,
) -> Request<Value, serde_json::Error> {
    Request {
        ai: ai_config(base_url),
        system: "system prompt".into(),
        prompt: "user prompt".into(),
        tools,
        output: json_output(),
        stop_when,
        max_retries: Some(0),
        max_output_attempts: 1,
        corrective: None,
    }
}

#[tokio::test]
async fn runs_tools_and_feeds_unknown_or_failed_tool_results_back_to_the_model() {
    let (base_url, requests) = start_provider(vec![
        (
            200,
            completion(
                Some("calling tools"),
                json!([
                    tool_call("call_1", "echo", r#"{"message":"hi"}"#),
                    tool_call("call_2", "echo", "not-json"),
                    tool_call("call_3", "fail", "{}"),
                    tool_call("call_4", "missing", "{}")
                ]),
            ),
        ),
        (200, completion(Some(r#"{"ok":true}"#), Value::Null)),
    ]);

    let tools = vec![
        Tool::new("echo", "echo", json!({ "type": "object" }), |args| {
            Ok(format!("echo:{args}"))
        }),
        Tool::new("fail", "fail", json!({ "type": "object" }), |_| {
            Err("boom".into())
        }),
    ];

    let result = generate(request(base_url, tools, None)).await.unwrap();

    assert_eq!(result.output, json!({ "ok": true }));
    assert_eq!(result.text, r#"{"ok":true}"#);
    assert_eq!(result.tool_calls.len(), 4);
    assert_eq!(result.tool_calls[0].name, "echo");
    assert_eq!(result.tool_calls[0].input, json!({ "message": "hi" }));
    assert_eq!(result.tool_calls[1].input, json!("not-json"));

    let requests = requests.lock().unwrap();

    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains(r#""tool_choice":"auto""#));
    assert!(requests[0].contains(r#""thinking":{"type":"disabled"}"#));
    assert!(requests[1].contains("echo:"));
    assert!(requests[1].contains("Error: boom"));
    assert!(requests[1].contains("Error: unknown tool `missing`"));
}

#[tokio::test]
async fn retries_invalid_output_with_the_parser_error_and_can_exhaust_attempts() {
    let (base_url, requests) = start_provider(vec![
        (200, completion(Some("not json"), Value::Null)),
        (200, completion(Some(r#"{"ok":true}"#), Value::Null)),
    ]);

    let mut retry = request(base_url, Vec::new(), None);

    retry.max_retries = None;
    retry.max_output_attempts = 2;
    retry.corrective = Some("try again".into());

    let result = generate(retry).await.unwrap();

    assert_eq!(result.output, json!({ "ok": true }));

    {
        let requests = requests.lock().unwrap();

        assert_eq!(requests.len(), 2);
        assert!(requests[1].contains("try again"));
        assert!(requests[1].contains("Validation error:"));
    }

    let (base_url, requests) =
        start_provider(vec![(200, completion(Some("not json"), Value::Null))]);

    let error = generate(request(base_url, Vec::new(), None))
        .await
        .unwrap_err();

    assert!(matches!(error, Error::NoOutput { attempts: 1, .. }));

    let requests = requests.lock().unwrap();

    assert_eq!(requests.len(), 1);
    assert!(requests[0].contains("FINAL ANSWER"));
}

#[tokio::test]
async fn stop_conditions_end_the_loop_after_a_tool_call() {
    let (base_url, requests) = start_provider(vec![(
        200,
        completion(
            Some(r#"{"stopped":true}"#),
            json!([tool_call("call_1", "echo", "{}")]),
        ),
    )]);

    let tools = vec![Tool::new(
        "echo",
        "echo",
        json!({ "type": "object" }),
        |args| Ok(format!("echo:{args}")),
    )];

    let result = generate(request(base_url, tools, Some(has_tool_call("echo"))))
        .await
        .unwrap();

    assert_eq!(result.output, json!({ "stopped": true }));
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn surfaces_provider_http_and_envelope_errors() {
    let (base_url, requests) = start_provider(vec![
        (500, json!({ "error": { "message": "boom" } }).to_string()),
        (502, "bad gateway".into()),
    ]);

    let error = generate(request(base_url.clone(), Vec::new(), None))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        Error::Provider(message)
            if message.contains("provider returned 500") && message.contains("boom")
    ));

    let error = generate(request(base_url, Vec::new(), None))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        Error::Provider(message) if message.contains("bad gateway")
    ));

    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn retries_one_transient_provider_failure() {
    let (base_url, requests) = start_provider(vec![
        (
            429,
            json!({ "error": { "message": "slow down" } }).to_string(),
        ),
        (200, completion(Some(r#"{"ok":true}"#), Value::Null)),
    ]);

    let mut retry = request(base_url, Vec::new(), None);
    retry.max_retries = Some(1);

    let result = generate(retry).await.unwrap();

    assert_eq!(result.output, json!({ "ok": true }));
    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn surfaces_malformed_provider_responses() {
    let (base_url, requests) = start_provider(vec![
        (200, "not json".into()),
        (
            200,
            json!({ "error": { "message": "remote refused" } }).to_string(),
        ),
        (200, json!({ "choices": [] }).to_string()),
    ]);

    let error = generate(request(base_url.clone(), Vec::new(), None))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        Error::Provider(message) if message.contains("invalid provider response")
    ));

    let error = generate(request(base_url.clone(), Vec::new(), None))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        Error::Provider(message) if message == "remote refused"
    ));

    let error = generate(request(base_url, Vec::new(), None))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        Error::Provider(message) if message.contains("no choices")
    ));

    assert_eq!(requests.lock().unwrap().len(), 3);
}
