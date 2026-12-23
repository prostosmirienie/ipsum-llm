use serde_json::{Value, json};

/// Every model the server offers. All but the first simulate a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Model {
    Lorem,
    RateLimited,
    ServerError,
    Overloaded,
    Slow,
    Disconnect,
    Flaky,
}

impl Model {
    pub(crate) const ALL: [Self; 7] = [
        Self::Lorem,
        Self::RateLimited,
        Self::ServerError,
        Self::Overloaded,
        Self::Slow,
        Self::Disconnect,
        Self::Flaky,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Lorem => "lorem-1",
            Self::RateLimited => "lorem-1-rate-limited",
            Self::ServerError => "lorem-1-server-error",
            Self::Overloaded => "lorem-1-overloaded",
            Self::Slow => "lorem-1-slow",
            Self::Disconnect => "lorem-1-disconnect",
            Self::Flaky => "lorem-1-flaky",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|model| model.id() == id)
    }

    pub(crate) fn to_json(self) -> Value {
        json!({
            "id": self.id(),
            "object": "model",
            "created": 1_798_000_000,
            "owned_by": "ipsum-llm",
        })
    }
}
