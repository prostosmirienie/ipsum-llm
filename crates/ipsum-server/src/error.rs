use axum::{
    Json,
    extract::rejection::JsonRejection,
    http::{HeaderValue, StatusCode, header::RETRY_AFTER},
    response::{IntoResponse, Response},
};
use serde_json::json;

const LESSONS: &str = "https://github.com/prostosmirienie/ipsum-llm/blob/main/docs/lessons";

const KEYS_LESSON: &str = "03-manage-api-keys.md";

/// An error in the shape used by the OpenAI API.
#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    kind: &'static str,
    code: Option<&'static str>,
    param: Option<&'static str>,
    message: String,
    retry_after_seconds: Option<u64>,
    lesson: Option<&'static str>,
}

impl ApiError {
    fn new(status: StatusCode, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            kind,
            code: None,
            param: None,
            message: message.into(),
            retry_after_seconds: None,
            lesson: None,
        }
    }

    pub(crate) fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request_error", message)
    }

    pub(crate) fn invalid_param(param: &'static str, message: impl Into<String>) -> Self {
        Self {
            param: Some(param),
            ..Self::invalid_request(message)
        }
    }

    pub(crate) fn with_status(status: StatusCode, message: impl Into<String>) -> Self {
        Self::new(status, "invalid_request_error", message)
    }

    pub(crate) fn from_json_rejection(rejection: JsonRejection) -> Self {
        Self::with_status(rejection.status(), rejection.body_text())
    }

    pub(crate) fn missing_key() -> Self {
        Self {
            lesson: Some("01-connect-your-first-client.md"),
            ..Self::with_status(
                StatusCode::UNAUTHORIZED,
                "No API key provided. Send it as 'Authorization: Bearer YOUR_KEY'.",
            )
        }
    }

    pub(crate) fn invalid_key() -> Self {
        Self {
            code: Some("invalid_api_key"),
            lesson: Some("01-connect-your-first-client.md"),
            ..Self::with_status(StatusCode::UNAUTHORIZED, "Incorrect API key provided.")
        }
    }

    pub(crate) fn wrong_login() -> Self {
        Self {
            code: Some("invalid_credentials"),
            lesson: Some(KEYS_LESSON),
            ..Self::with_status(StatusCode::UNAUTHORIZED, "Wrong user name or password.")
        }
    }

    pub(crate) fn too_many_logins(retry_after_seconds: u64) -> Self {
        Self {
            code: Some("too_many_login_attempts"),
            retry_after_seconds: Some(retry_after_seconds),
            lesson: Some(KEYS_LESSON),
            ..Self::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limit_error",
                format!("Too many failed logins. Try again in {retry_after_seconds} seconds."),
            )
        }
    }

    pub(crate) fn invalid_session() -> Self {
        Self {
            code: Some("invalid_session"),
            lesson: Some(KEYS_LESSON),
            ..Self::with_status(
                StatusCode::UNAUTHORIZED,
                "Missing, invalid or expired console token. Log in at POST /console/login. API keys do not work here.",
            )
        }
    }

    pub(crate) fn key_not_found() -> Self {
        Self {
            code: Some("api_key_not_found"),
            ..Self::with_status(StatusCode::NOT_FOUND, "No API key has this ID.")
        }
    }

    pub(crate) fn too_many_keys(limit: usize) -> Self {
        Self {
            code: Some("api_key_limit_reached"),
            ..Self::with_status(
                StatusCode::CONFLICT,
                format!("There are already {limit} API keys. Revoke one first."),
            )
        }
    }

    pub(crate) fn model_not_found() -> Self {
        Self {
            code: Some("model_not_found"),
            param: Some("model"),
            ..Self::with_status(
                StatusCode::NOT_FOUND,
                "The requested model does not exist. GET /v1/models lists the available ones.",
            )
        }
    }

    pub(crate) fn rate_limited() -> Self {
        Self {
            code: Some("rate_limit_exceeded"),
            retry_after_seconds: Some(2),
            lesson: Some("02-handle-failures.md"),
            ..Self::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limit_error",
                "Rate limit reached (simulated). Try again in 2 seconds.",
            )
        }
    }

    pub(crate) fn server_error() -> Self {
        Self {
            lesson: Some("02-handle-failures.md"),
            ..Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "The server had an error while processing your request (simulated).",
            )
        }
    }

    pub(crate) fn overloaded() -> Self {
        Self {
            code: Some("server_is_overloaded"),
            retry_after_seconds: Some(2),
            lesson: Some("02-handle-failures.md"),
            ..Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable_error",
                "The model is overloaded. Try again in 2 seconds.",
            )
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({ "error": {
            "message": self.message,
            "type": self.kind,
            "param": self.param,
            "code": self.code,
        }});
        let mut response = (self.status, Json(body)).into_response();
        let headers = response.headers_mut();
        if let Some(seconds) = self.retry_after_seconds {
            headers.insert(RETRY_AFTER, seconds.into());
        }
        if let Some(lesson) = self.lesson
            && let Ok(url) = HeaderValue::from_str(&format!("{LESSONS}/{lesson}"))
        {
            headers.insert("x-ipsum-learn", url);
        }
        response
    }
}
