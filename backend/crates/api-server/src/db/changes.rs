//! Time-analytics read queries: BTS site-event feed and historical station diff.
//!
//! The BTS event feed is gated on `BTS_MATCH` being enabled and licence-
//! approved, mirroring `/api/v1/bts`. It selects only API-safe event metadata;
//! `bts_site_events.summary` and any raw payload are never selected.
//!
//! The station diff reconstructs each station's latest `station_state_history`
//! row at or before `from` and `to` with `DISTINCT ON (station_id)` ordered by
//! `snapshot_date DESC, id DESC`, full-joins the two snapshots, and classifies
//! ADDED/REMOVED/CHANGED/UNCHANGED. `changed_fields` is derived in Rust from
//! the same field list and 1 m spherical location tolerance used by the SQL
//! classifier (`ST_DistanceSphere(...) <= 1.0` matches the haversine helper).

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::bts::bts_source_enabled;
use super::query_error;
use super::stations::Pagination;
use crate::error::ApiError;
use crate::models::{
    BtsSiteEventSummary, GeoPoint, Page, StationDiffItem, StationDiffResponse, StationDiffTotals,
};

/// Lists visible BTS site events newest first.
///
/// A disabled, pending, or unapproved `BTS_MATCH` source returns an empty page
/// with `total = 0` rather than an error, matching `/api/v1/bts`.
pub async fn list_bts_events(
    pool: &PgPool,
    event_type: Option<&str>,
    site_key: Option<&str>,
    page: Pagination,
) -> Result<Page<BtsSiteEventSummary>, ApiError> {
    if !bts_source_enabled(pool).await? {
        return Ok(Page {
            items: Vec::new(),
            total: 0,
            limit: page.limit,
            offset: page.offset,
        });
    }

    let mut rows_query = QueryBuilder::<Postgres>::new(
        "SELECT id, event_type, site_key, operator_key, match_state, confidence, \
                match_method, ST_Y(location::geometry)::float8 AS lat, \
                ST_X(location::geometry)::float8 AS lon, created_at \
         FROM bts_site_events WHERE TRUE",
    );
    push_event_filters(&mut rows_query, event_type, site_key);
    rows_query.push(" ORDER BY created_at DESC, id DESC LIMIT ");
    rows_query.push_bind(page.limit);
    rows_query.push(" OFFSET ");
    rows_query.push_bind(page.offset);

    let rows = rows_query
        .build_query_as::<BtsSiteEventRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "bts events list",
                "BTS events query failed",
                "BTS data unavailable",
                error,
            )
        })?;

    let mut count_query =
        QueryBuilder::<Postgres>::new("SELECT count(*) FROM bts_site_events WHERE TRUE");
    push_event_filters(&mut count_query, event_type, site_key);
    let total = count_query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "bts events count",
                "BTS events count failed",
                "BTS data unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(BtsSiteEventSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

fn push_event_filters(
    query: &mut QueryBuilder<Postgres>,
    event_type: Option<&str>,
    site_key: Option<&str>,
) {
    if let Some(event_type) = event_type {
        query.push(" AND event_type = ");
        query.push_bind(event_type.to_string());
    }
    if let Some(site_key) = site_key {
        query.push(" AND site_key = ");
        query.push_bind(site_key.to_string());
    }
}

#[derive(Debug, sqlx::FromRow)]
struct BtsSiteEventRow {
    id: i64,
    event_type: String,
    site_key: String,
    operator_key: String,
    match_state: String,
    confidence: i16,
    match_method: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    created_at: DateTime<Utc>,
}

impl From<BtsSiteEventRow> for BtsSiteEventSummary {
    fn from(row: BtsSiteEventRow) -> Self {
        Self {
            id: row.id,
            event_type: row.event_type,
            site_key: row.site_key,
            operator_key: row.operator_key,
            match_state: row.match_state,
            confidence: row.confidence,
            match_method: row.match_method,
            location: geo_point(row.lat, row.lon),
            created_at: row.created_at,
        }
    }
}

