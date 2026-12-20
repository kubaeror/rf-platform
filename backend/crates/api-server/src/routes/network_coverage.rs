//! Wave 7 current-only, source-gated country coverage JSON endpoints.
//!
//! `GET /api/infra/v1/network/coverage`,
//! `GET /api/infra/v1/network/coverage/packs` and
//! `GET /api/v1/analytics/network/coverage` are authenticated, reject `as_of`
//! with the shared current-data message, validate every enum/date/pagination
//! filter before calling `db::network_coverage`, never require CSRF for GET,
//! and keep JSON responses `Cache-Control: no-store`.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use chrono::NaiveDate;

use crate::AppState;
use crate::db::network_coverage::{
    self, COVERAGE_GEOGRAPHY_TYPES, COVERAGE_LEVELS, COVERAGE_METRICS, COVERAGE_SOURCES,
    COVERAGE_TECHNOLOGIES, CoverageFilters,
};
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{
    NetworkAsOfQuery, NetworkCoverageAnalyticsQuery, NetworkCoverageAnalyticsResponse,
    NetworkCoveragePackSummary, NetworkCoverageQuery, NetworkCoverageUnitSummary, Page,
};
use crate::routes::normalize;

use super::network_routes::{parse_country, reject_as_of};

const MIN_LIMIT: i64 = 1;
const MAX_LIMIT: i64 = 200;
const DEFAULT_LIMIT: i64 = 50;

const TECHNOLOGY_VALUES: [&str; 11] = [
    "FIXED", "FTTH", "FTTC", "DSL", "HFC", "FWA", "4G", "5G", "5G_SA", "VHCN", "GIGABIT",
];
const METRIC_VALUES: [&str; 6] = [
    "COVERAGE_PCT",
    "PREMISES_COVERED",
    "PREMISES_TOTAL",
    "TAKEUP_PCT",
    "MAX_DOWNLOAD_MBPS",
    "MEDIAN_DOWNLOAD_MBPS",
];
const LEVEL_VALUES: [&str; 4] = ["COUNTRY", "NUTS", "LAU", "MUNICIPALITY"];
const GEOGRAPHY_TYPE_VALUES: [&str; 3] = ["PREMISES", "OUTDOOR", "INDOOR"];
const SOURCE_VALUES: [&str; 4] = [
    "ARCEP_COVERAGE",
    "OFCOM_CONNECTED_NATIONS",
    "RTR_BROADBAND_ATLAS",
    "ANACOM_COVERAGE",
];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/infra/v1/network/coverage", get(list_coverage))
        .route(
            "/api/infra/v1/network/coverage/packs",
            get(list_coverage_packs),
        )
        .route(
            "/api/v1/analytics/network/coverage",
            get(get_coverage_analytics),
        )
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

fn parse_technology(value: Option<String>) -> Result<Option<String>, ApiError> {
    parse_enum_filter(
        value,
        "technology",
        &TECHNOLOGY_VALUES,
        COVERAGE_TECHNOLOGIES,
    )
}

fn parse_metric(value: Option<String>) -> Result<Option<String>, ApiError> {
    parse_enum_filter(value, "metric", &METRIC_VALUES, COVERAGE_METRICS)
}

fn parse_level(value: Option<String>) -> Result<Option<String>, ApiError> {
    parse_enum_filter(value, "level", &LEVEL_VALUES, COVERAGE_LEVELS)
}

fn parse_geography_type(value: Option<String>) -> Result<Option<String>, ApiError> {
    parse_enum_filter(
        value,
        "geography_type",
        &GEOGRAPHY_TYPE_VALUES,
        COVERAGE_GEOGRAPHY_TYPES,
    )
}

fn parse_source(value: Option<String>) -> Result<Option<String>, ApiError> {
    parse_enum_filter(value, "source", &SOURCE_VALUES, COVERAGE_SOURCES)
}

fn parse_period_date(value: Option<String>) -> Result<Option<NaiveDate>, ApiError> {
    let Some(raw) = normalize(value) else {
        return Ok(None);
    };
    let bytes = raw.as_bytes();
    let strict_date = bytes.len() == 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..].iter().all(u8::is_ascii_digit);
    if strict_date && let Ok(parsed) = NaiveDate::parse_from_str(&raw, "%Y-%m-%d") {
        return Ok(Some(parsed));
    }
    Err(ApiError::bad_request(
        "period_date must be an ISO-8601 date (YYYY-MM-DD)",
    ))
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

