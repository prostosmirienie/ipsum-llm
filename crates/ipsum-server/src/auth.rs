use axum::{
    extract::{Request, State},
    http::header::AUTHORIZATION,
    middleware::Next,
    response::Response,
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::{error::ApiError, routes::AppState, secret::random_hex};

/// An accepted API key. Only its hash is kept.
pub struct ApiKey([u8; 32]);

impl ApiKey {
    #[must_use]
    pub fn from_plaintext(key: &str) -> Self {
        Self(Sha256::digest(key).into())
    }

    /// Creates a new random key and returns it with its plaintext.
    #[must_use]
    pub fn generate() -> (Self, String) {
        let plaintext = format!("sk-ipsum-{}", random_hex::<24>());
        (Self::from_plaintext(&plaintext), plaintext)
    }

    fn matches(&self, candidate: &str) -> bool {
        self.0.ct_eq(&Self::from_plaintext(candidate).0).into()
    }
}

pub(crate) async fn require_key(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let header = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(ApiError::missing_key)?;
    let candidate = header
        .split_once(' ')
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, key)| key.trim())
        .ok_or_else(ApiError::missing_key)?;
    if !state.api_key().matches(candidate) {
        return Err(ApiError::invalid_key());
    }
    Ok(next.run(request).await)
}
