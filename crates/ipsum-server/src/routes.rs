use std::{
    sync::{Arc, atomic::AtomicU32},
    time::Instant,
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request},
    http::{HeaderValue, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
};
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::{
    auth::{ApiKey, require_key},
    chat,
    config::Config,
    error::ApiError,
    models::Model,
    secret::random_hex,
};

const MAX_BODY_BYTES: usize = 1024 * 1024;

/// State shared by all requests. Cloning is cheap.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

struct Inner {
    config: Config,
    api_key: ApiKey,
    slots: Arc<Semaphore>,
    flaky_calls: AtomicU32,
}

impl AppState {
    #[must_use]
    pub fn new(config: Config, api_key: ApiKey) -> Self {
        let slots = Arc::new(Semaphore::new(config.max_concurrent as usize));
        Self(Arc::new(Inner {
            config,
            api_key,
            slots,
            flaky_calls: AtomicU32::new(0),
        }))
    }

    pub(crate) fn config(&self) -> &Config {
        &self.0.config
    }

    pub(crate) fn api_key(&self) -> &ApiKey {
        &self.0.api_key
    }

    pub(crate) fn slots(&self) -> &Arc<Semaphore> {
        &self.0.slots
    }

    pub(crate) fn flaky_calls(&self) -> &AtomicU32 {
        &self.0.flaky_calls
    }
}

/// Builds the complete HTTP application.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/chat/completions", post(chat::create))
        .route("/models", get(list_models))
        .route("/models/{id}", get(get_model))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::from_fn_with_state(state.clone(), require_key));

    Router::new()
        .nest("/v1", api)
        .route("/healthz", get(async || Json(json!({ "status": "ok" }))))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn(tag_and_log))
        .with_state(state)
}

async fn list_models() -> Json<Value> {
    let data: Vec<_> = Model::ALL.into_iter().map(Model::to_json).collect();
    Json(json!({ "object": "list", "data": data }))
}

async fn get_model(Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    Model::from_id(&id)
        .map(|model| Json(model.to_json()))
        .ok_or_else(ApiError::model_not_found)
}

async fn not_found() -> ApiError {
    ApiError::with_status(StatusCode::NOT_FOUND, "Unknown URL.")
}

async fn method_not_allowed() -> ApiError {
    ApiError::with_status(
        StatusCode::METHOD_NOT_ALLOWED,
        "This URL does not support that HTTP method.",
    )
}

/// Adds `x-request-id` and logs the outcome, never the headers or bodies.
async fn tag_and_log(request: Request, next: Next) -> Response {
    let id = format!("req_{}", random_hex::<12>());
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let started = Instant::now();

    let mut response = next.run(request).await;

    if let Ok(value) = HeaderValue::from_str(&id) {
        response.headers_mut().insert("x-request-id", value);
    }
    tracing::info!(
        %id, %method, ?path,
        status = response.status().as_u16(),
        ms = started.elapsed().as_millis() as u64,
        "request"
    );
    response
}
