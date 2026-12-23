//! In-process tests of the console. Names start with the requirement they prove.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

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

fn app() -> Router {
    let args = ["ipsum-llm", "--ttft-ms", "0", "--tokens-per-second", "0"];
    let config = Cli::try_parse_from(args).ok().unwrap().config;
    router(AppState::new(
        config,
        ApiKey::from_plaintext("Startup key", KEY),
        Console::new("admin", PASSWORD),
    ))
}

async fn send(
    app: &Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let body = match body {
        Some(body) => {
            request = request.header("content-type", "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (parts.status, parts.headers, body)
}

async fn try_login(app: &Router, user: &str, password: &str) -> (StatusCode, HeaderMap, Value) {
    let body = json!({ "username": user, "password": password });
    send(app, "POST", "/console/login", None, Some(body)).await
}

async fn log_in(app: &Router) -> String {
    let (status, _, body) = try_login(app, "admin", PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    body["access_token"].as_str().unwrap().to_owned()
}

async fn create_key(app: &Router, token: &str, name: &str) -> Value {
    let body = Some(json!({ "name": name }));
    let (status, _, body) = send(app, "POST", "/console/keys", Some(token), body).await;
    assert_eq!(status, StatusCode::CREATED);
    body
}

async fn api_status(app: &Router, key: &str) -> StatusCode {
    send(app, "GET", "/v1/models", Some(key), None).await.0
}

#[tokio::test]
async fn fr13_login_returns_a_short_lived_token() {
    let (status, headers, body) = try_login(&app(), "admin", PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(body["token_type"], "Bearer");
    assert_eq!(body["expires_in"], 900);
}

#[tokio::test]
async fn fr13_wrong_user_and_wrong_password_look_the_same() {
    let app = app();
    let (user_status, headers, wrong_user) = try_login(&app, "root", PASSWORD).await;
    let (password_status, _, wrong_password) = try_login(&app, "admin", "wrong").await;
    assert_eq!(user_status, StatusCode::UNAUTHORIZED);
    assert_eq!(password_status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_user, wrong_password);
    assert!(headers.contains_key("x-ipsum-learn"));
}

#[tokio::test]
async fn fr13_login_requires_a_json_content_type() {
    let request = Request::post("/console/login")
        .header("content-type", "text/plain")
        .body(Body::from(
            json!({ "username": "admin", "password": PASSWORD }).to_string(),
        ))
        .unwrap();
    let response = app().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn fr14_key_works_until_revoked() {
    let app = app();
    let token = log_in(&app).await;
    let created = create_key(&app, &token, " my chatbot ").await;
    let key = created["key"].as_str().unwrap();
    assert_eq!(created["name"], "my chatbot");
    assert_eq!(api_status(&app, key).await, StatusCode::OK);

    let (_, _, list) = send(&app, "GET", "/console/keys", Some(&token), None).await;
    assert_eq!(list["data"].as_array().unwrap().len(), 2);
    assert!(
        !list.to_string().contains(key),
        "the full key is shown only once"
    );

    let path = format!("/console/keys/{}", created["id"].as_str().unwrap());
    let (status, _, _) = send(&app, "DELETE", &path, Some(&token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(api_status(&app, key).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        api_status(&app, KEY).await,
        StatusCode::OK,
        "other keys keep working"
    );

    let (status, _, _) = send(&app, "DELETE", &path, Some(&token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn fr14_startup_key_can_be_revoked() {
    let app = app();
    let token = log_in(&app).await;
    let (_, _, list) = send(&app, "GET", "/console/keys", Some(&token), None).await;
    let path = format!("/console/keys/{}", list["data"][0]["id"].as_str().unwrap());
    send(&app, "DELETE", &path, Some(&token), None).await;
    assert_eq!(api_status(&app, KEY).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn fr14_keys_and_console_tokens_are_not_interchangeable() {
    let app = app();
    let token = log_in(&app).await;
    assert_eq!(api_status(&app, &token).await, StatusCode::UNAUTHORIZED);
    for (method, path) in [
        ("GET", "/console/keys"),
        ("POST", "/console/keys"),
        ("DELETE", "/console/keys/key_1"),
    ] {
        for token in [None, Some(KEY), Some("not.a.token")] {
            let (status, _, body) = send(&app, method, path, token, None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
            assert_eq!(body["error"]["code"], "invalid_session");
        }
    }
}

#[tokio::test]
async fn fr14_rejects_unusable_names() {
    let app = app();
    let token = log_in(&app).await;
    for name in [
        String::new(),
        "  ".into(),
        "two\nlines".into(),
        "x".repeat(65),
    ] {
        let body = Some(json!({ "name": name }));
        let (status, _, body) = send(&app, "POST", "/console/keys", Some(&token), body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name:?}");
        assert_eq!(body["error"]["param"], "name");
    }
}

#[tokio::test]
async fn fr17_flaky_model_counts_per_key() {
    let app = app();
    let token = log_in(&app).await;
    let second = create_key(&app, &token, "second").await;
    let body =
        json!({ "model": "lorem-1-flaky", "messages": [{ "role": "user", "content": "Hi" }] });
    for key in [KEY, second["key"].as_str().unwrap()] {
        for expected in [500, 500, 200] {
            let body = Some(body.clone());
            let (status, _, _) = send(&app, "POST", "/v1/chat/completions", Some(key), body).await;
            assert_eq!(status.as_u16(), expected);
        }
    }
}

#[tokio::test]
async fn fr24_page_is_served_with_a_strict_policy() {
    let app = app();
    for (path, kind) in [
        ("/console", "text/html"),
        ("/console/app.js", "text/javascript"),
        ("/console/style.css", "text/css"),
    ] {
        let (status, headers, _) = send(&app, "GET", path, None, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(headers["content-type"], kind);
        assert_eq!(headers["x-content-type-options"], "nosniff");
        let policy = headers["content-security-policy"].to_str().unwrap();
        assert!(policy.contains("default-src 'none'") && !policy.contains("unsafe"));
    }
    let (status, headers, _) = send(&app, "GET", "/", None, None).await;
    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(headers["location"], "/console");
}

#[tokio::test(start_paused = true)]
async fn nfr07_login_is_limited_and_waiting_long_enough_helps() {
    let app = app();
    for _ in 0..5 {
        let (status, _, _) = try_login(&app, "admin", "wrong").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, headers, body) = try_login(&app, "admin", PASSWORD).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["error"]["code"], "too_many_login_attempts");
    let wait: u64 = headers["retry-after"].to_str().unwrap().parse().unwrap();
    tokio::time::advance(Duration::from_secs(wait)).await;
    log_in(&app).await;
}

#[tokio::test]
async fn nfr07_successful_logins_do_not_use_up_the_limit() {
    let app = app();
    for _ in 0..10 {
        log_in(&app).await;
    }
}

#[tokio::test]
async fn nfr09_number_of_keys_is_limited() {
    let app = app();
    let token = log_in(&app).await;
    for index in 1..100 {
        create_key(&app, &token, &format!("key {index}")).await;
    }
    let body = Some(json!({ "name": "one too many" }));
    let (status, _, body) = send(&app, "POST", "/console/keys", Some(&token), body).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "api_key_limit_reached");
}
