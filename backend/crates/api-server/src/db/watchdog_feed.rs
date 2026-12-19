//! Rotating Atom feed token and public feed queries.
//!
//! The raw feed token is never logged, returned, or selected by SQL; queries
//! only receive its SHA-256 hex hash. Pure format/path helpers may receive the
//! raw token string from the route without storing it. Feed event queries
//! deliberately select only the XML projection and never select
//! `alert_events.payload` or `dedupe_key`, nor join `watchdogs` (which would
//! expose `target_endpoint`).

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::error::ApiError;

/// The maximum number of recent alert events returned in one Atom feed.
pub const FEED_ALERT_LIMIT: i64 = 50;

const BASE64_URL_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Encode bytes as unpadded base64url (`[A-Za-z0-9_-]`).
fn base64_url_encode(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);

    for chunk in bytes.chunks(3) {
        let first = u32::from(chunk[0]);
        let second = chunk.get(1).copied().map(u32::from).unwrap_or(0);
        let third = chunk.get(2).copied().map(u32::from).unwrap_or(0);
        let combined = (first << 16) | (second << 8) | third;

        encoded.push(BASE64_URL_ALPHABET[((combined >> 18) & 0x3f) as usize] as char);
        encoded.push(BASE64_URL_ALPHABET[((combined >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            encoded.push(BASE64_URL_ALPHABET[((combined >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            encoded.push(BASE64_URL_ALPHABET[(combined & 0x3f) as usize] as char);
        }
    }

    encoded
}

/// Generate a fresh feed token: `rfwf_` plus 32 random bytes as base64url.
///
/// The result is 48 characters long (5-character prefix + 43 base64url
/// characters without padding), matching the feed route's accepted shape.
pub fn new_feed_token() -> String {
    let bytes: [u8; 32] = rand::random();
    format!("rfwf_{}", base64_url_encode(&bytes))
}

/// Whether a presented token matches `^rfwf_[A-Za-z0-9_-]{40,100}$`.
pub fn valid_feed_token_format(token: &str) -> bool {
    let Some(suffix) = token.strip_prefix("rfwf_") else {
        return false;
    };

    (40..=100).contains(&suffix.len())
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Return the public feed path for a raw token.
pub fn feed_path(token: &str) -> String {
    format!("/api/v1/feeds/watchdogs/{token}.atom")
}

/// Management status projection; contains no token or hash.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FeedTokenStatus {
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// A safe alert-event projection for the Atom feed.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FeedAlertEvent {
    pub id: Uuid,
    pub entity_type: String,
    pub entity_id: String,
    pub title: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
}

/// Load one user's current feed token metadata, if a token exists.
pub async fn get_feed_token(
    pool: &sqlx::PgPool,
    user_id: Uuid,
) -> Result<Option<FeedTokenStatus>, ApiError> {
    sqlx::query_as::<_, FeedTokenStatus>(
        "SELECT created_at, last_used_at
         FROM watchdog_feed_tokens
         WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| query_error("feed token status", error))
}

/// Store a new token hash for a user, replacing and invalidating any previous
/// token. Rotation resets `created_at` and clears `last_used_at`.
pub async fn upsert_feed_token(
    pool: &sqlx::PgPool,
    user_id: Uuid,
    token_hash: &str,
) -> Result<DateTime<Utc>, ApiError> {
    sqlx::query_scalar(
        "INSERT INTO watchdog_feed_tokens (user_id, token_hash, created_at, last_used_at)
         VALUES ($1, $2, now(), NULL)
         ON CONFLICT (user_id) DO UPDATE
         SET token_hash = EXCLUDED.token_hash,
             created_at = now(),
             last_used_at = NULL
         RETURNING created_at",
    )
    .bind(user_id)
    .bind(token_hash)
    .fetch_one(pool)
    .await
    .map_err(|error| query_error("feed token upsert", error))
}

/// Delete a user's feed token. Idempotent: a missing row is not an error.
pub async fn delete_feed_token(pool: &sqlx::PgPool, user_id: Uuid) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM watchdog_feed_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|error| query_error("feed token delete", error))?;

    Ok(())
}

/// Atomically resolve a token hash to its owner and record `last_used_at`.
///
/// The UPDATE ... RETURNING keeps lookup and usage tracking in one statement;
/// a missing or rotated token returns `None`.
pub async fn resolve_and_touch_feed_token(
    pool: &sqlx::PgPool,
    token_hash: &str,
) -> Result<Option<Uuid>, ApiError> {
    sqlx::query_scalar(
        "UPDATE watchdog_feed_tokens
         SET last_used_at = now()
         WHERE token_hash = $1
         RETURNING user_id",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
    .map_err(|error| query_error("feed token resolve", error))
}

/// Load up to [`FEED_ALERT_LIMIT`] recent alert events for one owner.
///
/// Only fields needed for the Atom XML are selected: never the internal
/// `payload` or `dedupe_key`, and never any watchdog target endpoint.
pub async fn list_feed_alerts(
    pool: &sqlx::PgPool,
    user_id: Uuid,
) -> Result<Vec<FeedAlertEvent>, ApiError> {
    sqlx::query_as::<_, FeedAlertEvent>(
        "SELECT id, entity_type, entity_id, title, body, created_at
         FROM alert_events
         WHERE user_id = $1
         ORDER BY created_at DESC, id DESC
         LIMIT $2",
    )
    .bind(user_id)
    .bind(FEED_ALERT_LIMIT)
    .fetch_all(pool)
    .await
    .map_err(|error| query_error("feed alert list", error))
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "watchdog feed query failed",
        "watchdog feed data unavailable",
        error,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_url_encoding_matches_known_vectors_without_padding() {
        assert_eq!(base64_url_encode(b""), "");
        assert_eq!(base64_url_encode(b"f"), "Zg");
        assert_eq!(base64_url_encode(b"fo"), "Zm8");
        assert_eq!(base64_url_encode(b"foo"), "Zm9v");
        assert_eq!(
            base64_url_encode(&[0xfb, 0xff, 0xbf]),
            "-_-_",
            "base64url uses '-' and '_' and omits '=' padding"
        );
    }

    #[test]
    fn generated_feed_tokens_are_32_random_bytes_with_the_expected_shape() {
        let first = new_feed_token();
        let second = new_feed_token();

        assert_ne!(first, second);
        assert!(valid_feed_token_format(&first), "{first}");
        assert!(valid_feed_token_format(&second), "{second}");
        assert_eq!(first.len(), 5 + 43);
        assert!(first.starts_with("rfwf_"));
    }

    #[test]
    fn feed_token_format_accepts_only_the_documented_regex() {
        let valid = format!("rfwf_{}", "A".repeat(40));
        assert!(valid_feed_token_format(&valid));
        let max = format!("rfwf_{}", "aZ0_-".repeat(20));
        assert_eq!(max.strip_prefix("rfwf_").unwrap().len(), 100);
        assert!(valid_feed_token_format(&max));
        let long = format!("rfwf_{}", "A".repeat(101));
        assert!(!valid_feed_token_format(&long));

        for invalid in [
            "",
            "rfwf_",
            "rfwf_short",
            "RFWF_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "rfwf_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa!",
            "rfwf_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.",
            "prefix_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert!(
                !valid_feed_token_format(invalid),
                "{invalid:?} must be rejected"
            );
        }
    }
}
