//! Wave 7 current-only, source-gated outage, network quality and IXP traffic
//! JSON endpoints.
//!
//! `GET /api/infra/v1/network/outages`, `GET /api/v1/analytics/network/outages`
//! and `GET /api/v1/analytics/network/ixp-traffic` are authenticated, reject
//! `as_of` with the shared current-data message, validate every filter before
//! calling `db::network_outages`, never require CSRF for GET, and keep JSON
//! responses `Cache-Control: no-store` through the global middleware.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use chrono::{DateTime, Duration, NaiveDate, Utc};

use crate::AppState;
use crate::db::network_outages::{self, IxpTrafficFilters, OUTAGE_SCOPE_VALUES, OutageFilters};
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{
    NetworkIxpTrafficQuery, NetworkIxpTrafficResponse, NetworkOutageEventSummary,
    NetworkOutagesAnalyticsQuery, NetworkOutagesAnalyticsResponse, NetworkOutagesQuery, Page,
};
use crate::routes::normalize;

use super::network_routes::{parse_country, reject_as_of};

const MAX_RANGE_DAYS: i64 = 366;
const DEFAULT_RANGE_DAYS: i64 = 30;
const MIN_LIMIT: i64 = 1;
const MAX_LIMIT: i64 = 200;
const DEFAULT_LIMIT: i64 = 50;
const MIN_ASN: i64 = 1;
const MAX_ASN: i64 = 4_294_967_295;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/infra/v1/network/outages", get(list_outages))
        .route(
            "/api/v1/analytics/network/outages",
            get(get_outage_analytics),
        )
        .route(
            "/api/v1/analytics/network/ixp-traffic",
            get(get_ixp_traffic),
        )
}

fn parse_timestamp(
    raw: &str,
    field: &'static str,
    end_of_day: bool,
) -> Result<DateTime<Utc>, ApiError> {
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
        let timestamp = if end_of_day {
            date.and_hms_micro_opt(23, 59, 59, 999_999)
                .expect("valid fixed time")
        } else {
            date.and_hms_opt(0, 0, 0).expect("valid fixed time")
        }
        .and_utc();
        return Ok(timestamp);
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
        Some(raw) => parse_timestamp(&raw, "to", true)?,
        None => now,
    };
    let from = match normalize(from) {
        Some(raw) => parse_timestamp(&raw, "from", false)?,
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

fn parse_asn(value: Option<String>) -> Result<Option<i64>, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(None);
    };
    let invalid = || ApiError::bad_request(format!("asn must be between {MIN_ASN} and {MAX_ASN}"));
    let parsed = raw.parse::<i64>().map_err(|_| invalid())?;
    if !(MIN_ASN..=MAX_ASN).contains(&parsed) {
        return Err(invalid());
    }
    Ok(Some(parsed))
}

fn parse_scope(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    match value.to_ascii_uppercase().as_str() {
        "COUNTRY" => Ok(Some("COUNTRY".to_string())),
        "ASN" => Ok(Some("ASN".to_string())),
        _ => Err(ApiError::bad_request(format!(
            "scope must be one of {OUTAGE_SCOPE_VALUES}"
        ))),
    }
}

fn parse_ixp_id(value: Option<String>) -> Result<Option<i64>, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(None);
    };
    let parsed = raw
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("ixp_id must be positive"))?;
    if parsed <= 0 {
        return Err(ApiError::bad_request("ixp_id must be positive"));
    }
    Ok(Some(parsed))
}

pub async fn list_outages(
    State(state): State<AppState>,
    Query(query): Query<NetworkOutagesQuery>,
) -> Result<Json<Page<NetworkOutageEventSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let country = parse_country(query.country)?;
    let asn = parse_asn(query.asn)?;
    let scope = parse_scope(query.scope)?;
    let (from, to) = parse_range(query.from, query.to)?;
    let limit = parse_limit(query.limit)?;
    let offset = parse_offset(query.offset)?;

    let filters = OutageFilters {
        country,
        asn,
        scope,
        from,
        to,
    };
    Ok(Json(
        network_outages::list_outages(&state.db, &filters, Pagination { limit, offset }).await?,
    ))
}

