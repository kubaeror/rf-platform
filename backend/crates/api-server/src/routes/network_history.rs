//! Wave 7 network history changes, trends and user watchlist JSON endpoints.
//!
//! `GET /api/infra/v1/network/changes` and
//! `GET /api/v1/analytics/network/trends` are authenticated, explicit
//! `from`/`to` history endpoints (reject `as_of` with `400`), source-gated in
//! the database layer, never require CSRF for GET, and keep JSON responses
//! `Cache-Control: no-store` through the global middleware.
//!
//! History and trend responses are snapshot-based and deliberately do not
//! apply current curation visibility rules (SUPPRESS/MERGE/APPROXIMATE);
//! watchlist rows themselves are not curated entities.
//!
//! `GET/POST /api/infra/v1/network/watchlist` and
//! `DELETE /api/infra/v1/network/watchlist/{id}` require authentication and
//! mutations additionally require the CSRF header from the shared protected
//! middleware. Watchlist rows are scoped to the authenticated user.

use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::{delete, get};
use axum::{Extension, Json, Router};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::AppState;
use crate::db::network_history::{
    self, CHANGE_ENTITY_TYPES, ChangeFilters, MAX_WATCHLIST_ACTIVE_PER_USER, TREND_ENTITY_TYPES,
    TREND_METRICS, TrendFilters, WATCHLIST_CHANGE_FILTERS, WATCHLIST_ENTITY_TYPES,
    WatchlistCreateOutcome, WatchlistValues,
};
use crate::db::network_history::{
    CHANGE_ENTITY_TYPE_LIST as CHANGE_ENTITY_TYPE_VALUES,
    TREND_ENTITY_TYPE_LIST as TREND_ENTITY_TYPE_VALUES, TREND_METRIC_LIST as TREND_METRIC_VALUES,
    WATCHLIST_CHANGE_FILTER_LIST as WATCHLIST_CHANGE_FILTER_VALUES,
    WATCHLIST_ENTITY_TYPE_LIST as WATCHLIST_ENTITY_TYPE_VALUES,
};
use crate::error::ApiError;
use crate::models::{
    CurrentUser, NetworkChangeEventSummary, NetworkChangesQuery, NetworkTrendsQuery,
    NetworkTrendsResponse, NetworkWatchlistCreateRequest, NetworkWatchlistItem, Page,
};
use crate::routes::normalize;

const DEFAULT_RANGE_DAYS: i64 = 90;
const MAX_RANGE_DAYS: i64 = 730;
const MIN_LIMIT: i64 = 1;
const MAX_LIMIT: i64 = 200;
const DEFAULT_LIMIT: i64 = 50;
const MAX_ENTITY_KEY_CHARS: usize = 128;

/// Exact `400` message for unsupported `as_of` on history endpoints.
pub const AS_OF_HISTORY_MESSAGE: &str = "as_of is not supported for history data; use from and to";

/// JSON error envelope wrapper for axum `Path` extractor rejections.
pub struct ApiHistoryPath<T>(T);

impl<T, S> FromRequestParts<S> for ApiHistoryPath<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Path::<T>::from_request_parts(parts, state)
            .await
            .map(|Path(value)| Self(value))
            .map_err(|_| ApiError::bad_request("path parameter is invalid"))
    }
}

/// JSON error envelope wrapper for axum `Query` extractor rejections.
pub struct ApiHistoryQuery<T>(T);

impl<T, S> FromRequestParts<S> for ApiHistoryQuery<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|_| ApiError::bad_request("query parameters are invalid"))
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/infra/v1/network/changes", get(list_changes))
        .route("/api/v1/analytics/network/trends", get(get_trends))
        .route(
            "/api/infra/v1/network/watchlist",
            get(list_watchlist).post(create_watchlist),
        )
        .route(
            "/api/infra/v1/network/watchlist/{id}",
            delete(delete_watchlist),
        )
}

fn reject_as_of(as_of: Option<String>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(AS_OF_HISTORY_MESSAGE));
    }
    Ok(())
}

fn parse_timestamp(raw: &str, field: &'static str) -> Result<DateTime<Utc>, ApiError> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Ok(parsed.with_timezone(&Utc));
    }

    let bytes = raw.as_bytes();
    let strict_date = bytes.len() == 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..].iter().all(u8::is_ascii_digit);
    if strict_date && let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Ok(date
            .and_hms_opt(0, 0, 0)
            .expect("valid fixed time")
            .and_utc());
    }

    Err(ApiError::bad_request(format!(
        "{field} must be an ISO-8601 date or RFC3339 timestamp"
    )))
}

