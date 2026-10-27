use rand::random;
use sha2::{Digest, Sha256};

/// A fresh opaque session token: 32 random bytes as 64 lowercase hex chars.
pub fn new_token() -> String {
    hex::encode(random::<[u8; 32]>())
}

/// SHA-256 of a token as 64 lowercase hex chars, for storage and lookup.
pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}
