//! Phase D1/Wave 2 coverage analytics endpoints.
//!
//! `GET /api/v1/analytics/coverage` is authenticated and read-only. It returns
//! the current UKE aggregate snapshot: active stations/channels per source,
//! band, operator, and voivodeship, plus quality gaps and enabled/approved
//! worker freshness, optionally narrowed by `band`, `region`, `operator`, and
//! `source`. `GET /api/v1/analytics/coverage/trends` returns monthly active
//! station/channel counts from the state-history mirrors.
//! `GET /api/v1/analytics/coverage/regions` returns the same filtered region
//! stats with simplified level-1 boundary GeoJSON for the choropleth. None of
//! the endpoints queries an external layer or `raw`, and current-data `as_of`
//! is rejected.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::analytics::{self, CoverageFilters, RegionFilter};
use crate::error::ApiError;
use crate::models::{
    CoverageQuery, CoverageResponse, CoverageTrendsQuery, CoverageTrendsResponse,
    RegionChoroplethResponse,
};
use crate::routes::normalize;

/// Default number of months returned by the trends endpoint.
pub const COVERAGE_TRENDS_DEFAULT_MONTHS: i64 = 12;

/// Inclusive bounds for the trends `months` query parameter.
pub const COVERAGE_TRENDS_MIN_MONTHS: i64 = 1;
pub const COVERAGE_TRENDS_MAX_MONTHS: i64 = 24;

/// Maximum source_type length accepted by the filter (matches the catalog).
const MAX_SOURCE_FILTER_CHARS: usize = 30;
/// Maximum operator-name length accepted by the filter (matches `operators.name`).
const MAX_OPERATOR_FILTER_CHARS: usize = 255;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/analytics/coverage", get(get_coverage))
        .route(
            "/api/v1/analytics/coverage/trends",
            get(get_coverage_trends),
        )
        .route(
            "/api/v1/analytics/coverage/regions",
            get(get_coverage_regions),
        )
}

/// The complete current-state coverage snapshot, optionally filtered.
pub async fn get_coverage(
    State(state): State<AppState>,
    Query(query): Query<CoverageQuery>,
) -> Result<Json<CoverageResponse>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let filters = parse_coverage_filters(query)?;

    Ok(Json(analytics::load_coverage(&state.db, &filters).await?))
}

/// Monthly historical coverage trend points for the newest available months.
pub async fn get_coverage_trends(
    State(state): State<AppState>,
    Query(query): Query<CoverageTrendsQuery>,
) -> Result<Json<CoverageTrendsResponse>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let months = parse_months(query.months)?;

    Ok(Json(
        analytics::load_coverage_trends(&state.db, months).await?,
    ))
}

/// Voivodeship/county choropleth features over the same filtered coverage set.
pub async fn get_coverage_regions(
    State(state): State<AppState>,
    Query(query): Query<CoverageQuery>,
) -> Result<Json<RegionChoroplethResponse>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let level = parse_level(query.level.clone())?;
    let filters = parse_coverage_filters(query)?;

    Ok(Json(
        analytics::load_coverage_regions(&state.db, &filters, level).await?,
    ))
}

fn parse_coverage_filters(query: CoverageQuery) -> Result<CoverageFilters, ApiError> {
    Ok(CoverageFilters {
        band: parse_band(query.band)?,
        region: parse_region(query.region)?,
        operator: parse_operator(query.operator)?,
        source: parse_source(query.source)?,
    })
}

fn parse_band(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    let candidate = value.to_ascii_uppercase();
    if analytics::BANDS.contains(&candidate.as_str()) {
        Ok(Some(candidate))
    } else {
        Err(ApiError::bad_request(format!(
            "band must be one of {}",
            analytics::BANDS.join(", ")
        )))
    }
}

fn parse_region(value: Option<String>) -> Result<Option<RegionFilter>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    if value == "none" {
        return Ok(Some(RegionFilter::Unassigned));
    }

    if (value.len() == 2 || value.len() == 4) && value.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(Some(RegionFilter::Code(value)))
    } else {
        Err(ApiError::bad_request(
            "region must be a two- or four-digit TERYT code or none",
        ))
    }
}

