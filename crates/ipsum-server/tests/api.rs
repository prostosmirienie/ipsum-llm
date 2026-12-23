//! In-process tests of the HTTP API. Names start with the requirement they prove.
#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode},
};
use clap::Parser;
use http_body_util::BodyExt;
use ipsum_server::{ApiKey, AppState, Console, config::Cli, router};
use serde_json::{Value, json};
use tower::ServiceExt;

const KEY: &str = "sk-ipsum-integration-test";
const PASSWORD: &str = "integration-test-password";

/// Builds the app without delays unless `extra` sets them.
fn app_with(extra: &[&str]) -> Router {
    let mut args = vec!["ipsum-llm"];
    if !extra.contains(&"--ttft-ms") {
        args.extend(["--ttft-ms", "0", "--tokens-per-second", "0"]);
    }
    args.extend(extra);
    let config = Cli::try_parse_from(args).ok().unwrap().config;
    router(AppState::new(
        config,
        ApiKey::from_plaintext("Startup key", KEY),
        Console::new("admin", PASSWORD),
    ))
}

fn request(method: &str, path: &str, key: Option<&str>, body: String) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(key) = key {
        builder = builder.header("authorization", format!("Bearer {key}"));
    }
    builder.body(Body::from(body)).unwrap()
}

async fn chat(app: &Router, body: Value) -> (StatusCode, HeaderMap, String) {
    let request = request("POST", "/v1/chat/completions", Some(KEY), body.to_string());
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    (
        parts.status,
        parts.headers,
        String::from_utf8(bytes.to_vec()).unwrap(),
    )
}

