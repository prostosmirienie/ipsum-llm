use std::{
    collections::VecDeque,
    io,
    sync::{Arc, atomic::Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json,
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::HeaderValue,
    response::{
        IntoResponse, Response,
        sse::{Event, Sse},
    },
};
use futures_util::stream;
use ipsum_core::{LoremGenerator, count_tokens, derive_seed};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::{sync::OwnedSemaphorePermit, time::sleep};

use crate::{
    error::ApiError,
    models::Model,
    routes::AppState,
    secret::{random_hex, random_u64},
};

const SLOW_MODEL_DELAY: Duration = Duration::from_secs(10);
const TOKENS_BEFORE_DISCONNECT: usize = 10;
const MAX_LISTED_PARAMS: usize = 20;

#[derive(Deserialize)]
struct ChatRequest {
    model: String,
    messages: Vec<Message>,
    #[serde(default)]
    stream: Option<bool>,
    #[serde(default)]
    stream_options: Option<StreamOptions>,
    #[serde(default)]
    max_completion_tokens: Option<u32>,
    #[serde(default)]
    max_tokens: Option<u32>,
    #[serde(default)]
    seed: Option<i64>,
    #[serde(default)]
    n: Option<u32>,
    #[serde(default)]
    response_format: Option<Value>,
    #[serde(flatten)]
    ignored: Map<String, Value>,
}

#[derive(Deserialize)]
struct StreamOptions {
    #[serde(default)]
    include_usage: Option<bool>,
}

#[derive(Deserialize)]
struct Message {
    role: String,
    #[serde(default)]
    content: Option<Content>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Parts(Vec<Part>),
}

#[derive(Deserialize)]
struct Part {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
}

impl ChatRequest {
    fn parse(body: &[u8]) -> Result<Self, ApiError> {
        let request: Self = serde_json::from_slice(body)
            .map_err(|error| ApiError::invalid_request(format!("Invalid request body: {error}")))?;
        request.validate()?;
        Ok(request)
    }

    fn validate(&self) -> Result<(), ApiError> {
        if self.messages.is_empty() {
            return Err(ApiError::invalid_param(
                "messages",
                "'messages' must not be empty.",
            ));
        }
        if self.n.is_some_and(|n| n != 1) {
            return Err(ApiError::invalid_param("n", "Only 'n' = 1 is supported."));
        }
        if self.max_completion_tokens == Some(0) {
            return Err(ApiError::invalid_param(
                "max_completion_tokens",
                "'max_completion_tokens' must be at least 1.",
            ));
        }
        if self.max_tokens == Some(0) {
            return Err(ApiError::invalid_param(
                "max_tokens",
                "'max_tokens' must be at least 1.",
            ));
        }
        if self
            .response_format
            .as_ref()
            .is_some_and(|format| format["type"] != "text")
        {
            return Err(ApiError::invalid_param(
                "response_format",
                "Only the 'text' response format is supported: lorem ipsum is not valid JSON.",
            ));
        }
        let only_text = self.messages.iter().all(|message| match &message.content {
            Some(Content::Parts(parts)) => parts
                .iter()
                .all(|part| part.kind == "text" && part.text.is_some()),
            _ => true,
        });
        if !only_text {
            return Err(ApiError::invalid_param(
                "messages",
                "Only text content is supported.",
            ));
        }
        Ok(())
    }

    fn texts(&self) -> impl Iterator<Item = &str> {
        self.messages.iter().flat_map(|message| {
            let (whole, parts) = match &message.content {
                Some(Content::Text(text)) => (Some(text.as_str()), &[][..]),
                Some(Content::Parts(parts)) => (None, parts.as_slice()),
                None => (None, &[][..]),
            };
            std::iter::once(message.role.as_str())
                .chain(whole)
                .chain(parts.iter().filter_map(|part| part.text.as_deref()))
        })
    }

    fn generator(&self) -> LoremGenerator {
        let seed = match self.seed {
            Some(seed) => derive_seed(
                seed.cast_unsigned(),
                std::iter::once(self.model.as_str()).chain(self.texts()),
            ),
            None => random_u64(),
        };
        let cap = self.max_completion_tokens.or(self.max_tokens);
        LoremGenerator::new(seed, cap.map_or(usize::MAX, |cap| cap as usize))
    }

    /// Names of accepted parameters that have no effect. Names come from the
    /// client, so only plain identifiers are echoed into a header.
    fn ignored_header(&self) -> Option<HeaderValue> {
        let names: Vec<_> = self
            .ignored
            .iter()
            .filter(|(name, value)| {
                !value.is_null()
                    && name.len() <= 64
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            .map(|(name, _)| name.as_str())
            .take(MAX_LISTED_PARAMS)
            .collect();
        if names.is_empty() {
            return None;
        }
        HeaderValue::from_str(&names.join(", ")).ok()
    }
}

/// Fields shared by every chunk or by the single response object.
struct Envelope {
    id: String,
    created: u64,
    model: Model,
    prompt_tokens: usize,
}

impl Envelope {
    fn new(model: Model, prompt_tokens: usize) -> Self {
        Self {
            id: format!("chatcmpl-{}", random_hex::<12>()),
            created: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs()),
            model,
            prompt_tokens,
        }
    }

    fn usage(&self, completion_tokens: usize) -> Value {
        json!({
            "prompt_tokens": self.prompt_tokens,
            "completion_tokens": completion_tokens,
            "total_tokens": self.prompt_tokens + completion_tokens,
        })
    }

    fn body(&self, object: &str, choices: Value) -> Value {
        json!({
            "id": self.id,
            "object": object,
            "created": self.created,
            "model": self.model.id(),
            "system_fingerprint": "fp_ipsum",
            "choices": choices,
        })
    }
}

pub(crate) async fn create(
    State(state): State<AppState>,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    let body = body.map_err(|error| ApiError::with_status(error.status(), error.body_text()))?;
    let request = ChatRequest::parse(&body)?;
    let model = Model::from_id(&request.model).ok_or_else(ApiError::model_not_found)?;
    fail_if_requested(model, &state)?;
    let permit = Arc::clone(state.slots())
        .try_acquire_owned()
        .map_err(|_| ApiError::overloaded())?;

    let first_delay = match model {
        Model::Slow => state.config().first_token_delay() + SLOW_MODEL_DELAY,
        _ => state.config().first_token_delay(),
    };
    let token_delay = state.config().token_delay();
    let envelope = Envelope::new(model, request.texts().map(count_tokens).sum());
    let generator = request.generator();

    let mut response = if request.stream == Some(true) {
        let include_usage = request
            .stream_options
            .as_ref()
            .and_then(|options| options.include_usage)
            .unwrap_or(false);
        ChatStream {
            envelope,
            generator,
            include_usage,
            first_delay,
            token_delay,
            stage: Stage::Role,
            tail: VecDeque::new(),
            _permit: permit,
        }
        .into_response()
    } else {
        complete(&envelope, generator, first_delay, token_delay).await
    };
    if let Some(names) = request.ignored_header() {
        response
            .headers_mut()
            .insert("x-ipsum-ignored-params", names);
    }
    Ok(response)
}

fn fail_if_requested(model: Model, state: &AppState) -> Result<(), ApiError> {
    match model {
        Model::RateLimited => Err(ApiError::rate_limited()),
        Model::ServerError => Err(ApiError::server_error()),
        Model::Overloaded => Err(ApiError::overloaded()),
        // Two failures, then a success. Wrapping is harmless after 4 billion calls.
        Model::Flaky if state.flaky_calls().fetch_add(1, Ordering::Relaxed) % 3 < 2 => {
            Err(ApiError::server_error())
        }
        _ => Ok(()),
    }
}

async fn complete(
    envelope: &Envelope,
    mut generator: LoremGenerator,
    first_delay: Duration,
    token_delay: Duration,
) -> Response {
    if envelope.model == Model::Disconnect {
        pause(first_delay).await;
        // A body that fails before its first byte makes the server drop the connection.
        let broken = stream::iter([Err::<Bytes, _>(simulated_disconnect())]);
        return axum::body::Body::from_stream(broken).into_response();
    }
    let text: String = generator.by_ref().collect();
    let tokens = generator.emitted();
    pause(first_delay + token_delay * u32::try_from(tokens).unwrap_or(u32::MAX)).await;

    let mut body = envelope.body(
        "chat.completion",
        json!([{
            "index": 0,
            "message": { "role": "assistant", "content": text, "refusal": null },
            "logprobs": null,
            "finish_reason": generator.finish_reason().as_str(),
        }]),
    );
    body["usage"] = envelope.usage(tokens);
    Json(body).into_response()
}

/// Produces chunks only when the client reads them. Dropping it on disconnect
/// ends generation and frees its concurrency slot.
struct ChatStream {
    envelope: Envelope,
    generator: LoremGenerator,
    include_usage: bool,
    first_delay: Duration,
    token_delay: Duration,
    stage: Stage,
    tail: VecDeque<Event>,
    _permit: OwnedSemaphorePermit,
}

#[derive(Clone, Copy)]
enum Stage {
    Role,
    Content,
    Tail,
}

impl ChatStream {
    fn into_response(self) -> Response {
        Sse::new(stream::unfold(self, async |mut this| {
            this.next_event().await.map(|event| (event, this))
        }))
        .into_response()
    }

    async fn next_event(&mut self) -> Option<Result<Event, io::Error>> {
        match self.stage {
            Stage::Role => {
                pause(self.first_delay).await;
                self.stage = Stage::Content;
                Some(Ok(
                    self.chunk(json!({ "role": "assistant", "content": "" }), None)
                ))
            }
            Stage::Content => {
                if self.envelope.model == Model::Disconnect
                    && self.generator.emitted() >= TOKENS_BEFORE_DISCONNECT
                {
                    // Yielding lets the server flush what it has buffered; an error
                    // returned at once would discard those chunks.
                    tokio::task::yield_now().await;
                    return Some(Err(simulated_disconnect()));
                }
                if let Some(token) = self.generator.next() {
                    pause(self.token_delay).await;
                    return Some(Ok(self.chunk(json!({ "content": token }), None)));
                }
                self.stage = Stage::Tail;
                if self.include_usage {
                    let mut last = self.envelope.body("chat.completion.chunk", json!([]));
                    last["usage"] = self.envelope.usage(self.generator.emitted());
                    self.tail.push_back(Event::default().data(last.to_string()));
                }
                self.tail.push_back(Event::default().data("[DONE]"));
                let reason = self.generator.finish_reason().as_str();
                Some(Ok(self.chunk(json!({}), Some(reason))))
            }
            Stage::Tail => self.tail.pop_front().map(Ok),
        }
    }

    fn chunk(&self, delta: Value, finish_reason: Option<&str>) -> Event {
        let mut body = self.envelope.body(
            "chat.completion.chunk",
            json!([{
                "index": 0,
                "delta": delta,
                "logprobs": null,
                "finish_reason": finish_reason,
            }]),
        );
        if self.include_usage {
            body["usage"] = Value::Null;
        }
        Event::default().data(body.to_string())
    }
}

fn simulated_disconnect() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionReset, "simulated disconnect")
}

async fn pause(duration: Duration) {
    if !duration.is_zero() {
        sleep(duration).await;
    }
}