/// Boundary level for `/coverage/regions`: default 1 (voivodeships), 2
/// (counties). Any other value is a 400.
fn parse_level(value: Option<String>) -> Result<i16, ApiError> {
    match normalize(value).as_deref() {
        None | Some("1") => Ok(1),
        Some("2") => Ok(2),
        Some(_) => Err(ApiError::bad_request("level must be 1 or 2")),
    }
}

fn parse_operator(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    if value.chars().count() > MAX_OPERATOR_FILTER_CHARS {
        return Err(ApiError::bad_request(format!(
            "operator must be at most {MAX_OPERATOR_FILTER_CHARS} characters"
        )));
    }

    if value == "none" {
        Ok(Some(analytics::UNASSIGNED_OPERATOR.to_string()))
    } else {
        Ok(Some(value))
    }
}

fn parse_source(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    if value.chars().count() > MAX_SOURCE_FILTER_CHARS {
        return Err(ApiError::bad_request(format!(
            "source must be at most {MAX_SOURCE_FILTER_CHARS} characters"
        )));
    }

    Ok(Some(value))
}

fn parse_months(value: Option<String>) -> Result<i64, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(COVERAGE_TRENDS_DEFAULT_MONTHS);
    };

    let months = value.parse::<i64>().map_err(|_| {
        ApiError::bad_request(format!(
            "months must be an integer between {COVERAGE_TRENDS_MIN_MONTHS} and {COVERAGE_TRENDS_MAX_MONTHS}"
        ))
    })?;

    if !(COVERAGE_TRENDS_MIN_MONTHS..=COVERAGE_TRENDS_MAX_MONTHS).contains(&months) {
        return Err(ApiError::bad_request(format!(
            "months must be between {COVERAGE_TRENDS_MIN_MONTHS} and {COVERAGE_TRENDS_MAX_MONTHS}"
        )));
    }

    Ok(months)
}