fn hello(extra: Value) -> Value {
    let mut body = json!({ "model": "lorem-1", "messages": [{ "role": "user", "content": "Hi" }] });
    body.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    body
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn events(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .collect()
}

#[tokio::test]
async fn fr01_returns_a_completion() {
    let (status, headers, body) = chat(&app_with(&[]), hello(json!({}))).await;
    let body = parse(&body);
    assert_eq!(status, StatusCode::OK);
    assert!(headers.contains_key("x-request-id"));
    assert_eq!(body["object"], "chat.completion");
    assert_eq!(body["choices"][0]["finish_reason"], "stop");
    let text = body["choices"][0]["message"]["content"].as_str().unwrap();
    assert!(text.starts_with("Lorem ipsum"));
    assert_eq!(
        body["usage"]["completion_tokens"],
        ipsum_core::count_tokens(text)
    );
}

#[tokio::test]
async fn fr02_fr03_streams_role_content_finish_usage_done() {
    let options = json!({ "stream": true, "seed": 7, "stream_options": { "include_usage": true } });
    let (_, headers, body) = chat(&app_with(&[]), hello(options)).await;
    assert_eq!(headers["content-type"], "text/event-stream");
    let events = events(&body);
    assert_eq!(*events.last().unwrap(), "[DONE]");
    let chunks: Vec<_> = events[..events.len() - 1]
        .iter()
        .map(|event| parse(event))
        .collect();

    assert_eq!(chunks[0]["choices"][0]["delta"]["role"], "assistant");
    assert_eq!(chunks[0]["usage"], Value::Null);
    assert!(chunks[0].as_object().unwrap().contains_key("usage"));
    assert_eq!(
        chunks[chunks.len() - 2]["choices"][0]["finish_reason"],
        "stop"
    );
    let usage = chunks.last().unwrap();
    assert_eq!(usage["choices"], json!([]));
    assert_eq!(usage["usage"]["completion_tokens"], chunks.len() - 3);

    let streamed: String = chunks
        .iter()
        .filter_map(|c| c["choices"][0]["delta"]["content"].as_str())
        .collect();
    let (_, _, whole) = chat(&app_with(&[]), hello(json!({ "seed": 7 }))).await;
    assert_eq!(parse(&whole)["choices"][0]["message"]["content"], streamed);
}

#[tokio::test]
async fn fr04_caps_output_and_prefers_the_new_parameter() {
    let limits = json!({ "max_completion_tokens": 5, "max_tokens": 9 });
    let (_, _, body) = chat(&app_with(&[]), hello(limits)).await;
    let body = parse(&body);
    assert_eq!(body["usage"]["completion_tokens"], 5);
    assert_eq!(body["choices"][0]["finish_reason"], "length");
}

#[tokio::test]
async fn fr05_text_varies_without_a_seed() {
    let app = app_with(&[]);
    let (_, _, first) = chat(&app, hello(json!({}))).await;
    let (_, _, second) = chat(&app, hello(json!({}))).await;
    assert_ne!(parse(&first)["choices"], parse(&second)["choices"]);
}

#[tokio::test]
async fn fr06_dropped_stream_frees_its_slot() {
    let app = app_with(&["--max-concurrent", "1"]);
    let body = hello(json!({ "stream": true })).to_string();
    let open = app
        .clone()
        .oneshot(request("POST", "/v1/chat/completions", Some(KEY), body))
        .await
        .unwrap();
    assert_eq!(
        chat(&app, hello(json!({}))).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    drop(open);
    assert_eq!(chat(&app, hello(json!({}))).await.0, StatusCode::OK);
}

#[tokio::test]
async fn fr07_names_ignored_parameters_safely() {
    let extra = json!({ "temperature": 0.5, "tools": [], "bad\r\nname": 1 });
    let (status, headers, _) = chat(&app_with(&[]), hello(extra)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["x-ipsum-ignored-params"], "temperature, tools");
}

#[tokio::test]
async fn fr08_rejects_what_it_cannot_honour() {
    let image = json!([{ "role": "user", "content": [{ "type": "image_url" }] }]);
    for (extra, param) in [
        (json!({ "n": 2 }), "n"),
        (
            json!({ "response_format": { "type": "json_object" } }),
            "response_format",
        ),
        (json!({ "messages": image }), "messages"),
        (json!({ "messages": [] }), "messages"),
        (json!({ "max_tokens": 0 }), "max_tokens"),
    ] {
        let (status, _, body) = chat(&app_with(&[]), hello(extra)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{param}");
        assert_eq!(parse(&body)["error"]["param"], param);
    }
}

#[tokio::test]
async fn fr09_lists_models_and_rejects_unknown_ones() {
    let app = app_with(&[]);
    let get = |path| {
        app.clone()
            .oneshot(request("GET", path, Some(KEY), String::new()))
    };
    let list = get("/v1/models")
        .await
        .unwrap()
        .into_body()
        .collect()
        .await
        .unwrap();
    assert_eq!(
        parse(std::str::from_utf8(&list.to_bytes()).unwrap())["data"][0]["id"],
        "lorem-1"
    );
    assert_eq!(
        get("/v1/models/lorem-1").await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(
        get("/v1/models/gpt-x").await.unwrap().status(),
        StatusCode::NOT_FOUND
    );

    let (status, _, body) = chat(&app, hello(json!({ "model": "gpt-x" }))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(parse(&body)["error"]["code"], "model_not_found");
}

#[tokio::test]
async fn fr11_every_v1_url_needs_the_key() {
    let app = app_with(&[]);
    for path in ["/v1/models", "/v1/chat/completions", "/v1/unknown"] {
        for key in [None, Some("sk-ipsum-wrong-key-000")] {
            let response = app
                .clone()
                .oneshot(request("GET", path, key, String::new()))
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{path} {key:?}"
            );
            assert!(response.headers().contains_key("x-ipsum-learn"));
        }
    }
}

#[tokio::test]
async fn fr17_failure_models_fail_as_named() {
    let app = app_with(&[]);
    for (model, expected) in [
        ("lorem-1-rate-limited", [429, 429, 429]),
        ("lorem-1-server-error", [500, 500, 500]),
        ("lorem-1-overloaded", [503, 503, 503]),
        ("lorem-1-flaky", [500, 500, 200]),
    ] {
        for status in expected {
            let (actual, headers, _) = chat(&app, hello(json!({ "model": model }))).await;
            assert_eq!(actual.as_u16(), status, "{model}");
            assert_eq!(
                headers.contains_key("retry-after"),
                matches!(status, 429 | 503)
            );
            assert_eq!(headers.contains_key("x-ipsum-learn"), status != 200);
        }
    }
}

#[tokio::test]
async fn fr17_disconnect_breaks_the_body() {
    for stream in [true, false] {
        let body = hello(json!({ "model": "lorem-1-disconnect", "stream": stream })).to_string();
        let response = app_with(&[])
            .oneshot(request("POST", "/v1/chat/completions", Some(KEY), body))
            .await
            .unwrap();
        assert!(response.into_body().collect().await.is_err());
    }
}

#[tokio::test(start_paused = true)]
async fn fr17_fr18_delays_are_applied() {
    let app = app_with(&["--ttft-ms", "500", "--tokens-per-second", "10"]);
    for (model, stream, millis) in [
        ("lorem-1", false, 1_000),
        ("lorem-1", true, 1_000),
        ("lorem-1-slow", true, 11_000),
    ] {
        let started = tokio::time::Instant::now();
        chat(
            &app,
            hello(json!({ "model": model, "stream": stream, "max_tokens": 5 })),
        )
        .await;
        let elapsed = started.elapsed().as_millis();
        assert!(
            (millis..millis + 50).contains(&elapsed),
            "{model}: {elapsed} ms"
        );
    }
}

#[tokio::test]
async fn fr19_errors_share_one_shape() {
    let app = app_with(&[]);
    let too_big = " ".repeat(1024 * 1024 + 1);
    for (method, path, body, status) in [
        ("POST", "/v1/chat/completions", "{", 400),
        ("POST", "/v1/chat/completions", too_big.as_str(), 413),
        ("GET", "/v1/chat/completions", "", 405),
        ("GET", "/nowhere", "", 404),
    ] {
        let request = request(method, path, Some(KEY), body.to_owned());
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status().as_u16(), status);
        assert!(response.headers().contains_key("x-request-id"));
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let error: Value = serde_json::from_slice(&bytes).unwrap();
        for field in ["message", "type", "param", "code"] {
            assert!(
                error["error"].as_object().unwrap().contains_key(field),
                "{status} {field}"
            );
        }
    }
}

#[tokio::test]
async fn fr21_health_needs_no_key() {
    let response = app_with(&[])
        .oneshot(request("GET", "/healthz", None, String::new()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

/// Needs a real socket: without delays, a failing body can discard buffered chunks.
#[tokio::test]
async fn fr17_disconnect_sends_the_first_chunks_even_without_delays() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, app_with(&[])).into_future());

    let body = hello(json!({ "model": "lorem-1-disconnect", "stream": true })).to_string();
    let head = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {KEY}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
    socket.write_all((head + &body).as_bytes()).await.unwrap();
    let mut received = String::new();
    socket.read_to_string(&mut received).await.unwrap();

    assert!(received.starts_with("HTTP/1.1 200"), "{received:?}");
    assert!(received.contains("Lorem"));
    assert!(!received.contains("[DONE]"));
}