pub async fn get_outage_analytics(
    State(state): State<AppState>,
    Query(query): Query<NetworkOutagesAnalyticsQuery>,
) -> Result<Json<NetworkOutagesAnalyticsResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let country = parse_country(query.country)?;
    let (from, to) = parse_range(query.from, query.to)?;

    Ok(Json(
        network_outages::load_outage_analytics(&state.db, country.as_deref(), from, to).await?,
    ))
}

pub async fn get_ixp_traffic(
    State(state): State<AppState>,
    Query(query): Query<NetworkIxpTrafficQuery>,
) -> Result<Json<NetworkIxpTrafficResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let ixp_id = parse_ixp_id(query.ixp_id)?;
    let (from, to) = parse_range(query.from, query.to)?;
    let limit = parse_limit(query.limit)?;

    let filters = IxpTrafficFilters { ixp_id, from, to };
    Ok(Json(
        network_outages::load_ixp_traffic(&state.db, &filters, limit).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validators_accept_documented_shapes_and_reject_invalid_values() {
        assert_eq!(parse_limit(None).expect("default"), 50);
        assert_eq!(parse_limit(Some(" 1 ".to_string())).expect("min"), 1);
        assert_eq!(parse_limit(Some("200".to_string())).expect("max"), 200);
        for invalid in ["0", "201", "-1", "abc"] {
            assert!(parse_limit(Some(invalid.to_string())).is_err(), "{invalid}");
        }

        assert_eq!(parse_offset(None).expect("default"), 0);
        assert_eq!(parse_offset(Some("15".to_string())).expect("ok"), 15);
        for invalid in ["-1", "abc"] {
            assert!(
                parse_offset(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }

        assert_eq!(parse_asn(None).expect("absent"), None);
        assert_eq!(
            parse_asn(Some("64500".to_string())).expect("asn"),
            Some(64_500)
        );
        for invalid in ["0", "-1", "4294967296", "abc"] {
            assert!(parse_asn(Some(invalid.to_string())).is_err(), "{invalid}");
        }

        assert_eq!(parse_scope(None).expect("absent"), None);
        assert_eq!(
            parse_scope(Some(" country ".to_string())).expect("scope"),
            Some("COUNTRY".to_string())
        );
        assert_eq!(
            parse_scope(Some("asn".to_string())).expect("scope"),
            Some("ASN".to_string())
        );
        assert!(parse_scope(Some("BOGUS".to_string())).is_err());

        assert_eq!(parse_ixp_id(None).expect("absent"), None);
        assert_eq!(parse_ixp_id(Some("12".to_string())).expect("id"), Some(12));
        for invalid in ["0", "-1", "abc"] {
            assert!(
                parse_ixp_id(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn date_range_parser_accepts_iso_dates_and_rfc3339_with_bounds() {
        let (from, to) = parse_range(
            Some("2026-12-01".to_string()),
            Some("2026-12-31".to_string()),
        )
        .expect("valid date range");
        assert_eq!(from.to_rfc3339(), "2026-12-01T00:00:00+00:00");
        assert_eq!(to.to_rfc3339(), "2026-12-31T23:59:59.999999+00:00");

        let (from, to) = parse_range(
            Some("2026-12-17T01:00:00+01:00".to_string()),
            Some("2026-12-17T12:00:00Z".to_string()),
        )
        .expect("valid RFC3339 range");
        assert_eq!(from.to_rfc3339(), "2026-12-17T00:00:00+00:00");
        assert_eq!(to.to_rfc3339(), "2026-12-17T12:00:00+00:00");

        for (from, to) in [
            (Some("not-a-date"), Some("2026-12-31")),
            (Some("2026-12-01"), Some("2026-13-01")),
            (Some("2026-02-01"), Some("2026-01-01")),
            (Some("2025-01-01"), Some("2026-01-03")),
        ] {
            assert!(
                parse_range(from.map(str::to_string), to.map(str::to_string)).is_err(),
                "{from:?}..{to:?}"
            );
        }
    }
}
