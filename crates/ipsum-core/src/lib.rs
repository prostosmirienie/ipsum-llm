//! Pure text generation for `ipsum-llm`.
//!
//! This crate performs no I/O, reads no clock and holds no global state, so it
//! also compiles to WebAssembly. All randomness comes from a seed.

mod generator;
mod rng;
mod tokenizer;

pub use generator::{FinishReason, LoremGenerator, derive_seed};
pub use tokenizer::{count_tokens, tokenize};
