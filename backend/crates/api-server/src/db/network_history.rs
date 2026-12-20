//! Wave 7 network history, trend analytics and watchlist query layer.
//!
//! Every change event and trend point is exposed only when its source joins
//! `source_catalog` with `enabled AND license_status = 'approved'` plus the
//! written-consent clause whenever `consent_required` is true. Pending,
//! disabled, rejected or unevidenced consent sources therefore contribute zero
//! rows, and trend source availability flips to gated.
//!
//! Trend series are keyed by `(metric, entity_type, entity_key, unit)`; the
//! dedupe partition includes `unit` so points in different units stay separate
//! series instead of being merged. History changes and trends operate on
//! stored source snapshots and do not apply current curation visibility rules
//! (SUPPRESS/MERGE/APPROXIMATE); only current endpoints do.
//!
//! Only allowlisted fields are selected. Stored `before`/`after` JSON objects
//! and changed field names are defensively sanitized (forbidden PII/raw keys
//! and email-like values are dropped) before serialization. Watchlist rows
//! are strictly scoped to the authenticated user; mutations validate watchdog
//! ownership inside a transaction and respect the 50-active-entry cap.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Map, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::query_error;
use crate::error::ApiError;
use crate::models::{
    NetworkChangeEventSummary, NetworkTrendPoint, NetworkTrendSeries, NetworkTrendsResponse,
    NetworkWatchlistItem, Page,
};

macro_rules! join_display_values {
    ($first:literal $(, $rest:literal)*) => {
        concat!($first $(, ", ", $rest)*)
    };
}

macro_rules! string_allowlist {
    ($const_name:ident, $values_name:ident, $first:literal $(, $rest:literal)* $(,)?) => {
        pub const $values_name: &[&str] = &[$first $(, $rest)*];
        pub const $const_name: &str = join_display_values!($first $(, $rest)*);
    };
}

// Accepted `entity_type` values for `GET /api/infra/v1/network/changes`.
string_allowlist!(
    CHANGE_ENTITY_TYPES,
    CHANGE_ENTITY_TYPE_LIST,
    "ROUTE",
    "LANDING",
    "FACILITY",
    "IXP",
    "MEMBER",
    "CITY",
    "OPERATOR",
    "COVERAGE_UNIT",
    "ASN",
);
// Accepted `entity_type` values for `GET /api/v1/analytics/network/trends`.
string_allowlist!(
    TREND_ENTITY_TYPES,
    TREND_ENTITY_TYPE_LIST,
    "COUNTRY",
    "CITY",
    "IXP",
    "ROUTE",
    "SOURCE",
    "COVERAGE",
);
// Accepted `metric` values for the trends endpoint.
string_allowlist!(
    TREND_METRICS,
    TREND_METRIC_LIST,
    "declared_ixp_speed_mbps",
    "operational_ixp_speed_mbps",
    "declared_ixp_port_count",
    "routes_active",
    "landings_active",
    "landings_external",
    "coverage_gigabit_pct",
    "coverage_5g_pct",
    "coverage_ftth_pct",
    "country_bandwidth_mbps",
    "country_bandwidth_bps_per_user",
    "measured_median_download_mbps",
    "measured_median_latency_ms",
);
// Accepted `entity_type` values for watchlist mutations.
string_allowlist!(
    WATCHLIST_ENTITY_TYPES,
    WATCHLIST_ENTITY_TYPE_LIST,
    "CITY",
    "COUNTRY",
    "IXP",
    "ROUTE",
    "SOURCE",
    "ASN",
);
// Accepted `change_filter` values for watchlist mutations.
string_allowlist!(
    WATCHLIST_CHANGE_FILTERS,
    WATCHLIST_CHANGE_FILTER_LIST,
    "ANY",
    "ROUTE_CHANGED",
    "CAPACITY_CHANGED",
    "COVERAGE_CHANGED",
    "OUTAGE",
    "FRESHNESS_STALE",
);
/// Maximum active watchlist entries per user.
pub const MAX_WATCHLIST_ACTIVE_PER_USER: i64 = 50;
/// Maximum number of trend series returned by one response.
pub const MAX_TREND_SERIES: i64 = 20;
/// Maximum number of points returned per trend series.
pub const MAX_TREND_POINTS: i64 = 730;

