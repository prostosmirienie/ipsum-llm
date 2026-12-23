use axum::{
    Json,
    http::{HeaderValue, StatusCode, header::RETRY_AFTER},
    response::{IntoResponse, Response},
};
use serde_json::json;

const LESSONS: &str = "https://github.com/prostosmirienie/ipsum-llm/blob/main/docs/lessons";

/// An error in the shape used by the OpenAI API.
#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    kind: &'static str,
    code: Option<&'static str>,
    param: Option<&'static str>,
    message: String,
    retry_after_seconds: Option<u16>,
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