fn parse_range(
    from: Option<String>,
    to: Option<String>,
) -> Result<(DateTime<Utc>, DateTime<Utc>), ApiError> {
    let now = Utc::now();
    let to = match normalize(to) {
        Some(raw) => parse_timestamp(&raw, "to")?,
        None => now,
    };
    let from = match normalize(from) {
        Some(raw) => parse_timestamp(&raw, "from")?,
        None => to - Duration::days(DEFAULT_RANGE_DAYS),
    };

    if from > to {
        return Err(ApiError::bad_request("from must be on or before to"));
    }
    if to - from > Duration::days(MAX_RANGE_DAYS) {
        return Err(ApiError::bad_request(format!(
            "date range must not exceed {MAX_RANGE_DAYS} days"
        )));
    }
    Ok((from, to))
}

fn parse_limit(value: Option<String>) -> Result<i64, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(DEFAULT_LIMIT);
    };
    let parsed = raw
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("limit must be between 1 and 200"))?;
    if !(MIN_LIMIT..=MAX_LIMIT).contains(&parsed) {
        return Err(ApiError::bad_request("limit must be between 1 and 200"));
    }
    Ok(parsed)
}

fn parse_offset(value: Option<String>) -> Result<i64, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(0);
    };
    let parsed = raw
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("offset must be a non-negative integer"))?;
    if parsed < 0 {
        return Err(ApiError::bad_request(
            "offset must be a non-negative integer",
        ));
    }
    Ok(parsed)
}

fn parse_enum_filter(
    value: Option<String>,
    field: &str,
    allowed: &[&str],
    allowed_text: &str,
) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    let canonical = value.to_ascii_uppercase();
    if allowed.contains(&canonical.as_str()) {
        Ok(Some(canonical))
    } else {
        Err(ApiError::bad_request(format!(
            "{field} must be one of {allowed_text}"
        )))
    }
}

fn parse_trend_metric(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    let canonical = value.to_ascii_lowercase();
    if TREND_METRIC_VALUES.contains(&canonical.as_str()) {
        Ok(Some(canonical))
    } else {
        Err(ApiError::bad_request(format!(
            "metric must be one of {TREND_METRICS}"
        )))
    }
}

fn validate_entity_key(raw: &str) -> Result<String, ApiError> {
    let value = raw.trim();
    let count = value.chars().count();
    if !(1..=MAX_ENTITY_KEY_CHARS).contains(&count)
        || value.contains('@')
        || value.chars().any(char::is_control)
    {
        return Err(ApiError::bad_request(
            "entity_key must be 1 to 128 characters without control characters or @",
        ));
    }
    Ok(value.to_string())
}

fn parse_entity_key_filter(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(None);
    };
    validate_entity_key(&raw).map(Some)
}

fn parse_required_watchlist_enum(
    raw: Option<String>,
    field: &str,
    allowed: &[&str],
    allowed_text: &str,
) -> Result<String, ApiError> {
    let Some(raw) = raw else {
        return Err(ApiError::bad_request(format!(
            "{field} must be one of {allowed_text}"
        )));
    };
    let value = raw.trim();
    let canonical = value.to_ascii_uppercase();
    if value.is_empty() || !allowed.contains(&canonical.as_str()) {
        return Err(ApiError::bad_request(format!(
            "{field} must be one of {allowed_text}"
        )));
    }
    Ok(canonical)
}

fn validate_watchlist_create(
    payload: NetworkWatchlistCreateRequest,
) -> Result<WatchlistValues, ApiError> {
    let raw_watchdog_id = payload
        .watchdog_id
        .ok_or_else(|| ApiError::bad_request("watchdog_id is required"))?;
    let watchdog_id = Uuid::parse_str(raw_watchdog_id.trim())
        .map_err(|_| ApiError::bad_request("watchdog_id must be a valid UUID"))?;
    let entity_type = parse_required_watchlist_enum(
        payload.entity_type,
        "entity_type",
        WATCHLIST_ENTITY_TYPE_VALUES,
        WATCHLIST_ENTITY_TYPES,
    )?;
    let raw_entity_key = payload
        .entity_key
        .ok_or_else(|| ApiError::bad_request("entity_key is required"))?;
    let entity_key = validate_entity_key(&raw_entity_key)?;
    let change_filter = parse_required_watchlist_enum(
        payload.change_filter,
        "change_filter",
        WATCHLIST_CHANGE_FILTER_VALUES,
        WATCHLIST_CHANGE_FILTERS,
    )?;

    Ok(WatchlistValues {
        watchdog_id,
        entity_type,
        entity_key,
        change_filter,
    })
}