/// History disclaimer shared with the frontend contract.
pub const HISTORY_NOTICE: &str = "Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.";
/// Explicit explanation of the unweighted LAU median used for coverage
/// trends (`percent_median_units`).
pub const COVERAGE_MEDIAN_NOTICE: &str = "Metryki pokrycia (coverage_*_pct) to mediana udziału jednostek LAU (COVERAGE_PCT, percent_median_units) bez ważenia liczbą lokali — brak danych nie oznacza braku pokrycia.";

#[derive(Debug, Clone)]
pub struct ChangeFilters {
    pub entity_type: Option<String>,
    pub entity_key: Option<String>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone)]
pub struct TrendFilters {
    pub metric: Option<String>,
    pub entity_type: Option<String>,
    pub entity_key: Option<String>,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

#[derive(Debug, Clone)]
pub struct WatchlistValues {
    pub watchdog_id: Uuid,
    pub entity_type: String,
    pub entity_key: String,
    pub change_filter: String,
}

pub enum WatchlistCreateOutcome {
    Created(NetworkWatchlistItem),
    Duplicate,
    LimitReached,
    WatchdogNotFound,
}

/// Shared source-catalog gate clause for an aliased `source_catalog` row.
fn source_gate_clause(alias: &str) -> String {
    format!(
        "{alias}.enabled AND {alias}.license_status = 'approved' AND (NOT {alias}.consent_required OR ({alias}.consent_reference IS NOT NULL AND btrim({alias}.consent_reference) <> '' AND {alias}.consent_date IS NOT NULL))"
    )
}

fn change_from_sql() -> String {
    format!(
        r#"
    FROM network_change_events e
    JOIN source_catalog sc ON sc.key = e.source_key AND {gate}
    WHERE e.snapshot_date >= $1::date
      AND e.snapshot_date <= $2::date
      AND ($3::text IS NULL OR e.entity_type = $3::text)
      AND ($4::text IS NULL OR e.entity_key = $4::text)
"#,
        gate = source_gate_clause("sc"),
    )
}

fn changes_select_sql() -> String {
    format!(
        r#"
    SELECT e.id, e.entity_type, e.entity_id, e.entity_key, e.source_key,
           e.change_kind, e.changed_fields, e.before, e.after,
           e.snapshot_date, e.created_at
    FROM network_change_events e
    JOIN source_catalog sc ON sc.key = e.source_key AND {gate}
    WHERE e.snapshot_date >= $1::date
      AND e.snapshot_date <= $2::date
      AND ($3::text IS NULL OR e.entity_type = $3::text)
      AND ($4::text IS NULL OR e.entity_key = $4::text)
    ORDER BY e.snapshot_date DESC, e.created_at DESC, e.id DESC
    LIMIT $5 OFFSET $6
"#,
        gate = source_gate_clause("sc"),
    )
}

fn trend_points_sql() -> String {
    format!(
        r#"
    WITH gated_points AS (
        SELECT tp.metric, tp.entity_type, tp.entity_key, tp.unit,
               tp.period_date, tp.value::float8 AS value,
               tp.fetched_at, tp.id
        FROM network_trend_points tp
        JOIN source_catalog sc ON sc.key = tp.source_key AND {gate}
        WHERE tp.active
          AND tp.period_date >= $1::date
          AND tp.period_date <= $2::date
          AND ($3::text IS NULL OR tp.metric = $3::text)
          AND ($4::text IS NULL OR tp.entity_type = $4::text)
          AND ($5::text IS NULL OR tp.entity_key = $5::text)
    ),
    deduped AS (
        SELECT DISTINCT ON (metric, entity_type, entity_key, unit, period_date)
               metric, entity_type, entity_key, unit, period_date, value,
               fetched_at, id
        FROM gated_points
        ORDER BY metric ASC, entity_type ASC, entity_key ASC, unit ASC,
                 period_date ASC, fetched_at DESC, id DESC
    ),
    ranked AS (
        SELECT metric, entity_type, entity_key, unit, period_date, value,
               dense_rank() OVER (
                   ORDER BY metric ASC, entity_type ASC, entity_key ASC, unit ASC
               ) AS series_rank,
               row_number() OVER (
                   PARTITION BY metric, entity_type, entity_key, unit
                   ORDER BY period_date DESC
               ) AS point_rank
        FROM deduped
    )
    SELECT metric, entity_type, entity_key, unit, period_date, value
    FROM ranked
    WHERE series_rank <= $6
      AND point_rank <= $7
    ORDER BY metric ASC, entity_type ASC, entity_key ASC, unit ASC,
             period_date ASC
"#,
        gate = source_gate_clause("sc"),
    )
}

fn trend_source_available_sql() -> String {
    format!(
        r#"
    SELECT EXISTS (
        SELECT 1
        FROM network_trend_points tp
        JOIN source_catalog sc ON sc.key = tp.source_key AND {gate}
        WHERE tp.active
    )
"#,
        gate = source_gate_clause("sc"),
    )
}

const WATCHLIST_ITEM_COLUMNS: &str =
    "id, watchdog_id, entity_type, entity_key, change_filter, active, created_at, updated_at";

#[derive(Debug, sqlx::FromRow)]
struct ChangeEventRow {
    id: i64,
    entity_type: String,
    entity_id: i64,
    entity_key: Option<String>,
    source_key: String,
    change_kind: String,
    changed_fields: Vec<String>,
    before: Value,
    after: Value,
    snapshot_date: NaiveDate,
    created_at: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
struct TrendPointRow {
    metric: String,
    entity_type: String,
    entity_key: String,
    unit: String,
    period_date: NaiveDate,
    value: f64,
}

fn history_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network history query failed",
        "network history data unavailable",
        error,
    )
}

