//! Authenticated Mapbox Vector Tile endpoints.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, VARY};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use chrono::NaiveDate;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::AppState;
use crate::db::tiles::{self, TileCoords, TileLayer};
use crate::error::ApiError;
use crate::routes::normalize;

/// The earliest date accepted by `as_of`.
const MIN_AS_OF: (i32, u32, u32) = (2026, 1, 1);

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

/// Live tiles change with every ingest, so they are only briefly cacheable.
const LIVE_CACHE_CONTROL: &str = "private, max-age=60";

/// Live-feed tiles change on a shorter polling cadence.
const LIVE_LAYER_CACHE_CONTROL: &str = "private, max-age=30";

/// Satellite positions refresh with the 10-second map poll.
const SATELLITE_CACHE_CONTROL: &str = "private, max-age=10";

/// Historical tiles are immutable snapshots.
const HISTORICAL_CACHE_CONTROL: &str = "private, max-age=86400, immutable";

/// External-site categories rendered as tiles. OSM contributes TOWER,
/// ANTENNA, BTS, REPEATER, and OTHER; the UKE hotspot layer stays HOTSPOT.
const EXTERNAL_SITE_TILE_CATEGORIES: [&str; 6] =
    ["HOTSPOT", "TOWER", "ANTENNA", "BTS", "REPEATER", "OTHER"];

#[derive(Debug, Deserialize)]
pub struct TileQuery {
    pub as_of: Option<String>,
    pub category: Option<String>,
    pub source: Option<String>,
    #[serde(rename = "coverageMetric", alias = "coverage_metric")]
    pub coverage_metric: Option<String>,
}

pub fn router() -> Router<AppState> {
    // Axum 0.8 does not accept a static `.mvt` suffix in the pattern, so the
    // final segment is parsed with an optional suffix in `get_tile`.
    Router::new().route("/api/v1/map/tiles/{layer}/{z}/{x}/{y}", get(get_tile))
}

pub async fn get_tile(
    State(state): State<AppState>,
    Path((layer, z, x, y)): Path<(String, String, String, String)>,
    Query(query): Query<TileQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let layer =
        TileLayer::from_str(&layer).ok_or_else(|| ApiError::bad_request("unknown tile layer"))?;
    let coords = TileCoords::new(
        parse_coordinate("z", &z)?,
        parse_coordinate("x", &x)?,
        parse_coordinate("y", y.strip_suffix(".mvt").unwrap_or(&y))?,
    )?;
    if layer.is_current_only() && query.as_of.is_some() {
        let message = if layer.is_live() {
            "as_of is not supported for live data"
        } else {
            "as_of is not supported for current data"
        };
        return Err(ApiError::bad_request(message));
    }
    let category = parse_category(layer, query.category)?;
    let source = parse_source(layer, query.source)?;
    let _coverage_metric = parse_coverage_metric(query.coverage_metric)?;
    if layer == TileLayer::ExternalSites && category.is_none() && source.is_none() {
        return Err(ApiError::bad_request(
            "category or source is required for external_sites tiles",
        ));
    }
    let as_of = parse_as_of(query.as_of.as_deref())?;

    let tile = tiles::tile(
        &state.db,
        layer,
        coords,
        as_of,
        category.as_deref(),
        source.as_deref(),
    )
    .await?;

    let etag = format!("\"{}\"", hex::encode(Sha256::digest(&tile)));
    let cache_control = if layer == TileLayer::SatellitePositions {
        SATELLITE_CACHE_CONTROL
    } else if layer.is_live() {
        LIVE_LAYER_CACHE_CONTROL
    } else if as_of.is_some() {
        HISTORICAL_CACHE_CONTROL
    } else {
        LIVE_CACHE_CONTROL
    };

    if if_none_match_matches(&headers, &etag) {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [
                (ETAG, etag.as_str()),
                (CACHE_CONTROL, cache_control),
                (VARY, "Cookie"),
            ],
        )
            .into_response());
    }

    Ok((
        [
            (CONTENT_TYPE, MVT_CONTENT_TYPE),
            (ETAG, etag.as_str()),
            (CACHE_CONTROL, cache_control),
            (VARY, "Cookie"),
        ],
        tile,
    )
        .into_response())
}

/// Returns true when any `If-None-Match` header lists the given ETag or `*`.
///
/// The current validator and every candidate are compared weakly (`W/` is
/// ignored on both sides), all header lines are considered, and commas inside
/// a quoted opaque-tag are preserved instead of being treated as separators.
fn if_none_match_matches(headers: &HeaderMap, etag: &str) -> bool {
    let current = strip_weak_prefix(etag.trim());

    headers
        .get_all(IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| {
            split_etag_list(value).into_iter().any(|candidate| {
                let candidate = trim_ows(candidate);
                candidate == "*" || strip_weak_prefix(candidate) == current
            })
        })
}