/// Shared CTE for the historical station diff. `$1` is `from`, `$2` is `to`.
const DIFF_CTE: &str = r#"
WITH from_state AS (
    SELECT DISTINCT ON (station_id)
           station_id, station_name, callsign, network_type, source_type,
           status::text AS status, operator_id, teryt_code, location
    FROM station_state_history
    WHERE snapshot_date <= $1
    ORDER BY station_id, snapshot_date DESC, id DESC
), to_state AS (
    SELECT DISTINCT ON (station_id)
           station_id, station_name, callsign, network_type, source_type,
           status::text AS status, operator_id, teryt_code, location
    FROM station_state_history
    WHERE snapshot_date <= $2
    ORDER BY station_id, snapshot_date DESC, id DESC
), joined AS (
    SELECT COALESCE(f.station_id, t.station_id) AS station_id,
           f.station_name AS from_station_name,
           t.station_name AS to_station_name,
           f.status AS from_status,
           t.status AS to_status,
           f.operator_id AS from_operator_id,
           t.operator_id AS to_operator_id,
           f.teryt_code AS from_teryt_code,
           t.teryt_code AS to_teryt_code,
           f.network_type AS from_network_type,
           t.network_type AS to_network_type,
           f.callsign AS from_callsign,
           t.callsign AS to_callsign,
           f.source_type AS from_source_type,
           t.source_type AS to_source_type,
           ST_Y(f.location::geometry)::float8 AS from_lat,
           ST_X(f.location::geometry)::float8 AS from_lon,
           ST_Y(t.location::geometry)::float8 AS to_lat,
           ST_X(t.location::geometry)::float8 AS to_lon,
           (f.station_id IS NULL) AS is_added,
           (t.station_id IS NULL) AS is_removed,
           (
               f.status IS DISTINCT FROM t.status
               OR f.station_name IS DISTINCT FROM t.station_name
               OR f.operator_id IS DISTINCT FROM t.operator_id
               OR f.teryt_code IS DISTINCT FROM t.teryt_code
               OR NOT (
                   (f.location IS NULL AND t.location IS NULL)
                   OR (f.location IS NOT NULL AND t.location IS NOT NULL
                       AND ST_DistanceSphere(
                           f.location::geometry, t.location::geometry
                       ) <= 1.0)
               )
               OR f.network_type IS DISTINCT FROM t.network_type
               OR f.callsign IS DISTINCT FROM t.callsign
               OR f.source_type IS DISTINCT FROM t.source_type
           ) AS field_changed
    FROM from_state f
    FULL OUTER JOIN to_state t ON t.station_id = f.station_id
), classified AS (
    -- `station_state_history` is append-only on insert/update: a station that
    -- disappeared from the live source is written with status EXPIRED at the
    -- first snapshot where it is missing. Treat that transition to EXPIRED as
    -- REMOVED (while an already-EXPIRED station stays UNCHANGED). `is_removed`
    -- also keeps the literal full-join REMOVED case if a state row is absent.
    SELECT j.*,
           CASE WHEN j.is_added THEN 'ADDED'
                WHEN j.is_removed
                     OR (j.from_status <> 'EXPIRED' AND j.to_status = 'EXPIRED')
                THEN 'REMOVED'
                WHEN j.field_changed THEN 'CHANGED'
                ELSE 'UNCHANGED' END AS change_kind
    FROM joined j
)
"#;

