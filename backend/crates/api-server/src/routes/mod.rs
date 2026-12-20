pub mod admin;
pub mod admin_alerts;
pub mod admin_audit;
pub mod amateur;
pub mod analytics;
pub mod aprs;
pub mod auth;
pub mod aviation;
pub mod broadcast;
pub mod bts;
pub mod bts_admin;
pub mod bts_analytics;
pub mod bts_quality;
pub mod cell_sites;
pub mod changes;
pub mod chirp;
pub mod data_sources;
pub mod environment;
pub mod events;
pub mod exports;
pub mod external;
pub mod flags;
pub mod infra;
pub mod live;
pub mod live_admin;
pub mod lorawan;
pub mod los;
pub mod manual_imports;
pub mod map;
pub mod maritime;
pub mod me;
pub mod mesh;
pub mod nearby;
pub mod network;
pub mod network_admin;
pub mod network_analytics;
pub mod network_backbone_analytics;
pub mod network_bandwidth;
pub mod network_coverage;
pub mod network_facility_context;
pub mod network_graph;
pub mod network_history;
pub mod network_outages;
pub mod network_routes;
pub mod network_routing;
pub mod notifications;
pub mod preferences;
pub mod propagation;
pub mod push;
pub mod request_log;
pub mod satellite_ics;
pub mod satellites;
pub mod scan;
pub mod search;
pub mod slo;
pub mod sources;
pub mod stations;
pub mod watchdog_feed;
pub mod watchdogs;

use std::collections::HashSet;

use crate::db::stations::Pagination;

/// Query keys accepted in a saved map view and in `default_map_query`.
///
/// This mirrors `MAP_SEARCH_PARAM_KEYS` in
/// `frontend/src/features/map/mapSearch.ts` (not `MAP_SESSION_PARAM_KEYS`,
/// which also carries the BTS `site` detail selection), plus the Wave 7
/// coverage metric and logical path-highlight keys. Only the durable map
/// search parameters are allowed.
pub(crate) const ALLOWED_MAP_QUERY_KEYS: [&str; 16] = [
    "as_of",
    "panel",
    "station",
    "live",
    "bts",
    "lat",
    "lon",
    "z",
    "layers",
    "panel_closed",
    "coverageMetric",
    "pathFrom",
    "pathTo",
    "pathMaxHops",
    "pathMinHops",
    "pathIndex",
];

pub(crate) const MAX_MAP_QUERY_CHARS: usize = 2000;

/// Validate the shared durable map-query syntax (without a leading `?`, up to
/// 2000 characters, allowlisted unique keys). Returns a fixed, user-facing
/// English safe reason on failure (never echoes raw input); callers attach the
/// route-specific error code. The frontend `mapQueryValidationError` helper
/// and fixture server should mirror these messages.
pub(crate) fn map_query_validation_error(raw: &str) -> Option<String> {
    if raw.starts_with('?') {
        return Some("query must not start with a leading '?'".to_string());
    }

    if raw.chars().count() > MAX_MAP_QUERY_CHARS {
        return Some(format!(
            "query must be at most {MAX_MAP_QUERY_CHARS} characters"
        ));
    }

    let mut seen = HashSet::new();
    for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
        if !ALLOWED_MAP_QUERY_KEYS.contains(&key.as_ref()) {
            return Some("query parameter is not allowed".to_string());
        }
        let is_coverage_metric = key == "coverageMetric";
        if !seen.insert(key.into_owned()) {
            return Some("query parameters must not repeat".to_string());
        }
        if is_coverage_metric {
            let metric = value.trim();
            if !metric.is_empty() && !matches!(metric, "gigabit" | "ftth" | "5g" | "fwa") {
                return Some("coverageMetric must be one of gigabit, ftth, 5g, fwa".to_string());
            }
        }
    }

    None
}

/// Trim a query-string value and treat an empty result as absent.
pub(crate) fn normalize(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Clamp a page request to the API's default and maximum page size.
pub(crate) fn pagination(limit: Option<u32>, offset: Option<u32>) -> Pagination {
    Pagination {
        limit: i64::from(limit.unwrap_or(50).clamp(1, 200)),
        offset: i64::from(offset.unwrap_or(0)),
    }
}

#[cfg(test)]
mod tests {
    use super::map_query_validation_error;

    #[test]
    fn accepts_wave7_map_query_keys_and_rejects_unknown_keys() {
        let query = "layers=network-coverage,path-highlight&coverageMetric=ftth\
                     &pathFrom=1&pathTo=2&pathMaxHops=4&pathMinHops=1&pathIndex=0";
        assert_eq!(map_query_validation_error(query), None);

        assert_eq!(
            map_query_validation_error("unknown=1"),
            Some("query parameter is not allowed".to_string())
        );
        assert_eq!(
            map_query_validation_error("site=uke:0123456789abcdef"),
            Some("query parameter is not allowed".to_string())
        );
        assert_eq!(
            map_query_validation_error("pathFrom=1&pathFrom=2"),
            Some("query parameters must not repeat".to_string())
        );
    }

    #[test]
    fn validates_coverage_metric_values() {
        for valid in ["gigabit", "ftth", "5g", "fwa", "", "%20ftth%20"] {
            let query = format!("coverageMetric={valid}");
            assert_eq!(map_query_validation_error(&query), None, "{valid}");
        }
        for invalid in ["GIGABIT", "bogus", "lte", "ftth%20x"] {
            let query = format!("coverageMetric={invalid}");
            assert_eq!(
                map_query_validation_error(&query),
                Some("coverageMetric must be one of gigabit, ftth, 5g, fwa".to_string()),
                "{invalid}"
            );
        }
    }
}
