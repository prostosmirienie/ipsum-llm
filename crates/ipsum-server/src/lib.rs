//! HTTP server for `ipsum-llm`: OpenAI-compatible endpoints around `ipsum-core`.

mod auth;
mod chat;
pub mod config;
mod error;
mod models;
mod routes;
mod secret;

pub use auth::ApiKey;
pub use routes::{AppState, router};