pub async fn list_changes(
    State(state): State<AppState>,
    ApiHistoryQuery(query): ApiHistoryQuery<NetworkChangesQuery>,
) -> Result<Json<Page<NetworkChangeEventSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let entity_type = parse_enum_filter(
        query.entity_type,
        "entity_type",
        CHANGE_ENTITY_TYPE_VALUES,
        CHANGE_ENTITY_TYPES,
    )?;
    let entity_key = parse_entity_key_filter(query.entity_key)?;
    let (from, to) = parse_range(query.from, query.to)?;
    let limit = parse_limit(query.limit)?;
    let offset = parse_offset(query.offset)?;

    let filters = ChangeFilters {
        entity_type,
        entity_key,
        from: from.date_naive(),
        to: to.date_naive(),
        limit,
        offset,
    };
    Ok(Json(
        network_history::list_changes(&state.db, &filters).await?,
    ))
}

pub async fn get_trends(
    State(state): State<AppState>,
    ApiHistoryQuery(query): ApiHistoryQuery<NetworkTrendsQuery>,
) -> Result<Json<NetworkTrendsResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let metric = parse_trend_metric(query.metric)?;
    let entity_type = parse_enum_filter(
        query.entity_type,
        "entity_type",
        TREND_ENTITY_TYPE_VALUES,
        TREND_ENTITY_TYPES,
    )?;
    let entity_key = parse_entity_key_filter(query.entity_key)?;
    let (from, to) = parse_range(query.from, query.to)?;

    let filters = TrendFilters {
        metric,
        entity_type,
        entity_key,
        from: from.date_naive(),
        to: to.date_naive(),
    };
    Ok(Json(
        network_history::load_trends(&state.db, &filters).await?,
    ))
}

