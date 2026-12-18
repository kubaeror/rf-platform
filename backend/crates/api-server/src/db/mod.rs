pub mod admin_audit;
pub mod amateur;
pub mod analytics;
pub mod aprs;
pub mod aviation;
pub mod broadcast;
pub mod bts;
pub mod bts_admin;
pub mod bts_quality;
pub mod cell_sites;
pub mod changes;
pub mod chirp;
pub mod data_sources;
pub mod data_status;
pub mod environment;
pub mod exports;
pub mod external;
pub mod infra;
pub mod ingest;
pub mod live;
pub mod lorawan;
pub mod los;
pub mod manual_imports;
pub mod maritime;
pub mod me;
pub mod mesh;
pub mod nearby;
pub mod notifications;
pub mod preferences;
pub mod propagation;
pub mod push;
pub mod request_log;
pub mod satellite_passes;
pub mod satellite_positions;
pub mod satellites;
pub mod scan;
pub mod search;
pub mod slo;
pub mod sources;
pub mod stations;
pub mod tiles;
pub mod watchdog_feed;
pub mod watchdogs;

use crate::error::ApiError;

/// Escape user text and wrap it in `%` wildcards for a bound `LIKE`/`ILIKE`
/// pattern used with `ESCAPE '\'`.
pub(crate) fn like_pattern(query: &str) -> String {
    let mut pattern = String::with_capacity(query.len() + 2);
    pattern.push('%');

    for character in query.chars() {
        if matches!(character, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(character);
    }

    pattern.push('%');
    pattern
}

/// Log a database failure and map it to the caller-supplied public message.
pub(crate) fn query_error(
    context: &'static str,
    log_message: &'static str,
    public_message: &'static str,
    error: sqlx::Error,
) -> ApiError {
    tracing::error!(%error, context = context, "{log_message}");
    ApiError::internal(public_message)
}

#[cfg(test)]
mod tests {
    use super::like_pattern;

    #[test]
    fn like_pattern_wraps_query_in_wildcards() {
        assert_eq!(like_pattern("radio"), "%radio%");
    }

    #[test]
    fn like_pattern_escapes_wildcards_and_backslashes() {
        assert_eq!(like_pattern("100%_\\"), "%100\\%\\_\\\\%");
    }

    #[test]
    fn like_pattern_leaves_ordinary_text_unchanged() {
        assert_eq!(like_pattern("Radio Kraków 101,5"), "%Radio Kraków 101,5%");
    }

    #[test]
    fn like_pattern_empty_query_is_only_wildcards() {
        assert_eq!(like_pattern(""), "%%");
    }
}
