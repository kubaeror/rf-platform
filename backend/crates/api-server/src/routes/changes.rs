//! Time-analytics JSON endpoints: BTS site-event feed and historical station
//! diff.
//!
//! Both routes are protected and registered alongside the existing
//! `/api/v1/bts/{site_key}` and `/api/v1/stations/{id}` routes; the static
//! paths take priority in the Axum/matcher router. Responses carry no raw
//! source payloads and `BtsSiteEventSummary` never exposes stored `summary`.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use chrono::NaiveDate;

use crate::AppState;
use crate::db::changes;
use crate::error::ApiError;
use crate::models::{
    BtsEventsQuery, BtsSiteEventSummary, Page, StationDiffQuery, StationDiffResponse,
};
use crate::routes::{normalize, pagination};

/// Event types accepted by the BTS events feed filter.
const EVENT_TYPES: [&str; 4] = ["BTS_NEW", "BTS_CHANGED", "BTS_MATCH_CHANGED", "BTS_EXPIRED"];

/// Maximum inclusive distance between the two diff snapshot dates.
const MAX_DIFF_DAYS: i64 = 3660;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/bts/events", get(list_bts_events))
        .route("/api/v1/stations/diff", get(get_station_diff))
}

/// Protected BTS site-event feed, newest first. The `BTS_MATCH` source gate
/// returns an empty page with `total = 0` when the source is disabled,
/// pending, or not licence-approved.
pub async fn list_bts_events(
    State(state): State<AppState>,
    Query(query): Query<BtsEventsQuery>,
) -> Result<Json<Page<BtsSiteEventSummary>>, ApiError> {
    let event_type = parse_event_type(query.event_type)?;
    let site_key = parse_site_key(query.site_key)?;
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        changes::list_bts_events(&state.db, event_type, site_key.as_deref(), page).await?,
    ))
}

/// Protected historical station diff between two snapshot dates.
pub async fn get_station_diff(
    State(state): State<AppState>,
    Query(query): Query<StationDiffQuery>,
) -> Result<Json<StationDiffResponse>, ApiError> {
    let (from, to) = parse_diff_dates(query.from, query.to)?;
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        changes::station_diff(&state.db, from, to, page).await?,
    ))
}

fn parse_event_type(value: Option<String>) -> Result<Option<&'static str>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    // Case-sensitive allowlist: values must already be the documented uppercase
    // event names (blank/whitespace stays absent via the shared convention).
    EVENT_TYPES
        .iter()
        .copied()
        .find(|event_type| *event_type == value)
        .map(Some)
        .ok_or_else(|| {
            ApiError::bad_request(format!(
                "event_type must be one of {}",
                EVENT_TYPES.join(", ")
            ))
        })
}

fn parse_site_key(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    if valid_site_key(&value) {
        Ok(Some(value))
    } else {
        Err(ApiError::bad_request(
            "site_key must match ^(uke:[0-9a-f]{16}|cell:[0-9]+)$",
        ))
    }
}