pub async fn list_watchlist(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<Vec<NetworkWatchlistItem>>, ApiError> {
    Ok(Json(
        network_history::list_watchlist(&state.db, user.id).await?,
    ))
}

pub async fn create_watchlist(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(payload): Json<NetworkWatchlistCreateRequest>,
) -> Result<(StatusCode, Json<NetworkWatchlistItem>), ApiError> {
    let values = validate_watchlist_create(payload)?;
    match network_history::create_watchlist(&state.db, user.id, &values).await? {
        WatchlistCreateOutcome::Created(item) => Ok((StatusCode::CREATED, Json(item))),
        WatchlistCreateOutcome::Duplicate => {
            Err(ApiError::conflict("watchlist entry already exists"))
        }
        WatchlistCreateOutcome::LimitReached => Err(ApiError::conflict(format!(
            "watchlist limit of {MAX_WATCHLIST_ACTIVE_PER_USER} active entries reached"
        ))),
        WatchlistCreateOutcome::WatchdogNotFound => Err(ApiError::not_found("watchdog not found")),
    }
}

pub async fn delete_watchlist(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    ApiHistoryPath(id): ApiHistoryPath<i64>,
) -> Result<StatusCode, ApiError> {
    if id <= 0 {
        return Err(ApiError::bad_request("watchlist id must be positive"));
    }
    if network_history::deactivate_watchlist(&state.db, user.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("watchlist entry not found"))
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use uuid::Uuid;

    use super::*;

    #[test]
    fn enum_filters_normalize_case_and_reject_invalid() {
        assert_eq!(
            parse_enum_filter(
                Some(" route ".to_string()),
                "entity_type",
                CHANGE_ENTITY_TYPE_VALUES,
                CHANGE_ENTITY_TYPES,
            )
            .expect("route"),
            Some("ROUTE".to_string())
        );
        assert_eq!(
            parse_enum_filter(
                Some(" ".to_string()),
                "entity_type",
                TREND_ENTITY_TYPE_VALUES,
                TREND_ENTITY_TYPES,
            )
            .expect("blank"),
            None
        );
        assert!(
            parse_enum_filter(
                Some("BOGUS".to_string()),
                "entity_type",
                CHANGE_ENTITY_TYPE_VALUES,
                CHANGE_ENTITY_TYPES,
            )
            .is_err()
        );
        assert!(
            parse_enum_filter(
                Some("ASN".to_string()),
                "entity_type",
                TREND_ENTITY_TYPE_VALUES,
                TREND_ENTITY_TYPES,
            )
            .is_err()
        );
        assert_eq!(
            parse_trend_metric(Some(" ROUTES_ACTIVE ".to_string())).expect("metric"),
            Some("routes_active".to_string())
        );
        assert!(parse_trend_metric(Some("bogus".to_string())).is_err());
    }

    #[test]
    fn entity_key_validation_enforces_length_and_safe_characters() {
        assert_eq!(
            validate_entity_key("  route-1  ").expect("key"),
            "route-1".to_string()
        );
        assert_eq!(
            validate_entity_key(&"k".repeat(MAX_ENTITY_KEY_CHARS)).expect("max length"),
            "k".repeat(MAX_ENTITY_KEY_CHARS)
        );
        for invalid in ["", "   ", &"k".repeat(129), "bad@key", "bad\u{0007}key"] {
            assert!(validate_entity_key(invalid).is_err(), "{invalid}");
        }
        assert_eq!(
            parse_entity_key_filter(Some(" ".to_string())).expect("blank"),
            None
        );
    }

    #[test]
    fn range_validation_enforces_order_and_max_730_days() {
        let today = Utc::now().date_naive();
        let date = |offset: i64| {
            (today + Duration::days(offset))
                .format("%Y-%m-%d")
                .to_string()
        };
        let (from, to) = parse_range(Some(date(-730)), Some(date(0))).expect("max range");
        assert_eq!((to - from).num_days(), 730);
        assert!(parse_range(Some(date(-731)), Some(date(0))).is_err());
        assert!(parse_range(Some(date(1)), Some(date(0))).is_err());
        assert!(parse_range(Some("not-a-date".to_string()), None).is_err());
        assert!(parse_range(None, Some("2026-13-01".to_string())).is_err());
        let (from, to) = parse_range(None, None).expect("default range");
        assert_eq!((to - from).num_seconds(), 90 * 86_400);
        let (from, to) = parse_range(
            Some("2026-12-01T00:00:00Z".to_string()),
            Some("2026-12-02T12:30:00+01:00".to_string()),
        )
        .expect("rfc3339");
        assert_eq!(from.to_rfc3339(), "2026-12-01T00:00:00+00:00");
        assert_eq!(to.to_rfc3339(), "2026-12-02T11:30:00+00:00");

        // Mixed date-only and RFC3339 bounds are compared as UTC instants:
        // a date-only value is midnight UTC, so an inclusive 730-day span is
        // accepted and one extra second is rejected exactly as for date-only.
        let boundary_from = "2024-12-20";
        let boundary_to = "2026-12-20T00:00:00Z";
        let (from, to) = parse_range(
            Some(boundary_from.to_string()),
            Some(boundary_to.to_string()),
        )
        .expect("mixed boundary 730d");
        assert_eq!((to - from).num_days(), 730);
        assert!(
            parse_range(
                Some("2024-12-19T23:59:59Z".to_string()),
                Some(boundary_to.to_string()),
            )
            .is_err()
        );
        assert!(
            parse_range(
                Some(boundary_from.to_string()),
                Some("2026-12-20T00:00:01Z".to_string()),
            )
            .is_err()
        );
    }

    #[test]
    fn as_of_is_rejected_with_history_message() {
        assert!(reject_as_of(None).is_ok());
        let error = reject_as_of(Some("2026-01-01".to_string())).expect_err("as_of rejected");
        assert_eq!(error.to_string(), AS_OF_HISTORY_MESSAGE);
    }

    #[test]
    fn watchlist_payload_validation_trims_and_canonicalizes() {
        let watchdog_id = Uuid::new_v4();
        let values = validate_watchlist_create(NetworkWatchlistCreateRequest {
            watchdog_id: Some(format!(" {watchdog_id} ")),
            entity_type: Some(" route ".to_string()),
            entity_key: Some("  route-1  ".to_string()),
            change_filter: Some(" route_changed ".to_string()),
        })
        .expect("valid payload");
        assert_eq!(values.watchdog_id, watchdog_id);
        assert_eq!(values.entity_type, "ROUTE");
        assert_eq!(values.entity_key, "route-1");
        assert_eq!(values.change_filter, "ROUTE_CHANGED");

        for (watchdog, entity_type, entity_key, change_filter) in [
            (
                Some("bad".to_string()),
                Some("CITY".to_string()),
                Some("k".to_string()),
                Some("ANY".to_string()),
            ),
            (
                Some(watchdog_id.to_string()),
                None,
                Some("k".to_string()),
                Some("ANY".to_string()),
            ),
            (
                Some(watchdog_id.to_string()),
                Some("BOGUS".to_string()),
                Some("k".to_string()),
                Some("ANY".to_string()),
            ),
            (
                Some(watchdog_id.to_string()),
                Some("CITY".to_string()),
                None,
                Some("ANY".to_string()),
            ),
            (
                Some(watchdog_id.to_string()),
                Some("CITY".to_string()),
                Some("k".to_string()),
                Some("BOGUS".to_string()),
            ),
        ] {
            assert!(
                validate_watchlist_create(NetworkWatchlistCreateRequest {
                    watchdog_id: watchdog,
                    entity_type,
                    entity_key,
                    change_filter,
                })
                .is_err()
            );
        }
    }
}