fn trends_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network trends query failed",
        "network trend data unavailable",
        error,
    )
}

fn watchlist_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network watchlist query failed",
        "network watchlist unavailable",
        error,
    )
}

fn normalized_key(key: &str) -> String {
    key.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// Conservative denylist for history JSON keys. Safe fields such as owners,
/// capacity, status, `location_precision` and `has_location` are preserved.
fn forbidden_json_key(raw_key: &str) -> bool {
    let key = normalized_key(raw_key);
    matches!(
        key.as_str(),
        "" | "raw"
            | "rawpayload"
            | "rawjson"
            | "payload"
            | "email"
            | "emailaddress"
            | "phone"
            | "phonenumber"
            | "contact"
            | "contacts"
            | "contactemail"
            | "contactphone"
            | "address"
            | "address1"
            | "address2"
            | "street"
            | "postcode"
            | "postalcode"
            | "lat"
            | "lon"
            | "latitude"
            | "longitude"
            | "coordinates"
            | "coords"
            | "geom"
            | "geometry"
            | "location"
            | "sourceurl"
            | "url"
            | "notes"
            | "note"
            | "secret"
            | "token"
            | "password"
            | "consentreference"
            | "consentdate"
            | "privacyreview"
            | "ip"
            | "ipaddress"
            | "ipaddr4"
            | "ipaddr6"
            | "uuid"
            | "targetendpoint"
            | "userid"
            | "websiteurl"
            | "latdeg"
            | "locations"
    ) || key.contains("email")
        || key.contains("phone")
        || key.contains("contact")
        || key.contains("address")
        || key.contains("postcode")
        || key.contains("postalcode")
        || key.contains("raw")
        || key.contains("secret")
        || key.contains("password")
        || key.contains("token")
        || key.contains("consent")
}

fn sanitize_nested_json(value: Value, depth: usize) -> Option<Value> {
    if depth > 4 {
        return None;
    }
    match value {
        Value::Object(map) => {
            let mut clean = Map::new();
            for (key, nested) in map {
                if forbidden_json_key(&key) {
                    continue;
                }
                if let Some(clean_nested) = sanitize_nested_json(nested, depth + 1) {
                    clean.insert(key, clean_nested);
                }
            }
            Some(Value::Object(clean))
        }
        Value::Array(items) => {
            let mut clean = Vec::new();
            for item in items.into_iter().take(100) {
                if let Some(clean_item) = sanitize_nested_json(item, depth + 1) {
                    clean.push(clean_item);
                }
            }
            Some(Value::Array(clean))
        }
        Value::String(text) => {
            if text.chars().count() > 512
                || text.contains('@')
                || text.chars().any(char::is_control)
            {
                None
            } else {
                Some(Value::String(text))
            }
        }
        other => Some(other),
    }
}

/// Sanitizes a stored history JSON object, returning an object even if the
/// stored value was malformed.
pub(crate) fn sanitize_change_json(value: Value) -> Value {
    match sanitize_nested_json(value, 0) {
        Some(Value::Object(map)) => Value::Object(map),
        _ => Value::Object(Map::new()),
    }
}

fn sanitize_changed_fields(fields: Vec<String>) -> Vec<String> {
    fields
        .into_iter()
        .filter_map(|field| {
            let trimmed = field.trim();
            (!trimmed.is_empty()
                && trimmed.chars().count() <= 128
                && !trimmed.chars().any(char::is_control)
                && !forbidden_json_key(trimmed))
            .then(|| trimmed.to_string())
        })
        .take(100)
        .collect()
}

fn sanitize_entity_key_value(raw: Option<String>) -> Option<String> {
    let value = raw?;
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 128
        || trimmed.contains('@')
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_string())
}

