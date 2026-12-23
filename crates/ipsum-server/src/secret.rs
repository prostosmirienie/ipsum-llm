use std::fmt::Write;

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// SHA-256 hash of a secret, compared in constant time.
///
/// A fast hash is fine here because the secrets are long and random. Do not copy
/// this for passwords that people choose: see docs/lessons/03-manage-api-keys.md.
pub(crate) struct SecretHash([u8; 32]);

impl SecretHash {
    pub(crate) fn new(secret: &str) -> Self {
        Self(Sha256::digest(secret).into())
    }
}

impl PartialEq for SecretHash {
    fn eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0).into()
    }
}

/// Returns `N` bytes from the operating system's secure random source as hex.
///
/// # Panics
/// If the operating system cannot provide randomness, since no safe fallback exists.
pub(crate) fn random_hex<const N: usize>() -> String {
    random_bytes::<N>()
        .iter()
        .fold(String::with_capacity(N * 2), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}"); // Writing to a String cannot fail.
            hex
        })
}

pub(crate) fn random_u64() -> u64 {
    u64::from_le_bytes(random_bytes())
}

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the operating system must provide randomness");
    bytes
}