fn strip_weak_prefix(etag: &str) -> &str {
    etag.strip_prefix("W/").unwrap_or(etag)
}

fn trim_ows(value: &str) -> &str {
    value.trim_matches(|character| character == ' ' || character == '\t')
}

/// Splits an `If-None-Match` value on commas outside quoted opaque-tags.
fn split_etag_list(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    let mut escaped = false;

    for (index, character) in value.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }

        match character {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                parts.push(&value[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }

    parts.push(&value[start..]);
    parts
}

fn parse_coordinate(name: &str, value: &str) -> Result<u32, ApiError> {
    value
        .parse::<u32>()
        .map_err(|_| ApiError::bad_request(format!("{name} must be a non-negative integer")))
}

/// Validate the category filter for layers that accept one. Layers without a
/// category simply ignore an unexpected parameter.
fn parse_category(layer: TileLayer, value: Option<String>) -> Result<Option<String>, ApiError> {
    let category = normalize(value);

    match layer {
        TileLayer::ExternalSites => {
            if let Some(category) = category {
                if !EXTERNAL_SITE_TILE_CATEGORIES.contains(&category.as_str()) {
                    return Err(ApiError::bad_request(
                        "category must be one of HOTSPOT, TOWER, ANTENNA, BTS, REPEATER, OTHER",
                    ));
                }
                Ok(Some(category))
            } else {
                Ok(None)
            }
        }
        TileLayer::BroadbandSites => {
            if category.is_some() {
                return Err(ApiError::bad_request(
                    "category is not supported for broadband_sites tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::BroadcastSites => {
            if category.is_some() {
                return Err(ApiError::bad_request(
                    "category is not supported for broadcast_sites tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::BroadcastDvbSites => {
            if category.is_some() {
                return Err(ApiError::bad_request(
                    "category is not supported for broadcast_dvb_sites tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::AmateurNodes => {
            if category.is_some() {
                return Err(ApiError::bad_request(
                    "category is not supported for amateur_nodes tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::MaritimeZones
        | TileLayer::MaritimePorts
        | TileLayer::MaritimeFeatures
        | TileLayer::Bathymetry
        | TileLayer::SeabedHabitats
        | TileLayer::HumanActivities => {
            if category.is_some() {
                return Err(ApiError::bad_request(
                    "category is not supported for maritime tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::AtlasProbes => {
            if category.is_some() {
                return Err(ApiError::bad_request(
                    "category is not supported for atlas_probes tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::CellSites | TileLayer::BtsSites | TileLayer::BtsClusters => {
            if category.is_some() {
                let message = match layer {
                    TileLayer::BtsSites => "category is not supported for bts_sites tiles",
                    TileLayer::BtsClusters => "category is not supported for bts_clusters tiles",
                    _ => "category is not supported for cell_sites tiles",
                };
                return Err(ApiError::bad_request(message));
            }
            Ok(None)
        }
        TileLayer::SatellitePositions => {
            if category.is_some() {
                return Err(ApiError::bad_request(
                    "category is not supported for satellite_positions tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::NetworkCities
        | TileLayer::NetworkCityBoundaries
        | TileLayer::NetworkFacilities
        | TileLayer::NetworkIxps
        | TileLayer::NetworkRoutes
        | TileLayer::NetworkLandingPoints
        | TileLayer::NetworkPerformance
        | TileLayer::NetworkCoverage
        | TileLayer::NetworkAsnPresence
        | TileLayer::NetworkOutageEvents => {
            if category.is_some() {
                return Err(ApiError::bad_request(format!(
                    "category is not supported for {} tiles",
                    layer.as_str()
                )));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// The optional source filter for the external-site layer. Maritime layers are
/// source-specific by name, so they reject `source` instead of silently
/// ignoring a filter that cannot change the result. Other layers ignore it, and
/// an empty value is treated as absent.
fn parse_source(layer: TileLayer, value: Option<String>) -> Result<Option<String>, ApiError> {
    let source = normalize(value);

    match layer {
        TileLayer::ExternalSites => Ok(source.map(|value| value.to_ascii_uppercase())),
        TileLayer::MaritimeZones
        | TileLayer::MaritimePorts
        | TileLayer::MaritimeFeatures
        | TileLayer::Bathymetry
        | TileLayer::SeabedHabitats
        | TileLayer::HumanActivities => {
            if source.is_some() {
                return Err(ApiError::bad_request(
                    "source is not supported for maritime tiles; each layer has a fixed source",
                ));
            }
            Ok(None)
        }
        TileLayer::AtlasProbes => {
            if source.is_some() {
                return Err(ApiError::bad_request(
                    "source is not supported for atlas_probes tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::CellSites | TileLayer::BtsSites | TileLayer::BtsClusters => {
            if source.is_some() {
                let message = match layer {
                    TileLayer::BtsSites => "source is not supported for bts_sites tiles",
                    TileLayer::BtsClusters => "source is not supported for bts_clusters tiles",
                    _ => "source is not supported for cell_sites tiles",
                };
                return Err(ApiError::bad_request(message));
            }
            Ok(None)
        }
        TileLayer::SatellitePositions => {
            if source.is_some() {
                return Err(ApiError::bad_request(
                    "source is not supported for satellite_positions tiles",
                ));
            }
            Ok(None)
        }
        TileLayer::NetworkCities
        | TileLayer::NetworkCityBoundaries
        | TileLayer::NetworkFacilities
        | TileLayer::NetworkIxps
        | TileLayer::NetworkRoutes
        | TileLayer::NetworkLandingPoints
        | TileLayer::NetworkPerformance
        | TileLayer::NetworkCoverage
        | TileLayer::NetworkAsnPresence
        | TileLayer::NetworkOutageEvents => {
            if source.is_some() {
                return Err(ApiError::bad_request(format!(
                    "source is not supported for {} tiles",
                    layer.as_str()
                )));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

const COVERAGE_METRICS: [&str; 4] = ["gigabit", "ftth", "5g", "fwa"];

/// Validate the optional `coverageMetric` selector used by the frontend to
/// choose which coverage percentage to colour. The value is validated for any
/// layer but only affects `network_coverage`; an absent/blank value defaults to
/// `gigabit` on the client.
fn parse_coverage_metric(value: Option<String>) -> Result<Option<String>, ApiError> {
    let metric = normalize(value);
    if let Some(metric) = metric.as_deref()
        && !COVERAGE_METRICS.contains(&metric)
    {
        return Err(ApiError::bad_request(
            "coverageMetric must be one of gigabit, ftth, 5g, fwa",
        ));
    }
    Ok(metric)
}

fn parse_as_of(value: Option<&str>) -> Result<Option<NaiveDate>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| ApiError::bad_request("as_of must be a YYYY-MM-DD date"))?;

    let min_as_of = NaiveDate::from_ymd_opt(MIN_AS_OF.0, MIN_AS_OF.1, MIN_AS_OF.2)
        .expect("minimum as_of date is valid");

    if date < min_as_of {
        return Err(ApiError::unprocessable(
            "as_of must be on or after 2026-01-01",
        ));
    }

    Ok(Some(date))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn if_none_match(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(IF_NONE_MATCH, value.parse().expect("valid header value"));
        }
        headers
    }

    #[test]
    fn weak_current_validator_matches_strong_and_weak_candidates() {
        assert!(if_none_match_matches(
            &if_none_match(&["\"abc\""]),
            "W/\"abc\""
        ));
        assert!(if_none_match_matches(
            &if_none_match(&["W/\"abc\""]),
            "W/\"abc\""
        ));
        assert!(if_none_match_matches(
            &if_none_match(&["\"abc\""]),
            "\"abc\""
        ));
        assert!(!if_none_match_matches(
            &if_none_match(&["\"def\""]),
            "W/\"abc\""
        ));
    }

    #[test]
    fn every_if_none_match_header_line_is_checked() {
        assert!(if_none_match_matches(
            &if_none_match(&["\"stale-one\"", "\"stale-two\"", "W/\"abc\""]),
            "\"abc\""
        ));
        assert!(!if_none_match_matches(
            &if_none_match(&["\"stale-one\"", "\"stale-two\""]),
            "\"abc\""
        ));
    }

    #[test]
    fn commas_inside_quoted_candidates_are_not_separators() {
        // A naive split would see `"abc"` after the comma and wrongly match.
        assert!(!if_none_match_matches(
            &if_none_match(&["\"a, \"abc\""]),
            "\"abc\""
        ));
        // A real second candidate after the quoted one still matches.
        assert!(if_none_match_matches(
            &if_none_match(&["\"a,b\", \"abc\""]),
            "\"abc\""
        ));
        assert!(if_none_match_matches(
            &if_none_match(&["\"a,b\", W/\"abc\""]),
            "\"abc\""
        ));
    }

    #[test]
    fn wildcard_matches_any_current_validator() {
        assert!(if_none_match_matches(&if_none_match(&["*"]), "\"abc\""));
        assert!(if_none_match_matches(&if_none_match(&[" \t* "]), "\"abc\""));
        assert!(!if_none_match_matches(
            &if_none_match(&["\"*\""]),
            "\"abc\""
        ));
    }
}