impl From<ChangeEventRow> for NetworkChangeEventSummary {
    fn from(row: ChangeEventRow) -> Self {
        Self {
            id: row.id,
            entity_type: row.entity_type,
            entity_id: row.entity_id,
            entity_key: sanitize_entity_key_value(row.entity_key),
            source_key: row.source_key,
            change_kind: row.change_kind,
            changed_fields: sanitize_changed_fields(row.changed_fields),
            before: sanitize_change_json(row.before),
            after: sanitize_change_json(row.after),
            snapshot_date: row.snapshot_date,
            created_at: row.created_at,
        }
    }
}

/// Lists source-gated change events in `[from, to]` ordered by
/// `snapshot_date DESC, created_at DESC, id DESC`.
pub async fn list_changes(
    pool: &PgPool,
    filters: &ChangeFilters,
) -> Result<Page<NetworkChangeEventSummary>, ApiError> {
    let rows = sqlx::query_as::<_, ChangeEventRow>(sqlx::AssertSqlSafe(changes_select_sql()))
        .bind(filters.from)
        .bind(filters.to)
        .bind(filters.entity_type.as_deref())
        .bind(filters.entity_key.as_deref())
        .bind(filters.limit)
        .bind(filters.offset)
        .fetch_all(pool)
        .await
        .map_err(|error| history_error("network changes list", error))?;

    let total = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
        "SELECT count(*)::bigint {}",
        change_from_sql()
    )))
    .bind(filters.from)
    .bind(filters.to)
    .bind(filters.entity_type.as_deref())
    .bind(filters.entity_key.as_deref())
    .fetch_one(pool)
    .await
    .map_err(|error| history_error("network changes count", error))?;

    Ok(Page {
        items: rows
            .into_iter()
            .map(NetworkChangeEventSummary::from)
            .collect(),
        total,
        limit: filters.limit,
        offset: filters.offset,
    })
}

fn trend_notices(series: &[NetworkTrendSeries]) -> Vec<String> {
    let mut notices = vec![HISTORY_NOTICE.to_string()];
    if series.iter().any(|series| {
        series.metric.starts_with("coverage_") || series.unit == "percent_median_units"
    }) {
        notices.push(COVERAGE_MEDIAN_NOTICE.to_string());
    }
    notices
}

/// Loads source-gated trend series filtered by optional metric/entity filters
/// and an inclusive period range. Series are capped at 20 and each series at
/// the latest 730 points, ordered by period date ascending.
pub async fn load_trends(
    pool: &PgPool,
    filters: &TrendFilters,
) -> Result<NetworkTrendsResponse, ApiError> {
    let generated_at = Utc::now();
    let rows = sqlx::query_as::<_, TrendPointRow>(sqlx::AssertSqlSafe(trend_points_sql()))
        .bind(filters.from)
        .bind(filters.to)
        .bind(filters.metric.as_deref())
        .bind(filters.entity_type.as_deref())
        .bind(filters.entity_key.as_deref())
        .bind(MAX_TREND_SERIES)
        .bind(MAX_TREND_POINTS)
        .fetch_all(pool)
        .await
        .map_err(|error| trends_error("network trends points", error))?;

    let source_available: bool =
        sqlx::query_scalar(sqlx::AssertSqlSafe(trend_source_available_sql()))
            .fetch_one(pool)
            .await
            .map_err(|error| trends_error("network trends availability", error))?;

    let mut series: Vec<NetworkTrendSeries> = Vec::new();
    let mut index: BTreeMap<(String, String, String, String), usize> = BTreeMap::new();
    for row in rows {
        let key = (
            row.metric.clone(),
            row.entity_type.clone(),
            row.entity_key.clone(),
            row.unit.clone(),
        );
        let series_index = *index.entry(key).or_insert_with(|| {
            let next = series.len();
            series.push(NetworkTrendSeries {
                metric: row.metric.clone(),
                entity_type: row.entity_type.clone(),
                entity_key: row.entity_key.clone(),
                unit: row.unit.clone(),
                points: Vec::new(),
            });
            next
        });
        series[series_index].points.push(NetworkTrendPoint {
            period_date: row.period_date,
            value: row.value,
        });
    }

    let available = !series.is_empty();
    let gated = !source_available;
    let notices = trend_notices(&series);

    Ok(NetworkTrendsResponse {
        generated_at,
        from: filters.from,
        to: filters.to,
        metrics: series,
        available,
        gated,
        notices,
    })
}

