//! HTTP server for `ipsum-llm`: OpenAI-compatible endpoints around `ipsum-core`.

mod auth;
mod chat;
mod clock;
pub mod config;
mod console;
mod error;
mod models;
mod routes;
mod secret;

pub use auth::ApiKey;
pub use console::Console;
pub use routes::{AppState, router};
