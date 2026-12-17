//! Unified authenticated search endpoint.
//!
//! `GET /api/v1/search?q=<string>&limit=<1..10>` validates the query, then
//! delegates to the existing gated list queries through `db::search`.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::search;
use crate::error::ApiError;
use crate::models::{SearchQuery, SearchResponse};

/// Default per-group result cap.
pub const DEFAULT_LIMIT: u32 = 5;
/// Smallest accepted result cap.
pub const MIN_LIMIT: u32 = 1;
/// Largest accepted result cap.
pub const MAX_LIMIT: u32 = 10;
/// Shortest accepted trimmed query in Unicode scalar values.
pub const MIN_QUERY_CHARS: usize = 2;
/// Longest accepted trimmed query in Unicode scalar values.
pub const MAX_QUERY_CHARS: usize = 100;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/search", get(search))
}

/// Search stations, BTS, operators, equipment, broadcast, and amateur nodes.
pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<SearchResponse>, ApiError> {
    let q = validate_q(query.q)?;
    let limit = validate_limit(query.limit)?;

    Ok(Json(search::search(&state.db, &q, i64::from(limit)).await?))
}

fn validate_q(raw: Option<String>) -> Result<String, ApiError> {
    let Some(raw) = raw else {
        return Err(ApiError::bad_request(
            "q must be between 2 and 100 characters",
        ));
    };
    let q = raw.trim();
    let length = q.chars().count();
    if !(MIN_QUERY_CHARS..=MAX_QUERY_CHARS).contains(&length) {
        return Err(ApiError::bad_request(
            "q must be between 2 and 100 characters",
        ));
    }
    Ok(q.to_string())
}

fn validate_limit(raw: Option<u32>) -> Result<u32, ApiError> {
    let limit = raw.unwrap_or(DEFAULT_LIMIT);
    if !(MIN_LIMIT..=MAX_LIMIT).contains(&limit) {
        return Err(ApiError::bad_request("limit must be between 1 and 10"));
    }
    Ok(limit)
}

#[cfg(test)]
mod tests {
    use super::{validate_limit, validate_q};

    #[test]
    fn query_is_trimmed_and_bounded() {
        assert_eq!(
            validate_q(Some("  radio  ".to_string())).expect("valid"),
            "radio"
        );
        assert_eq!(
            validate_q(Some("ą".repeat(100))).expect("100 unicode chars"),
            "ą".repeat(100)
        );
    }

    #[test]
    fn query_rejects_missing_empty_short_and_long_values() {
        assert!(validate_q(None).is_err());
        assert!(validate_q(Some(String::new())).is_err());
        assert!(validate_q(Some("   ".to_string())).is_err());
        assert!(validate_q(Some(" a ".to_string())).is_err());
        assert!(validate_q(Some("a".repeat(101))).is_err());
    }

    #[test]
    fn limit_defaults_to_five_and_accepts_one_through_ten() {
        assert_eq!(validate_limit(None).expect("default"), 5);
        assert_eq!(validate_limit(Some(1)).expect("min"), 1);
        assert_eq!(validate_limit(Some(10)).expect("max"), 10);
        assert!(validate_limit(Some(0)).is_err());
        assert!(validate_limit(Some(11)).is_err());
    }

    #[test]
    fn like_pattern_escapes_percent_underscore_and_backslash() {
        assert_eq!(crate::db::like_pattern("100%_\\"), "%100\\%\\_\\\\%");
    }
}