/// Lists the authenticated user's active watchlist entries in deterministic
/// `created_at ASC, id ASC` order.
pub async fn list_watchlist(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<NetworkWatchlistItem>, ApiError> {
    let sql = format!(
        "SELECT {WATCHLIST_ITEM_COLUMNS}
         FROM network_watchlist
         WHERE user_id = $1 AND active
         ORDER BY created_at ASC, id ASC"
    );
    sqlx::query_as::<_, NetworkWatchlistItem>(sqlx::AssertSqlSafe(sql))
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(|error| watchlist_error("network watchlist list", error))
}

/// Creates (or reactivates) a watchlist entry for the authenticated user.
/// The user row is locked to serialize per-user duplicate/limit checks.
pub async fn create_watchlist(
    pool: &PgPool,
    user_id: Uuid,
    values: &WatchlistValues,
) -> Result<WatchlistCreateOutcome, ApiError> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| watchlist_error("network watchlist transaction", error))?;

    sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| watchlist_error("network watchlist user lock", error))?;

    let watchdog_owned: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM watchdogs WHERE id = $1 AND user_id = $2
         )",
    )
    .bind(values.watchdog_id)
    .bind(user_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| watchlist_error("network watchlist watchdog check", error))?;
    if !watchdog_owned {
        transaction
            .rollback()
            .await
            .map_err(|error| watchlist_error("network watchlist rollback", error))?;
        return Ok(WatchlistCreateOutcome::WatchdogNotFound);
    }

    let existing_active: Option<bool> = sqlx::query_scalar(
        "SELECT active
         FROM network_watchlist
         WHERE user_id = $1
           AND watchdog_id = $2
           AND entity_type = $3
           AND entity_key = $4
           AND change_filter = $5
         FOR UPDATE",
    )
    .bind(user_id)
    .bind(values.watchdog_id)
    .bind(&values.entity_type)
    .bind(&values.entity_key)
    .bind(&values.change_filter)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| watchlist_error("network watchlist duplicate check", error))?;
    if existing_active == Some(true) {
        transaction
            .rollback()
            .await
            .map_err(|error| watchlist_error("network watchlist rollback", error))?;
        return Ok(WatchlistCreateOutcome::Duplicate);
    }

    let active_count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM network_watchlist WHERE user_id = $1 AND active",
    )
    .bind(user_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| watchlist_error("network watchlist limit check", error))?;
    if active_count >= MAX_WATCHLIST_ACTIVE_PER_USER {
        transaction
            .rollback()
            .await
            .map_err(|error| watchlist_error("network watchlist rollback", error))?;
        return Ok(WatchlistCreateOutcome::LimitReached);
    }

    let item = if existing_active.is_some() {
        let sql = format!(
            "UPDATE network_watchlist
             SET active = true
             WHERE user_id = $1
               AND watchdog_id = $2
               AND entity_type = $3
               AND entity_key = $4
               AND change_filter = $5
             RETURNING {WATCHLIST_ITEM_COLUMNS}"
        );
        sqlx::query_as::<_, NetworkWatchlistItem>(sqlx::AssertSqlSafe(sql))
            .bind(user_id)
            .bind(values.watchdog_id)
            .bind(&values.entity_type)
            .bind(&values.entity_key)
            .bind(&values.change_filter)
            .fetch_one(&mut *transaction)
            .await
            .map_err(|error| watchlist_error("network watchlist reactivate", error))?
    } else {
        let sql = format!(
            "INSERT INTO network_watchlist (
                 user_id, watchdog_id, entity_type, entity_key, change_filter, active
             ) VALUES ($1, $2, $3, $4, $5, true)
             RETURNING {WATCHLIST_ITEM_COLUMNS}"
        );
        sqlx::query_as::<_, NetworkWatchlistItem>(sqlx::AssertSqlSafe(sql))
            .bind(user_id)
            .bind(values.watchdog_id)
            .bind(&values.entity_type)
            .bind(&values.entity_key)
            .bind(&values.change_filter)
            .fetch_one(&mut *transaction)
            .await
            .map_err(|error| watchlist_error("network watchlist insert", error))?
    };

    transaction
        .commit()
        .await
        .map_err(|error| watchlist_error("network watchlist commit", error))?;
    Ok(WatchlistCreateOutcome::Created(item))
}

