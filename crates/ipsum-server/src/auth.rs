use std::sync::{
    Arc, PoisonError, RwLock,
    atomic::{AtomicU32, Ordering},
};

use axum::{
    extract::{Request, State},
    http::{HeaderMap, header::AUTHORIZATION},
    middleware::Next,
    response::Response,
};
use serde_json::{Value, json};

use crate::{
    clock::unix_seconds,
    error::ApiError,
    routes::AppState,
    secret::{SecretHash, random_hex},
};

pub(crate) const MAX_KEYS: usize = 100;

/// An accepted API key. The plaintext is not kept, only its hash and last characters.
pub struct ApiKey {
    id: String,
    name: String,
    hint: String,
    created: u64,
    hash: SecretHash,
    flaky_calls: AtomicU32,
}

impl ApiKey {
    #[must_use]
    pub fn from_plaintext(name: &str, key: &str) -> Self {
        let tail = key
            .char_indices()
            .rev()
            .nth(3)
            .map_or(0, |(start, _)| start);
        Self {
            id: format!("key_{}", random_hex::<12>()),
            name: name.to_owned(),
            hint: format!("...{}", &key[tail..]),
            created: unix_seconds(),
            hash: SecretHash::new(key),
            flaky_calls: AtomicU32::new(0),
        }
    }

    /// Creates a new random key and returns it with its plaintext.
    #[must_use]
    pub fn generate(name: &str) -> (Self, String) {
        let plaintext = format!("sk-ipsum-{}", random_hex::<24>());
        (Self::from_plaintext(name, &plaintext), plaintext)
    }

    /// Counts a call to the flaky model and returns how many came before it.
    pub(crate) fn count_flaky_call(&self) -> u32 {
        self.flaky_calls.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "object": "api_key",
            "name": self.name,
            "hint": self.hint,
            "created": self.created,
        })
    }
}

/// All accepted keys. Locks are short and never held while waiting.
pub(crate) struct KeyStore(RwLock<Vec<Arc<ApiKey>>>);

impl KeyStore {
    pub(crate) fn new(first: ApiKey) -> Self {
        Self(RwLock::new(vec![Arc::new(first)]))
    }

    fn find(&self, candidate: &str) -> Option<Arc<ApiKey>> {
        let candidate = SecretHash::new(candidate);
        let keys = self.0.read().unwrap_or_else(PoisonError::into_inner);
        keys.iter().find(|key| key.hash == candidate).cloned()
    }

    pub(crate) fn list(&self) -> Vec<Value> {
        let keys = self.0.read().unwrap_or_else(PoisonError::into_inner);
        keys.iter().map(|key| key.to_json()).collect()
    }

    /// Adds a key, or returns `false` if the store is full.
    pub(crate) fn add(&self, key: ApiKey) -> bool {
        let mut keys = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let has_room = keys.len() < MAX_KEYS;
        if has_room {
            keys.push(Arc::new(key));
        }
        has_room
    }

    /// Removes a key, or returns `false` if there is none with this ID.
    pub(crate) fn revoke(&self, id: &str) -> bool {
        let mut keys = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let before = keys.len();
        keys.retain(|key| key.id != id);
        keys.len() < before
    }
}

/// Reads the token from an `Authorization: Bearer <token>` header.
pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = headers.get(AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

pub(crate) async fn require_key(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let candidate = bearer_token(request.headers()).ok_or_else(ApiError::missing_key)?;
    let key = state
        .keys()
        .find(candidate)
        .ok_or_else(ApiError::invalid_key)?;
    request.extensions_mut().insert(key);
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_shows_only_the_last_four_characters() {
        let key = ApiKey::from_plaintext("test", "sk-ipsum-secret-1234");
        assert_eq!(key.hint, "...1234");
    }

    #[test]
    fn nfr09_parallel_additions_never_exceed_the_limit() {
        let store = KeyStore::new(ApiKey::from_plaintext("first", "sk-ipsum-first-key"));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..20 {
                        store.add(ApiKey::generate("parallel").0);
                    }
                });
            }
        });
        assert_eq!(store.list().len(), MAX_KEYS);
    }

    #[test]
    fn parallel_revocations_are_never_lost() {
        let store = KeyStore::new(ApiKey::from_plaintext("first", "sk-ipsum-first-key"));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        let (key, plaintext) = ApiKey::generate("parallel");
                        let id = key.id.clone();
                        assert!(store.add(key));
                        assert!(store.find(&plaintext).is_some());
                        assert!(store.revoke(&id));
                        assert!(store.find(&plaintext).is_none());
                    }
                });
            }
        });
        assert_eq!(store.list().len(), 1);
    }
}