/// Current-state analytics do not support time travel.
fn reject_as_of(as_of: Option<&str>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(
        band: Option<&str>,
        region: Option<&str>,
        operator: Option<&str>,
        source: Option<&str>,
    ) -> CoverageQuery {
        CoverageQuery {
            band: band.map(str::to_string),
            region: region.map(str::to_string),
            operator: operator.map(str::to_string),
            source: source.map(str::to_string),
            level: None,
            as_of: None,
        }
    }

    #[test]
    fn band_filter_accepts_only_the_allowlist_and_normalizes_case() {
        for (input, expected) in [
            (Some("HF"), Some("HF")),
            (Some("vhf"), Some("VHF")),
            (Some(" Uhf "), Some("UHF")),
            (Some("SHF"), Some("SHF")),
            (Some("EHF"), Some("EHF")),
            (None, None),
            (Some("   "), None),
        ] {
            assert_eq!(
                parse_band(input.map(str::to_string)).expect("valid"),
                expected.map(str::to_string),
                "{input:?}"
            );
        }

        for invalid in ["MF", "HFX", "HF,VHF", "1"] {
            assert!(parse_band(Some(invalid.to_string())).is_err(), "{invalid}");
        }
    }

    #[test]
    fn region_filter_accepts_two_or_four_digits_or_none() {
        assert_eq!(
            parse_region(Some("14".to_string())).expect("number"),
            Some(RegionFilter::Code("14".to_string()))
        );
        assert_eq!(
            parse_region(Some(" 02 ".to_string())).expect("trimmed"),
            Some(RegionFilter::Code("02".to_string()))
        );
        assert_eq!(
            parse_region(Some("1465".to_string())).expect("county"),
            Some(RegionFilter::Code("1465".to_string()))
        );
        assert_eq!(
            parse_region(Some(" 0221 ".to_string())).expect("trimmed county"),
            Some(RegionFilter::Code("0221".to_string()))
        );
        assert_eq!(
            parse_region(Some("none".to_string())).expect("unassigned"),
            Some(RegionFilter::Unassigned)
        );
        assert_eq!(parse_region(None).expect("absent"), None);
        assert_eq!(parse_region(Some("  ".to_string())).expect("blank"), None);

        for invalid in [
            "1", "146", "12345", "146501", "NONE", "14a", "a14", "146a", "a146", "14,16",
        ] {
            assert!(
                parse_region(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn level_defaults_to_one_and_accepts_only_one_or_two() {
        assert_eq!(parse_level(None).expect("default"), 1);
        assert_eq!(parse_level(Some("  ".to_string())).expect("blank"), 1);
        assert_eq!(parse_level(Some("1".to_string())).expect("level1"), 1);
        assert_eq!(parse_level(Some(" 2 ".to_string())).expect("level2"), 2);
        for invalid in ["0", "3", "2.0", "abc", "1465", "-1"] {
            assert!(parse_level(Some(invalid.to_string())).is_err(), "{invalid}");
        }
    }

    #[test]
    fn operator_filter_maps_none_and_bounds_length() {
        assert_eq!(parse_operator(None).expect("absent"), None);
        assert_eq!(parse_operator(Some("  ".to_string())).expect("blank"), None);
        assert_eq!(
            parse_operator(Some(" Operator A ".to_string())).expect("trimmed"),
            Some("Operator A".to_string())
        );
        assert_eq!(
            parse_operator(Some("none".to_string())).expect("unassigned"),
            Some("Nieprzypisane".to_string())
        );

        let max = "x".repeat(MAX_OPERATOR_FILTER_CHARS);
        assert!(parse_operator(Some(max)).is_ok());
        let too_long = "x".repeat(MAX_OPERATOR_FILTER_CHARS + 1);
        assert!(parse_operator(Some(too_long)).is_err());
    }

    #[test]
    fn source_filter_trims_and_bounds_thirty_characters() {
        assert_eq!(parse_source(None).expect("absent"), None);
        assert_eq!(parse_source(Some("  ".to_string())).expect("blank"), None);
        assert_eq!(
            parse_source(Some(" UKEFM ".to_string())).expect("trimmed"),
            Some("UKEFM".to_string())
        );

        let max = "x".repeat(MAX_SOURCE_FILTER_CHARS);
        assert!(parse_source(Some(max)).is_ok());
        let too_long = "x".repeat(MAX_SOURCE_FILTER_CHARS + 1);
        assert!(parse_source(Some(too_long)).is_err());
    }

    #[test]
    fn coverage_filters_default_to_empty_for_blank_values() {
        let filters = parse_coverage_filters(query(Some("  "), Some(""), Some("  "), Some(" ")))
            .expect("blank inputs are absent filters");
        assert!(filters.is_empty());

        let filters =
            parse_coverage_filters(query(Some("vhf"), Some("none"), Some("none"), Some("RRL")))
                .expect("filters");
        assert_eq!(
            filters,
            CoverageFilters {
                band: Some("VHF".to_string()),
                region: Some(RegionFilter::Unassigned),
                operator: Some("Nieprzypisane".to_string()),
                source: Some("RRL".to_string()),
            }
        );
    }

    #[test]
    fn months_default_and_bounds_are_enforced() {
        assert_eq!(parse_months(None).expect("default"), 12);
        assert_eq!(
            parse_months(Some("  ".to_string())).expect("blank default"),
            12
        );
        for valid in [1, 6, 12, 24] {
            assert_eq!(parse_months(Some(valid.to_string())).expect("valid"), valid);
        }
        for invalid in ["0", "25", "-1", "abc", "1.5", "12months"] {
            assert!(
                parse_months(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn as_of_is_rejected_for_current_analytics() {
        assert!(reject_as_of(None).is_ok());
        assert!(reject_as_of(Some("")).is_err());
        assert!(reject_as_of(Some("2026-01-01")).is_err());
    }
}