/// Soft-deactivates one active watchlist entry owned by the authenticated user.
pub async fn deactivate_watchlist(pool: &PgPool, user_id: Uuid, id: i64) -> Result<bool, ApiError> {
    let updated = sqlx::query_scalar::<_, i64>(
        "UPDATE network_watchlist
         SET active = false
         WHERE id = $1 AND user_id = $2 AND active
         RETURNING id",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| watchlist_error("network watchlist delete", error))?;
    Ok(updated.is_some())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        COVERAGE_MEDIAN_NOTICE, HISTORY_NOTICE, forbidden_json_key, sanitize_change_json,
        sanitize_changed_fields, sanitize_entity_key_value, trend_notices,
    };
    use crate::models::NetworkTrendSeries;

    #[test]
    fn change_json_sanitizer_drops_forbidden_keys_and_email_values() {
        let cleaned = sanitize_change_json(json!({
            "capacity_gbps": 500.0,
            "status": "ACTIVE",
            "owners": ["Operator A"],
            "email": "secret@example.test",
            "raw_payload": "raw",
            "lat": 52.2,
            "lon": 21.0,
            "address": "ul. Testowa 1",
            "location_precision": "CITY",
            "has_location": true,
            "stats": {
                "port_count": 20,
                "contact": "+48123456789",
                "safe_name": "safe@example.test",
                "nested": {"postcode": "00-001", "ok": 1}
            }
        }));
        assert_eq!(
            cleaned,
            json!({
                "capacity_gbps": 500.0,
                "status": "ACTIVE",
                "owners": ["Operator A"],
                "location_precision": "CITY",
                "has_location": true,
                "stats": {"port_count": 20, "nested": {"ok": 1}}
            })
        );
        assert_eq!(sanitize_change_json(json!([1, 2])), json!({}));
        assert_eq!(sanitize_change_json(json!("text")), json!({}));
    }

    #[test]
    fn changed_fields_filter_forbidden_names_and_entity_key_length() {
        assert_eq!(
            sanitize_changed_fields(vec![
                "capacity_gbps".to_string(),
                " email ".to_string(),
                "  status  ".to_string(),
                "bad\u{0007}".to_string(),
                "target_endpoint".to_string(),
                "user_id".to_string(),
                "website_url".to_string(),
                "lat_deg".to_string(),
                "locations".to_string(),
            ]),
            vec!["capacity_gbps".to_string(), "status".to_string()]
        );
        assert!(forbidden_json_key("owner_email"));
        assert!(forbidden_json_key("raw"));
        for key in [
            "target_endpoint",
            "user_id",
            "website_url",
            "lat_deg",
            "locations",
        ] {
            assert!(forbidden_json_key(key), "{key}");
        }
        assert!(!forbidden_json_key("location_precision"));
        assert!(!forbidden_json_key("has_location"));
        assert!(!forbidden_json_key("capacity_gbps"));
        assert_eq!(
            sanitize_entity_key_value(Some(" route:1 ".to_string())),
            Some("route:1".to_string())
        );
        assert_eq!(sanitize_entity_key_value(Some("bad@key".to_string())), None);
        assert_eq!(sanitize_entity_key_value(Some("k".repeat(129))), None);
    }

    #[test]
    fn notices_include_coverage_median_only_for_coverage_series() {
        assert_eq!(trend_notices(&[]), vec![HISTORY_NOTICE.to_string()]);
        let routes = NetworkTrendSeries {
            metric: "routes_active".to_string(),
            entity_type: "COUNTRY".to_string(),
            entity_key: "PL".to_string(),
            unit: "count".to_string(),
            points: Vec::new(),
        };
        assert_eq!(
            trend_notices(std::slice::from_ref(&routes)),
            vec![HISTORY_NOTICE.to_string()]
        );
        let coverage = NetworkTrendSeries {
            metric: "coverage_gigabit_pct".to_string(),
            unit: "percent_median_units".to_string(),
            ..routes
        };
        assert_eq!(
            trend_notices(&[coverage]),
            vec![
                HISTORY_NOTICE.to_string(),
                COVERAGE_MEDIAN_NOTICE.to_string(),
            ]
        );
    }
}