/// Loads historical totals and the paginated, deterministic changed list in one
/// statement so totals and the page come from the same query snapshot.
pub async fn station_diff(
    pool: &PgPool,
    from: NaiveDate,
    to: NaiveDate,
    page: Pagination,
) -> Result<StationDiffResponse, ApiError> {
    let sql = format!(
        "{DIFF_CTE}
         , totals AS (
             SELECT
                 count(*) FILTER (WHERE change_kind = 'ADDED')::bigint AS added,
                 count(*) FILTER (WHERE change_kind = 'REMOVED')::bigint AS removed,
                 count(*) FILTER (WHERE change_kind = 'CHANGED')::bigint AS changed,
                 count(*) FILTER (WHERE change_kind = 'UNCHANGED')::bigint AS unchanged
             FROM classified
         )
         SELECT t.added, t.removed, t.changed, t.unchanged,
                p.station_id, p.change_kind,
                p.from_station_name, p.to_station_name,
                p.from_status, p.to_status,
                p.from_operator_id, p.to_operator_id,
                p.from_teryt_code, p.to_teryt_code,
                p.from_network_type, p.to_network_type,
                p.from_callsign, p.to_callsign,
                p.from_source_type, p.to_source_type,
                p.from_lat, p.from_lon, p.to_lat, p.to_lon
         FROM totals t
         LEFT JOIN LATERAL (
             SELECT station_id, change_kind,
                    from_station_name, to_station_name,
                    from_status, to_status,
                    from_operator_id, to_operator_id,
                    from_teryt_code, to_teryt_code,
                    from_network_type, to_network_type,
                    from_callsign, to_callsign,
                    from_source_type, to_source_type,
                    from_lat, from_lon, to_lat, to_lon
             FROM classified
             WHERE change_kind <> 'UNCHANGED'
             ORDER BY station_id
             LIMIT $3 OFFSET $4
         ) p ON TRUE
         ORDER BY p.station_id NULLS LAST"
    );
    // `DIFF_CTE` and the query are fixed SQL literals; all inputs are binds.
    let combined = sqlx::query_as::<_, StationDiffCombinedRow>(sqlx::AssertSqlSafe(sql))
        .bind(from)
        .bind(to)
        .bind(page.limit)
        .bind(page.offset)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "station diff",
                "station diff query failed",
                "station data unavailable",
                error,
            )
        })?;

    let first = combined
        .first()
        .ok_or_else(|| ApiError::internal("station diff query returned no totals row"))?;
    let totals = StationDiffTotals {
        added: first.added,
        removed: first.removed,
        changed: first.changed,
        unchanged: first.unchanged,
    };
    let total = totals
        .added
        .saturating_add(totals.removed)
        .saturating_add(totals.changed);

    let mut items = Vec::with_capacity(combined.len());
    for row in combined {
        let Some(station_id) = row.station_id else {
            continue;
        };
        let page_row = StationDiffRow {
            station_id,
            change_kind: row
                .change_kind
                .ok_or_else(|| ApiError::internal("station diff row missing change_kind"))?,
            from_station_name: row.from_station_name,
            to_station_name: row.to_station_name,
            from_status: row.from_status,
            to_status: row.to_status,
            from_operator_id: row.from_operator_id,
            to_operator_id: row.to_operator_id,
            from_teryt_code: row.from_teryt_code,
            to_teryt_code: row.to_teryt_code,
            from_network_type: row.from_network_type,
            to_network_type: row.to_network_type,
            from_callsign: row.from_callsign,
            to_callsign: row.to_callsign,
            from_source_type: row.from_source_type,
            to_source_type: row.to_source_type,
            from_lat: row.from_lat,
            from_lon: row.from_lon,
            to_lat: row.to_lat,
            to_lon: row.to_lon,
        };
        items.push(StationDiffItem::from(page_row));
    }

    Ok(StationDiffResponse {
        from,
        to,
        totals,
        items,
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Row shape of the single totals+page query; page fields are `None` only on
/// the synthetic row emitted when the requested page is empty.
#[derive(Debug, sqlx::FromRow)]
struct StationDiffCombinedRow {
    added: i64,
    removed: i64,
    changed: i64,
    unchanged: i64,
    station_id: Option<Uuid>,
    change_kind: Option<String>,
    from_station_name: Option<String>,
    to_station_name: Option<String>,
    from_status: Option<String>,
    to_status: Option<String>,
    from_operator_id: Option<i32>,
    to_operator_id: Option<i32>,
    from_teryt_code: Option<String>,
    to_teryt_code: Option<String>,
    from_network_type: Option<String>,
    to_network_type: Option<String>,
    from_callsign: Option<String>,
    to_callsign: Option<String>,
    from_source_type: Option<String>,
    to_source_type: Option<String>,
    from_lat: Option<f64>,
    from_lon: Option<f64>,
    to_lat: Option<f64>,
    to_lon: Option<f64>,
}

#[derive(Debug, sqlx::FromRow)]
struct StationDiffRow {
    station_id: Uuid,
    change_kind: String,
    from_station_name: Option<String>,
    to_station_name: Option<String>,
    from_status: Option<String>,
    to_status: Option<String>,
    from_operator_id: Option<i32>,
    to_operator_id: Option<i32>,
    from_teryt_code: Option<String>,
    to_teryt_code: Option<String>,
    from_network_type: Option<String>,
    to_network_type: Option<String>,
    from_callsign: Option<String>,
    to_callsign: Option<String>,
    from_source_type: Option<String>,
    to_source_type: Option<String>,
    from_lat: Option<f64>,
    from_lon: Option<f64>,
    to_lat: Option<f64>,
    to_lon: Option<f64>,
}

impl StationDiffRow {
    fn source_location(&self) -> Option<GeoPoint> {
        geo_point(self.from_lat, self.from_lon)
    }

    fn target_location(&self) -> Option<GeoPoint> {
        geo_point(self.to_lat, self.to_lon)
    }
}

impl From<StationDiffRow> for StationDiffItem {
    fn from(row: StationDiffRow) -> Self {
        let changed_fields = compute_changed_fields(&row);
        let from_location = row.source_location();
        let to_location = row.target_location();

        let removed = row.change_kind == "REMOVED";
        let station_name = if removed {
            row.from_station_name
        } else {
            row.to_station_name
        };
        let teryt_code = if removed {
            row.from_teryt_code
        } else {
            row.to_teryt_code
        };
        let operator_id = if removed {
            row.from_operator_id
        } else {
            row.to_operator_id
        };
        let source_type = if removed {
            row.from_source_type
        } else {
            row.to_source_type
        };

        Self {
            station_id: row.station_id,
            station_name,
            change_kind: row.change_kind,
            changed_fields,
            from_status: row.from_status,
            to_status: row.to_status,
            from_location,
            to_location,
            teryt_code,
            operator_id,
            source_type,
        }
    }
}

/// Field names in the documented comparison order.
fn compute_changed_fields(row: &StationDiffRow) -> Vec<String> {
    if row.change_kind != "CHANGED" {
        return Vec::new();
    }

    let mut fields = Vec::new();
    if row.from_status != row.to_status {
        fields.push("status".to_string());
    }
    if row.from_station_name != row.to_station_name {
        fields.push("station_name".to_string());
    }
    if row.from_operator_id != row.to_operator_id {
        fields.push("operator_id".to_string());
    }
    if row.from_teryt_code != row.to_teryt_code {
        fields.push("teryt_code".to_string());
    }
    if location_changed(row.source_location(), row.target_location()) {
        fields.push("location".to_string());
    }
    if row.from_network_type != row.to_network_type {
        fields.push("network_type".to_string());
    }
    if row.from_callsign != row.to_callsign {
        fields.push("callsign".to_string());
    }
    if row.from_source_type != row.to_source_type {
        fields.push("source_type".to_string());
    }
    fields
}

/// Locations match when both are absent, both are present within 1 m, or the
/// geodesic distance is at most 1 m.
fn location_changed(from: Option<GeoPoint>, to: Option<GeoPoint>) -> bool {
    match (from, to) {
        (None, None) => false,
        (Some(from), Some(to)) => haversine_m(from, to) > 1.0,
        _ => true,
    }
}

fn haversine_m(a: GeoPoint, b: GeoPoint) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_008.8;
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let delta_lat = (b.lat - a.lat).to_radians();
    let delta_lon = (b.lon - a.lon).to_radians();
    let h =
        (delta_lat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (delta_lon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * h.sqrt().min(1.0).asin()
}

fn geo_point(lat: Option<f64>, lon: Option<f64>) -> Option<GeoPoint> {
    match (lat, lon) {
        (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_row() -> StationDiffRow {
        StationDiffRow {
            station_id: Uuid::nil(),
            change_kind: "CHANGED".to_string(),
            from_station_name: Some("Old".to_string()),
            to_station_name: Some("New".to_string()),
            from_status: Some("ACTIVE".to_string()),
            to_status: Some("EXPIRED".to_string()),
            from_operator_id: Some(1),
            to_operator_id: Some(2),
            from_teryt_code: Some("146501".to_string()),
            to_teryt_code: Some("126101".to_string()),
            from_network_type: Some("FM".to_string()),
            to_network_type: Some("DMR".to_string()),
            from_callsign: Some("SP5ABC".to_string()),
            to_callsign: Some("SQ9XYZ".to_string()),
            from_source_type: Some("RRL".to_string()),
            to_source_type: Some("GSM".to_string()),
            from_lat: Some(52.0),
            from_lon: Some(21.0),
            to_lat: Some(52.001),
            to_lon: Some(21.0),
        }
    }

    #[test]
    fn changed_fields_follow_the_documented_order() {
        let fields = compute_changed_fields(&base_row());
        assert_eq!(
            fields,
            vec![
                "status",
                "station_name",
                "operator_id",
                "teryt_code",
                "location",
                "network_type",
                "callsign",
                "source_type",
            ]
        );
    }

    #[test]
    fn changed_fields_are_empty_for_added_and_removed() {
        for kind in ["ADDED", "REMOVED"] {
            let mut row = base_row();
            row.change_kind = kind.to_string();
            assert!(compute_changed_fields(&row).is_empty(), "{kind}");
        }
    }

    #[test]
    fn location_tolerance_is_one_metre() {
        let origin = GeoPoint {
            lat: 52.0,
            lon: 21.0,
        };
        // ~0.36 m north: inside the 1 m tolerance.
        let within = GeoPoint {
            lat: 52.0 + 0.000003,
            lon: 21.0,
        };
        // ~2.2 m north: outside the tolerance.
        let outside = GeoPoint {
            lat: 52.0 + 0.00002,
            lon: 21.0,
        };

        assert!(!location_changed(Some(origin), Some(within)));
        assert!(location_changed(Some(origin), Some(outside)));
        assert!(!location_changed(None, None));
        assert!(location_changed(Some(origin), None));
        assert!(location_changed(None, Some(origin)));
    }

    #[test]
    fn only_location_change_reports_location() {
        let mut row = base_row();
        row.to_station_name = row.from_station_name.clone();
        row.to_status = row.from_status.clone();
        row.to_operator_id = row.from_operator_id;
        row.to_teryt_code = row.from_teryt_code.clone();
        row.to_network_type = row.from_network_type.clone();
        row.to_callsign = row.from_callsign.clone();
        row.to_source_type = row.from_source_type.clone();
        row.to_lat = Some(row.from_lat.expect("lat") + 0.0001);
        assert_eq!(compute_changed_fields(&row), vec!["location"]);
    }

    #[test]
    fn removed_items_take_descriptive_fields_from_the_from_snapshot() {
        let mut row = base_row();
        row.change_kind = "REMOVED".to_string();
        row.to_station_name = None;
        row.to_teryt_code = None;
        row.to_operator_id = None;
        row.to_source_type = None;
        row.to_status = None;
        row.to_lat = None;
        row.to_lon = None;

        let item = StationDiffItem::from(row);
        assert_eq!(item.change_kind, "REMOVED");
        assert_eq!(item.station_name.as_deref(), Some("Old"));
        assert_eq!(item.teryt_code.as_deref(), Some("146501"));
        assert_eq!(item.operator_id, Some(1));
        assert_eq!(item.source_type.as_deref(), Some("RRL"));
        assert_eq!(item.from_status.as_deref(), Some("ACTIVE"));
        assert!(item.to_status.is_none());
        assert!(item.changed_fields.is_empty());
    }
}