pub async fn list_coverage(
    State(state): State<AppState>,
    Query(query): Query<NetworkCoverageQuery>,
) -> Result<Json<Page<NetworkCoverageUnitSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let filters = CoverageFilters {
        country: parse_country(query.country)?,
        technology: parse_technology(query.technology)?,
        metric: parse_metric(query.metric)?,
        level: parse_level(query.level)?,
        geography_type: parse_geography_type(query.geography_type)?,
        source: parse_source(query.source)?,
        period_date: parse_period_date(query.period_date)?,
    };
    let limit = parse_limit(query.limit)?;
    let offset = parse_offset(query.offset)?;

    Ok(Json(
        network_coverage::list_coverage(&state.db, &filters, Pagination { limit, offset }).await?,
    ))
}

pub async fn list_coverage_packs(
    State(state): State<AppState>,
    Query(query): Query<NetworkAsOfQuery>,
) -> Result<Json<Vec<NetworkCoveragePackSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    Ok(Json(
        network_coverage::load_coverage_packs(&state.db).await?,
    ))
}

pub async fn get_coverage_analytics(
    State(state): State<AppState>,
    Query(query): Query<NetworkCoverageAnalyticsQuery>,
) -> Result<Json<NetworkCoverageAnalyticsResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let country = parse_country(query.country)?;
    let technology = parse_technology(query.technology)?;

    Ok(Json(
        network_coverage::load_coverage_analytics(
            &state.db,
            country.as_deref(),
            technology.as_deref(),
        )
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_validators_accept_allowlists_dates_and_pagination() {
        assert_eq!(
            parse_technology(Some(" ftth ".to_string())).expect("tech"),
            Some("FTTH".to_string())
        );
        assert_eq!(
            parse_metric(Some("coverage_pct".to_string())).expect("metric"),
            Some("COVERAGE_PCT".to_string())
        );
        assert_eq!(
            parse_level(Some("lau".to_string())).expect("level"),
            Some("LAU".to_string())
        );
        assert_eq!(
            parse_geography_type(Some("outdoor".to_string())).expect("geography"),
            Some("OUTDOOR".to_string())
        );
        assert_eq!(
            parse_source(Some(" anacom_coverage ".to_string())).expect("source"),
            Some("ANACOM_COVERAGE".to_string())
        );
        assert_eq!(
            parse_period_date(Some("2026-09-30".to_string())).expect("date"),
            Some(NaiveDate::from_ymd_opt(2026, 9, 30).expect("valid date"))
        );
        assert_eq!(parse_period_date(None).expect("absent"), None);
        assert_eq!(parse_limit(None).expect("default"), 50);
        assert_eq!(parse_limit(Some("1".to_string())).expect("min"), 1);
        assert_eq!(parse_limit(Some("200".to_string())).expect("max"), 200);
        assert_eq!(parse_offset(None).expect("default"), 0);
        assert_eq!(parse_offset(Some("12".to_string())).expect("offset"), 12);

        for invalid in ["UNKNOWN", "5G-SA"] {
            assert!(parse_technology(Some(invalid.to_string())).is_err());
        }
        for invalid in ["AVG", "DOWNLOAD"] {
            assert!(parse_metric(Some(invalid.to_string())).is_err());
        }
        for invalid in ["REGION", "NUTS3"] {
            assert!(parse_level(Some(invalid.to_string())).is_err());
        }
        assert!(parse_geography_type(Some("ADDRESS".to_string())).is_err());
        for invalid in ["TEST_PENDING", "IT_AGCOM_COVERAGE", "EU_BROADBAND_COVERAGE"] {
            assert!(parse_source(Some(invalid.to_string())).is_err());
        }
        for invalid in ["2026-13-01", "2026-02-30", "20260930", "2026-9-30"] {
            assert!(parse_period_date(Some(invalid.to_string())).is_err());
        }
        for invalid in ["0", "201", "-1", "abc"] {
            assert!(parse_limit(Some(invalid.to_string())).is_err());
        }
        for invalid in ["-1", "abc"] {
            assert!(parse_offset(Some(invalid.to_string())).is_err());
        }
    }
}