fn valid_site_key(value: &str) -> bool {
    if let Some(hex) = value.strip_prefix("uke:") {
        return hex.len() == 16
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    }

    value.strip_prefix("cell:").is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn parse_diff_dates(
    from: Option<String>,
    to: Option<String>,
) -> Result<(NaiveDate, NaiveDate), ApiError> {
    let from_raw = normalize(from).ok_or_else(|| ApiError::bad_request("from is required"))?;
    let to_raw = normalize(to).ok_or_else(|| ApiError::bad_request("to is required"))?;

    let from = parse_iso_date(&from_raw, "from")?;
    let to = parse_iso_date(&to_raw, "to")?;

    if from > to {
        return Err(ApiError::bad_request("from must be on or before to"));
    }
    if (to - from).num_days() > MAX_DIFF_DAYS {
        return Err(ApiError::bad_request(format!(
            "date range must not exceed {MAX_DIFF_DAYS} days"
        )));
    }

    Ok((from, to))
}

fn parse_iso_date(raw: &str, field: &'static str) -> Result<NaiveDate, ApiError> {
    let bytes = raw.as_bytes();
    let strict_format = bytes.len() == 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..].iter().all(u8::is_ascii_digit);
    if !strict_format {
        return Err(ApiError::bad_request(format!(
            "{field} must be a YYYY-MM-DD date"
        )));
    }

    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| ApiError::bad_request(format!("{field} must be a YYYY-MM-DD date")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn event_type_filter_accepts_only_the_allowlist() {
        for (input, expected) in [
            (Some("BTS_NEW"), Some("BTS_NEW")),
            (Some("BTS_CHANGED"), Some("BTS_CHANGED")),
            (Some(" BTS_MATCH_CHANGED "), Some("BTS_MATCH_CHANGED")),
            (Some("BTS_EXPIRED"), Some("BTS_EXPIRED")),
            (None, None),
            (Some("  "), None),
        ] {
            assert_eq!(
                parse_event_type(input.map(str::to_string)).expect("valid"),
                expected,
                "{input:?}"
            );
        }

        for invalid in [
            "BTS_UNKNOWN",
            "NEW",
            "bts_changed",
            "Bts_New",
            "BTS_NEW,BTS_CHANGED",
            "BTS_NEW/",
        ] {
            assert!(
                parse_event_type(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn site_key_filter_enforces_the_documented_shape() {
        for valid in [
            "uke:0123456789abcdef",
            "uke:ffffffffffffffff",
            "cell:1",
            "cell:4103",
        ] {
            assert_eq!(
                parse_site_key(Some(valid.to_string())).expect("valid"),
                Some(valid.to_string()),
                "{valid}"
            );
        }
        assert_eq!(parse_site_key(None).expect("absent"), None);
        assert_eq!(parse_site_key(Some("  ".to_string())).expect("blank"), None);

        for invalid in [
            "uke:0123456789ABCDEF",
            "uke:0123456789abcde",
            "uke:0123456789abcdef0",
            "uke:",
            "cell:",
            "cell:-1",
            "cell:12a",
            "cell:1.5",
            "office:12",
        ] {
            assert!(
                parse_site_key(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn diff_dates_must_be_present_valid_and_ordered() {
        assert_eq!(
            parse_diff_dates(
                Some("2026-01-01".to_string()),
                Some("2026-02-01".to_string())
            )
            .expect("valid"),
            (
                NaiveDate::from_ymd_opt(2026, 1, 1).expect("from"),
                NaiveDate::from_ymd_opt(2026, 2, 1).expect("to")
            )
        );

        for (from, to) in [
            (None, Some("2026-02-01")),
            (Some("2026-01-01"), None),
            (Some("2026-1-01"), Some("2026-02-01")),
            (Some("2026-01-01"), Some("2026-02-30")),
            (Some("2026-02-01"), Some("2026-01-01")),
            (Some("2026-01-01T00:00:00"), Some("2026-02-01")),
        ] {
            assert!(
                parse_diff_dates(from.map(str::to_string), to.map(str::to_string)).is_err(),
                "{from:?}..{to:?}"
            );
        }
    }

    #[test]
    fn diff_range_is_capped_at_3660_days() {
        let base = NaiveDate::from_ymd_opt(2016, 1, 1).expect("base");
        let max_to = base + Duration::days(MAX_DIFF_DAYS);
        assert!(
            parse_diff_dates(
                Some(base.format("%Y-%m-%d").to_string()),
                Some(max_to.format("%Y-%m-%d").to_string()),
            )
            .is_ok()
        );

        let too_far = base + Duration::days(MAX_DIFF_DAYS + 1);
        assert!(
            parse_diff_dates(
                Some(base.format("%Y-%m-%d").to_string()),
                Some(too_far.format("%Y-%m-%d").to_string()),
            )
            .is_err()
        );
    }
}
