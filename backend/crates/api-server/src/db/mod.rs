pub mod admin_audit;
pub mod amateur;
pub mod analytics;
pub mod aprs;
pub mod aviation;
pub mod backup_runs;
pub mod broadcast;
pub mod bts;
pub mod bts_admin;
pub mod bts_analytics;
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
pub mod network;
pub mod network_analytics;
pub mod network_backbone_analytics;
pub mod network_bandwidth;
pub mod network_coverage;
pub mod network_curation;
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

use sqlx::QueryBuilder;
use sqlx::postgres::Postgres;

use crate::error::ApiError;

/// Escape user text for a bound `LIKE`/`ILIKE` pattern used with
/// `ESCAPE '\'`, without adding wildcards.
pub(crate) fn escape_like(query: &str) -> String {
    let mut escaped = String::with_capacity(query.len());
    for character in query.chars() {
        if matches!(character, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// Escape user text and wrap it in `%` wildcards for a bound `LIKE`/`ILIKE`
/// pattern used with `ESCAPE '\'`.
pub(crate) fn like_pattern(query: &str) -> String {
    format!("%{}%", escape_like(query))
}

/// Appends `expr LIKE '%' || rf_unaccent(lower($n)) || '%' ESCAPE '\'`.
///
/// `expr` must be the exact indexed expression, including `COALESCE`/aliases,
/// so PostgreSQL can use the matching `gin_trgm_ops` expression index. The
/// bound term is escaped for `LIKE` here; callers pass the raw normalized
/// query so similarity ranking uses the unescaped value.
pub(crate) fn push_search_contains(query: &mut QueryBuilder<Postgres>, expr: &str, term: &str) {
    query.push(expr);
    query.push(" LIKE '%' || rf_unaccent(lower(");
    query.push_bind(escape_like(term));
    query.push(")) || '%' ESCAPE '\\'");
}

/// Appends the prefix-match predicate used before substring matches in
/// relevance ordering: `expr LIKE rf_unaccent(lower($n)) || '%' ESCAPE '\'`.
/// The bound term is escaped for `LIKE` internally.
pub(crate) fn push_search_prefix(query: &mut QueryBuilder<Postgres>, expr: &str, term: &str) {
    query.push(expr);
    query.push(" LIKE rf_unaccent(lower(");
    query.push_bind(escape_like(term));
    query.push(")) || '%' ESCAPE '\\'");
}

/// Appends the deterministic global-search `ORDER BY`: prefix matches first,
/// then trigram similarity descending, then the group's name/identifier and
/// stable tie-breaker ascending. The prefix predicate uses the LIKE-escaped
/// query while `similarity()` receives the raw normalized query.
pub(crate) fn push_search_rank_order(
    query: &mut QueryBuilder<Postgres>,
    expr: &str,
    term: &str,
    name_expr: &str,
    id_expr: &str,
) {
    query.push(" ORDER BY (");
    push_search_prefix(query, expr, term);
    query.push(") DESC, similarity(");
    query.push(expr);
    query.push(", rf_unaccent(lower(");
    query.push_bind(term.to_string());
    query.push("))) DESC, ");
    query.push(name_expr);
    query.push(" ASC NULLS LAST, ");
    query.push(id_expr);
    query.push(" ASC");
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
    use super::{escape_like, like_pattern};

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

    #[test]
    fn escape_like_escapes_without_wrapping() {
        assert_eq!(escape_like("100%_\\"), "100\\%\\_\\\\");
        assert_eq!(escape_like("Radio Kraków 101,5"), "Radio Kraków 101,5");
        assert_eq!(escape_like(""), "");
    }

    #[test]
    fn search_helpers_bind_separate_like_and_similarity_terms() {
        let mut query = sqlx::QueryBuilder::<sqlx::postgres::Postgres>::new("");
        super::push_search_rank_order(&mut query, "expr", "100%_\\", "name", "id");
        let sql = query.sql().as_str().to_string();
        assert!(
            sql.contains("LIKE rf_unaccent(lower($1)) || '%' ESCAPE '\\'"),
            "prefix LIKE must bind its own escaped term: {sql}"
        );
        assert!(
            sql.contains("similarity(expr, rf_unaccent(lower($2)))"),
            "similarity must bind the raw normalized term separately: {sql}"
        );

        let mut contains = sqlx::QueryBuilder::<sqlx::postgres::Postgres>::new("");
        super::push_search_contains(&mut contains, "expr", "100%_\\");
        let sql = contains.sql().as_str().to_string();
        assert!(
            sql.contains("LIKE '%' || rf_unaccent(lower($1)) || '%' ESCAPE '\\'"),
            "contains LIKE must bind its escaped term: {sql}"
        );
    }
}
