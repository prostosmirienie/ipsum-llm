//! The console: a login, API key management and a small page for both.

use std::sync::{Mutex, PoisonError};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State, rejection::JsonRejection},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{delete, get, post},
};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::{Duration, Instant};

use crate::{
    auth::{ApiKey, MAX_KEYS, bearer_token},
    clock::unix_seconds,
    error::ApiError,
    routes::AppState,
    secret::{SecretHash, random_bytes, random_hex},
};

const MAX_BODY_BYTES: usize = 16 * 1024;
const MAX_NAME_CHARS: usize = 64;
const SESSION_SECONDS: u64 = 15 * 60;
const LOGIN_WINDOW: Duration = Duration::from_secs(60);
const LOGINS_PER_WINDOW: u32 = 5;
const ISSUER: &str = "ipsum-llm";
const AUDIENCE: &str = "ipsum-llm-console";
const PAGE_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
    connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The console's only account and the key that signs its tokens.
///
/// The signing key is new on every start, so a restart ends all sessions.
pub struct Console {
    user: SecretHash,
    password: SecretHash,
    signing_key: EncodingKey,
    verifying_key: DecodingKey,
    attempts: Mutex<Attempts>,
}

struct Attempts {
    window_start: Instant,
    count: u32,
}

#[derive(Serialize, Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    sub: String,
    iat: u64,
    exp: u64,
}

impl Console {
    /// # Panics
    /// If the operating system cannot provide randomness.
    #[must_use]
    pub fn new(user: &str, password: &str) -> Self {
        let secret = random_bytes::<32>();
        Self {
            user: SecretHash::new(user),
            password: SecretHash::new(password),
            signing_key: EncodingKey::from_secret(&secret).expect("the secret is not empty"),
            verifying_key: DecodingKey::from_secret(&secret).expect("the secret is not empty"),
            attempts: Mutex::new(Attempts {
                window_start: Instant::now(),
                count: 0,
            }),
        }
    }

    /// Creates a console with a random password and returns both.
    #[must_use]
    pub fn generate(user: &str) -> (Self, String) {
        let password = random_hex::<16>();
        (Self::new(user, &password), password)
    }

    fn login(&self, user: &str, password: &str) -> Result<String, ApiError> {
        self.count_attempt()?;
        // `&` instead of `&&`: the timing must not reveal which part was wrong.
        let correct =
            (self.user == SecretHash::new(user)) & (self.password == SecretHash::new(password));
        if !correct {
            return Err(ApiError::wrong_login());
        }
        self.attempts().count = 0;
        Ok(self.issue_token(user, unix_seconds()))
    }

    /// Counts before checking the password, so parallel guesses cannot exceed the limit.
    fn count_attempt(&self) -> Result<(), ApiError> {
        let mut attempts = self.attempts();
        let elapsed = attempts.window_start.elapsed();
        if elapsed >= LOGIN_WINDOW {
            *attempts = Attempts {
                window_start: Instant::now(),
                count: 0,
            };
        } else if attempts.count >= LOGINS_PER_WINDOW {
            let wait = (LOGIN_WINDOW - elapsed).as_secs() + 1;
            return Err(ApiError::too_many_logins(wait));
        }
        attempts.count += 1;
        Ok(())
    }

    fn attempts(&self) -> std::sync::MutexGuard<'_, Attempts> {
        self.attempts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn issue_token(&self, user: &str, now: u64) -> String {
        let claims = Claims {
            iss: ISSUER.to_owned(),
            aud: AUDIENCE.to_owned(),
            sub: user.to_owned(),
            iat: now,
            exp: now + SESSION_SECONDS,
        };
        encode(&Header::new(Algorithm::HS256), &claims, &self.signing_key)
            .expect("plain claims can always be signed")
    }

    fn accepts(&self, token: &str) -> bool {
        let mut rules = Validation::new(Algorithm::HS256);
        rules.leeway = 0; // The same clock signs and checks.
        rules.set_issuer(&[ISSUER]);
        rules.set_audience(&[AUDIENCE]);
        rules.set_required_spec_claims(&["exp", "iss", "aud"]);
        decode::<Claims>(token, &self.verifying_key, &rules).is_ok()
    }
}

