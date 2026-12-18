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
pub mod bts_quality;
pub mod cell_sites;
pub mod changes;
pub mod chirp;
pub mod data_sources;
pub mod environment;
pub mod events;
pub mod exports;
pub mod external;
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
pub mod propagation;
pub mod push;
pub mod request_log;
pub mod satellites;
pub mod scan;
pub mod search;
pub mod slo;
pub mod sources;
pub mod stations;
pub mod watchdog_feed;
pub mod watchdogs;

use crate::db::stations::Pagination;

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