pub(crate) fn routes(state: &AppState) -> Router<AppState> {
    let keys = Router::new()
        .route("/console/keys", get(list_keys).post(create_key))
        .route("/console/keys/{id}", delete(revoke_key))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_session,
        ));
    Router::new()
        .route("/", get(async || Redirect::temporary("/console")))
        .route(
            "/console",
            get(async || asset("text/html", include_str!("console/index.html"))),
        )
        .route(
            "/console/app.js",
            get(async || asset("text/javascript", include_str!("console/app.js"))),
        )
        .route(
            "/console/style.css",
            get(async || asset("text/css", include_str!("console/style.css"))),
        )
        .route("/console/login", post(login))
        .merge(keys)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::from_fn(protect))
}

fn asset(kind: &'static str, content: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, kind)], content)
}

/// Keeps secrets out of caches and limits what the page can load or be embedded in.
async fn protect(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    for (name, value) in [
        (header::CACHE_CONTROL, "no-store"),
        (header::CONTENT_SECURITY_POLICY, PAGE_POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn require_session(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    match bearer_token(request.headers()) {
        Some(token) if state.console().accepts(token) => Ok(next.run(request).await),
        _ => Err(ApiError::invalid_session()),
    }
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: String,
}

// The JSON content type is required on purpose: it stops other websites from
// sending login attempts through the user's browser without a CORS preflight.
async fn login(
    State(state): State<AppState>,
    body: Result<Json<Login>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let Json(login) = body.map_err(ApiError::from_json_rejection)?;
    let token = state.console().login(&login.username, &login.password)?;
    Ok(Json(json!({
        "access_token": token,
        "token_type": "Bearer",
        "expires_in": SESSION_SECONDS,
    })))
}

async fn list_keys(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "object": "list", "data": state.keys().list() }))
}

#[derive(Deserialize)]
struct NewKey {
    name: String,
}

async fn create_key(
    State(state): State<AppState>,
    body: Result<Json<NewKey>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(new) = body.map_err(ApiError::from_json_rejection)?;
    let name = new.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.contains(char::is_control) {
        return Err(ApiError::invalid_param(
            "name",
            format!("'name' must have 1 to {MAX_NAME_CHARS} characters, without line breaks."),
        ));
    }
    let (key, plaintext) = ApiKey::generate(name);
    let mut body = key.to_json();
    body["key"] = plaintext.into();
    if !state.keys().add(key) {
        return Err(ApiError::too_many_keys(MAX_KEYS));
    }
    Ok((StatusCode::CREATED, Json(body)).into_response())
}

async fn revoke_key(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state.keys().revoke(&id) {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::key_not_found())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "a-long-test-password";

    #[test]
    fn fr13_token_expires_after_fifteen_minutes() {
        let console = Console::new("admin", PASSWORD);
        let now = unix_seconds();
        assert!(console.accepts(&console.issue_token("admin", now)));
        assert!(!console.accepts(&console.issue_token("admin", now - SESSION_SECONDS - 1)));
    }

    #[test]
    fn fr13_rejects_forged_tokens() {
        let console = Console::new("admin", PASSWORD);
        let other = Console::new("admin", PASSWORD);
        assert!(!console.accepts(&other.issue_token("admin", unix_seconds())));

        let token = console.issue_token("admin", unix_seconds());
        let payload = token.split('.').nth(1).unwrap_or_default();
        let unsigned = format!("eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.{payload}.");
        assert!(!console.accepts(&unsigned));
    }

    #[test]
    fn nfr07_parallel_guesses_never_exceed_the_limit() {
        let console = Console::new("admin", PASSWORD);
        let checked = std::sync::atomic::AtomicU32::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..10 {
                        if console.count_attempt().is_ok() {
                            checked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                });
            }
        });
        assert_eq!(checked.into_inner(), LOGINS_PER_WINDOW);
    }
}
