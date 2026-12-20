//! DB-only `network-history-snapshot` worker.
//!
//! The worker reads already-ingested, source-gated network domain tables and
//! writes:
//!   * daily `network_entity_snapshots` with allowlisted safe-state JSON,
//!   * `network_change_events` for created/updated/deactivated/reactivated
//!     entities,
//!   * `network_trend_points` aggregates (IXP declared/operational capacity,
//!     active routes/landings, LAU coverage medians, country bandwidth, and
//!     measured performance medians),
//!   * `alert_events` rows (`event_type='NETWORK_CHANGE'`,
//!     `entity_type='NETWORK'`) for active watchlists,
//!   * retention cleanup for old snapshots, change events, and trend points.
//!
//! No network client or shared cache tables are used; the worker has no single
//! owning `source_catalog` key and writes each history row with the originating
//! entity source. Sources that are disabled, pending, or missing consent
//! evidence are skipped, so disabled data is never snapshotted or trended.
//! Exact coordinates/geometry, contact data, and raw payloads are never stored
//! in safe history JSON: location-bearing entities keep only
//! `location_precision` and `has_location`.
//!
//! Watchlist keys are canonical per entity type: `ROUTE`/`CITY`/`IXP`/`ASN`
//! use the domain table id text, `COUNTRY` uses the ISO2 country code, and
//! `SOURCE` uses `source_catalog.key`. Coverage change alerts only target
//! `COUNTRY` (LAU `unit_code` is not a canonical CITY id). Outage alerts map
//! ASN/city/IXP ids to active gated canonical rows. Coverage medians select one
//! `geography_type` per LAU unit (`PREMISES` > `OUTDOOR` > `INDOOR`) before
//! taking the unweighted median.
//!
//! Safety caps (hard bounds; rows beyond a cap are silently truncated/limited
//! and the run still succeeds):
//!   * `MAX_SNAPSHOTS_PER_TYPE` = 50,000 prior snapshot rows loaded per entity
//!     type for diffing,
//!   * `MAX_COVERAGE_STATS_PER_SNAPSHOT` = 100,000 coverage stats scanned per
//!     snapshot,
//!   * `MAX_TREND_ROWS_PER_QUERY` = 5,000 rows per trend source query,
//!   * `MAX_TREND_POINTS_PER_RUN` = 20,000 trend points emitted per run,
//!   * `MAX_WATCHLIST_ROWS` = 100,000 active watchlist rows loaded,
//!   * `MAX_OUTAGE_ROWS` = 50,000 recent outage events scanned,
//!   * `MAX_STALE_SOURCES` = 5,000 stale-gated sources scanned,
//!   * `MAX_ALERTS_PER_RUN` = 50,000 alerts inserted per run.

use std::collections::{BTreeSet, HashMap, HashSet};

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::heartbeat::RunStats;

pub const WORKER: &str = "network-history-snapshot";
pub const HISTORY_RETENTION_ENV: &str = "HISTORY_RETENTION_DAYS";
pub const DEFAULT_HISTORY_RETENTION_DAYS: i64 = 730;
const MAX_RETENTION_DAYS: i64 = 365_000;
/// Hard cap: prior snapshot rows loaded per entity type for diffing; excess
/// rows beyond the cap are not loaded and do not fail the run.
const MAX_SNAPSHOTS_PER_TYPE: i64 = 50_000;
/// Hard cap: coverage stat rows scanned per snapshot; excess rows are truncated.
const MAX_COVERAGE_STATS_PER_SNAPSHOT: i64 = 100_000;
/// Hard cap: rows scanned per trend source query; excess rows are truncated.
const MAX_TREND_ROWS_PER_QUERY: i64 = 5_000;
/// Hard cap: trend points emitted per run; excess points are truncated.
const MAX_TREND_POINTS_PER_RUN: usize = 20_000;
/// Hard cap: active watchlist rows loaded per run; excess rows are ignored.
const MAX_WATCHLIST_ROWS: i64 = 100_000;
/// Hard cap: recent outage events scanned per run; excess rows are ignored.
const MAX_OUTAGE_ROWS: i64 = 50_000;
/// Hard cap: stale-gated sources scanned per run; excess sources are ignored.
const MAX_STALE_SOURCES: i64 = 5_000;
/// Hard cap: alerts inserted per run; insertion stops at this limit.
const MAX_ALERTS_PER_RUN: usize = 50_000;
const NETWORK_CHANGE_EVENT: &str = "NETWORK_CHANGE";
const NETWORK_ENTITY: &str = "NETWORK";

const GATED_SOURCE_SQL: &str = "SELECT key FROM source_catalog
     WHERE license_status = 'approved' AND enabled
       AND (NOT consent_required
            OR (consent_reference IS NOT NULL
                AND btrim(consent_reference) <> ''
                AND consent_date IS NOT NULL))
     ORDER BY key";

/// Resolve `HISTORY_RETENTION_DAYS` (default 730) into a positive day count.
pub fn history_retention_days() -> Result<i64> {
    let raw = std::env::var(HISTORY_RETENTION_ENV).ok();
    parse_retention_days(raw.as_deref())
}

/// Parse the retention env value; blank/unset means the 730-day default.
pub fn parse_retention_days(raw: Option<&str>) -> Result<i64> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(DEFAULT_HISTORY_RETENTION_DAYS);
    };
    let days: i64 = raw
        .parse()
        .map_err(|_| anyhow!("HISTORY_RETENTION_DAYS must be an integer"))?;
    if !(1..=MAX_RETENTION_DAYS).contains(&days) {
        bail!("HISTORY_RETENTION_DAYS must be between 1 and {MAX_RETENTION_DAYS}");
    }
    Ok(days)
}

/// Deterministic synthetic `entity_id` for the composite `network_ixp_members`
/// key (an IXP/operator pair has no surrogate bigint id).
pub fn member_entity_id(ixp_id: i64, operator_id: i64) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update(format!("member|{ixp_id}|{operator_id}").as_bytes());
    let digest = hasher.finalize();
    i64::from_be_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

/// `sha256(watchlist_id|event_type|entity_id|snapshot_date)` hex dedupe key.
pub fn alert_dedupe_key(
    watchlist_id: i64,
    event_type: &str,
    entity_id: &str,
    snapshot_date: NaiveDate,
) -> String {
    let input = format!("{watchlist_id}|{event_type}|{entity_id}|{snapshot_date}");
    hex::encode(Sha256::digest(input.as_bytes()))
}

#[derive(Debug, Clone)]
struct SnapshotRow {
    entity_type: &'static str,
    entity_id: i64,
    source_key: String,
    safe_state: Value,
    active: bool,
}

#[derive(Debug, sqlx::FromRow)]
struct PriorSnapshotRow {
    entity_type: String,
    entity_id: i64,
    source_key: String,
    safe_state: Value,
    active: bool,
}

#[derive(Debug, Clone)]
struct NewChangeEvent {
    id: i64,
    entity_type: &'static str,
    entity_id: i64,
    entity_key: String,
    source_key: String,
    change_kind: &'static str,
    changed_fields: Vec<String>,
    full_state: Value,
    snapshot_date: NaiveDate,
}

#[derive(Debug, Clone)]
struct TrendPoint {
    entity_type: &'static str,
    entity_key: String,
    metric: &'static str,
    period_date: NaiveDate,
    value: f64,
    unit: &'static str,
    source_key: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct WatchlistRow {
    id: i64,
    user_id: Uuid,
    watchdog_id: Uuid,
    entity_type: String,
    entity_key: String,
    change_filter: String,
}

struct SafeDiff {
    changed_fields: Vec<String>,
    before: Value,
    after: Value,
}

/// Run one history snapshot pass at `now` with the supplied retention window.
///
/// All writes for one run happen in one transaction: retention cleanup,
/// entity snapshots/change events, trend point upserts, and watchlist alerts.
/// The returned `RunStats` reports `seen` (snapshotted entities + trend points
/// evaluated) and `changed` (new change events + inserted/updated trend points
/// + inserted alert events).
pub async fn run_history_snapshot(
    pool: &PgPool,
    now: DateTime<Utc>,
    retention_days: i64,
) -> Result<RunStats> {
    if !(1..=MAX_RETENTION_DAYS).contains(&retention_days) {
        bail!("retention_days must be between 1 and {MAX_RETENTION_DAYS}");
    }
    let mut tx = pool.begin().await?;
    let stats = run_history_tx(&mut tx, now, retention_days).await?;
    tx.commit().await?;
    Ok(stats)
}

async fn run_history_tx(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    retention_days: i64,
) -> Result<RunStats> {
    let snapshot_date = now.date_naive();
    let mut stats = RunStats::default();

    apply_retention(conn, now, retention_days).await?;

    let gated: Vec<String> = sqlx::query_scalar(GATED_SOURCE_SQL)
        .fetch_all(&mut *conn)
        .await
        .context("load gated source keys")?;
    let gated_set: HashSet<String> = gated.iter().cloned().collect();

    let snapshots = collect_snapshot_rows(conn, &gated).await?;
    let new_events = process_snapshots(conn, &snapshots, snapshot_date, now, &mut stats).await?;

    let trend_points = collect_trend_points(conn, &gated, snapshot_date).await?;
    process_trend_points(conn, &trend_points, now, &mut stats).await?;

    let watchlists: Vec<WatchlistRow> = sqlx::query_as(
        "SELECT wl.id, wl.user_id, wl.watchdog_id, wl.entity_type::text,
                wl.entity_key, wl.change_filter::text
         FROM network_watchlist wl
         JOIN watchdogs w ON w.id = wl.watchdog_id
         WHERE wl.active
           AND w.user_id IS NOT NULL
           AND w.user_id = wl.user_id
         ORDER BY wl.id
         LIMIT $1",
    )
    .bind(MAX_WATCHLIST_ROWS)
    .fetch_all(&mut *conn)
    .await
    .context("load active network watchlists")?;

    if !watchlists.is_empty() {
        process_change_alerts(conn, &watchlists, &new_events, &mut stats).await?;
        process_outage_alerts(conn, &watchlists, &gated, &gated_set, now, &mut stats).await?;
        process_freshness_alerts(conn, &watchlists, &gated, now, &mut stats).await?;
    }

    Ok(stats)
}

async fn apply_retention(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    retention_days: i64,
) -> Result<()> {
    let span = Duration::try_days(retention_days)
        .ok_or_else(|| anyhow!("retention_days is out of range"))?;
    let cutoff_ts = now
        .checked_sub_signed(span)
        .ok_or_else(|| anyhow!("retention cutoff is out of range"))?;
    let cutoff_date = cutoff_ts.date_naive();
    sqlx::query("DELETE FROM network_entity_snapshots WHERE snapshot_date < $1")
        .bind(cutoff_date)
        .execute(&mut *conn)
        .await
        .context("retention delete snapshots")?;
    sqlx::query("DELETE FROM network_change_events WHERE snapshot_date < $1")
        .bind(cutoff_date)
        .execute(&mut *conn)
        .await
        .context("retention delete change events")?;
    sqlx::query(
        "DELETE FROM network_trend_points
         WHERE period_date < $1 AND fetched_at < $2",
    )
    .bind(cutoff_date)
    .bind(cutoff_ts)
    .execute(&mut *conn)
    .await
    .context("retention delete trend points")?;
    Ok(())
}

async fn collect_snapshot_rows(
    conn: &mut PgConnection,
    gated: &[String],
) -> Result<Vec<SnapshotRow>> {
    let mut rows = Vec::new();

    #[derive(sqlx::FromRow)]
    struct RouteRow {
        id: i64,
        source_key: String,
        name: String,
        route_type: String,
        status: String,
        cross_border: bool,
        owners: Vec<String>,
        length_km: Option<f64>,
        capacity_gbps: Option<f64>,
        fiber_pairs: Option<i16>,
        rfs_year: Option<i16>,
        confidence: String,
        active: bool,
    }
    let routes: Vec<RouteRow> = sqlx::query_as(
        "SELECT id, source_key::text, name, route_type::text, status::text,
                cross_border, owners, length_km::float8 AS length_km,
                capacity_gbps::float8 AS capacity_gbps, fiber_pairs, rfs_year,
                confidence::text, active
         FROM network_routes
         WHERE source_key = ANY($1)
         ORDER BY id
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load route snapshots")?;
    rows.extend(routes.into_iter().map(|row| SnapshotRow {
        entity_type: "ROUTE",
        entity_id: row.id,
        source_key: row.source_key,
        safe_state: json!({
            "name": row.name,
            "route_type": row.route_type,
            "status": row.status,
            "cross_border": row.cross_border,
            "owners": row.owners,
            "length_km": row.length_km,
            "capacity_gbps": row.capacity_gbps,
            "fiber_pairs": row.fiber_pairs,
            "rfs_year": row.rfs_year,
            "confidence": row.confidence,
            "active": row.active,
        }),
        active: row.active,
    }));

    #[derive(sqlx::FromRow)]
    struct LandingRow {
        id: i64,
        source_key: String,
        name: String,
        city_id: Option<i64>,
        city_name: Option<String>,
        country_code: Option<String>,
        scope: String,
        external_country_code: Option<String>,
        external_country_name: Option<String>,
        location_precision: String,
        has_location: bool,
        status: String,
        active: bool,
    }
    let landings: Vec<LandingRow> = sqlx::query_as(
        "SELECT id, source_key::text, name, city_id, city_name,
                country_code::text AS country_code, scope::text,
                external_country_code::text AS external_country_code,
                external_country_name, location_precision::text,
                (location IS NOT NULL) AS has_location, status::text, active
         FROM network_landing_points
         WHERE source_key = ANY($1)
         ORDER BY id
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load landing snapshots")?;
    rows.extend(landings.into_iter().map(|row| SnapshotRow {
        entity_type: "LANDING",
        entity_id: row.id,
        source_key: row.source_key,
        safe_state: json!({
            "name": row.name,
            "city_id": row.city_id,
            "city_name": row.city_name,
            "country_code": row.country_code,
            "scope": row.scope,
            "external_country_code": row.external_country_code,
            "external_country_name": row.external_country_name,
            "location_precision": row.location_precision,
            "has_location": row.has_location,
            "status": row.status,
            "active": row.active,
        }),
        active: row.active,
    }));

    #[derive(sqlx::FromRow)]
    struct FacilityRow {
        id: i64,
        source_key: String,
        name: String,
        operator_id: Option<i64>,
        city_id: Option<i64>,
        city_name: Option<String>,
        country_code: Option<String>,
        facility_type: String,
        location_precision: String,
        has_location: bool,
        status: String,
        net_count: Option<i32>,
        ix_count: Option<i32>,
        carrier_count: Option<i32>,
        active: bool,
    }
    let facilities: Vec<FacilityRow> = sqlx::query_as(
        "SELECT id, source_key::text, name, operator_id, city_id, city_name,
                country_code::text AS country_code, facility_type::text,
                location_precision::text, (location IS NOT NULL) AS has_location,
                status::text, net_count, ix_count, carrier_count, active
         FROM network_facilities
         WHERE source_key = ANY($1)
         ORDER BY id
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load facility snapshots")?;
    rows.extend(facilities.into_iter().map(|row| SnapshotRow {
        entity_type: "FACILITY",
        entity_id: row.id,
        source_key: row.source_key,
        safe_state: json!({
            "name": row.name,
            "operator_id": row.operator_id,
            "city_id": row.city_id,
            "city_name": row.city_name,
            "country_code": row.country_code,
            "facility_type": row.facility_type,
            "location_precision": row.location_precision,
            "has_location": row.has_location,
            "status": row.status,
            "net_count": row.net_count,
            "ix_count": row.ix_count,
            "carrier_count": row.carrier_count,
            "active": row.active,
        }),
        active: row.active,
    }));

    #[derive(sqlx::FromRow)]
    struct IxpRow {
        id: i64,
        source_key: String,
        name: String,
        operator_id: Option<i64>,
        city_id: Option<i64>,
        city_name: Option<String>,
        country_code: Option<String>,
        location_precision: String,
        has_location: bool,
        status: String,
        net_count: Option<i32>,
        fac_count: Option<i32>,
        active: bool,
    }
    let ixps: Vec<IxpRow> = sqlx::query_as(
        "SELECT id, source_key::text, name, operator_id, city_id, city_name,
                country_code::text AS country_code, location_precision::text,
                (location IS NOT NULL) AS has_location, status::text,
                net_count, fac_count, active
         FROM network_ixps
         WHERE source_key = ANY($1)
         ORDER BY id
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load IXP snapshots")?;
    rows.extend(ixps.into_iter().map(|row| SnapshotRow {
        entity_type: "IXP",
        entity_id: row.id,
        source_key: row.source_key,
        safe_state: json!({
            "name": row.name,
            "operator_id": row.operator_id,
            "city_id": row.city_id,
            "city_name": row.city_name,
            "country_code": row.country_code,
            "location_precision": row.location_precision,
            "has_location": row.has_location,
            "status": row.status,
            "net_count": row.net_count,
            "fac_count": row.fac_count,
            "active": row.active,
        }),
        active: row.active,
    }));

    #[derive(sqlx::FromRow)]
    struct MemberRow {
        ixp_id: i64,
        operator_id: i64,
        source_key: String,
        port_count: i32,
        operational_port_count: i32,
        rs_peer_port_count: i32,
        declared_speed_mbps: i64,
        operational_speed_mbps: i64,
        active: bool,
    }
    let members: Vec<MemberRow> = sqlx::query_as(
        "SELECT m.ixp_id, m.operator_id, m.source_key::text, m.port_count,
                m.operational_port_count, m.rs_peer_port_count,
                m.declared_speed_mbps, m.operational_speed_mbps, m.active
         FROM network_ixp_members m
         JOIN network_ixps i ON i.id = m.ixp_id
         WHERE m.source_key = ANY($1) AND i.source_key = ANY($1)
         ORDER BY m.ixp_id, m.operator_id, m.source_key
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load IXP member snapshots")?;
    rows.extend(members.into_iter().map(|row| SnapshotRow {
        entity_type: "MEMBER",
        entity_id: member_entity_id(row.ixp_id, row.operator_id),
        source_key: row.source_key,
        safe_state: json!({
            "ixp_id": row.ixp_id,
            "operator_id": row.operator_id,
            "port_count": row.port_count,
            "operational_port_count": row.operational_port_count,
            "rs_peer_port_count": row.rs_peer_port_count,
            "declared_speed_mbps": row.declared_speed_mbps,
            "operational_speed_mbps": row.operational_speed_mbps,
            "active": row.active,
        }),
        active: row.active,
    }));

    #[derive(sqlx::FromRow)]
    struct CityRow {
        id: i64,
        source_key: String,
        country_code: String,
        city_key: String,
        name: String,
        normalized_name: String,
        population: Option<i32>,
        population_year: Option<i16>,
        timezone: Option<String>,
        has_location: bool,
        active: bool,
    }
    let cities: Vec<CityRow> = sqlx::query_as(
        "SELECT id, source_key::text, country_code::text, city_key, name,
                normalized_name, population, population_year, timezone,
                (location IS NOT NULL) AS has_location, active
         FROM network_cities
         WHERE source_key = ANY($1)
         ORDER BY id
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load city snapshots")?;
    rows.extend(cities.into_iter().map(|row| SnapshotRow {
        entity_type: "CITY",
        entity_id: row.id,
        source_key: row.source_key,
        safe_state: json!({
            "country_code": row.country_code,
            "city_key": row.city_key,
            "name": row.name,
            "normalized_name": row.normalized_name,
            "population": row.population,
            "population_year": row.population_year,
            "timezone": row.timezone,
            "has_location": row.has_location,
            "active": row.active,
        }),
        active: row.active,
    }));

    #[derive(sqlx::FromRow)]
    struct OperatorRow {
        id: i64,
        source_key: String,
        name: String,
        normalized_name: String,
        asn: Option<i64>,
        operator_type: String,
        country_code: Option<String>,
        info_traffic: Option<String>,
        info_scope: Option<String>,
        info_types: Vec<String>,
        info_prefixes4: Option<i32>,
        info_prefixes6: Option<i32>,
        active: bool,
    }
    let operators: Vec<OperatorRow> = sqlx::query_as(
        "SELECT id, source_key::text, name, normalized_name, asn,
                operator_type::text, country_code::text AS country_code,
                info_traffic, info_scope, info_types, info_prefixes4,
                info_prefixes6, active
         FROM network_operators
         WHERE source_key = ANY($1)
         ORDER BY id
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load operator snapshots")?;
    rows.extend(operators.into_iter().map(|row| SnapshotRow {
        entity_type: "OPERATOR",
        entity_id: row.id,
        source_key: row.source_key,
        safe_state: json!({
            "name": row.name,
            "normalized_name": row.normalized_name,
            "asn": row.asn,
            "operator_type": row.operator_type,
            "country_code": row.country_code,
            "info_traffic": row.info_traffic,
            "info_scope": row.info_scope,
            "info_types": row.info_types,
            "info_prefixes4": row.info_prefixes4,
            "info_prefixes6": row.info_prefixes6,
            "active": row.active,
        }),
        active: row.active,
    }));

    #[derive(sqlx::FromRow)]
    struct AsnRow {
        id: i64,
        source_key: String,
        asn: i64,
        name: String,
        normalized_name: String,
        country_code: Option<String>,
        operator_id: Option<i64>,
        active: bool,
    }
    let asns: Vec<AsnRow> = sqlx::query_as(
        "SELECT id, source_key::text, asn, name, normalized_name,
                country_code::text AS country_code, operator_id, active
         FROM network_asns
         WHERE source_key = ANY($1)
         ORDER BY id
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load ASN snapshots")?;
    rows.extend(asns.into_iter().map(|row| SnapshotRow {
        entity_type: "ASN",
        entity_id: row.id,
        source_key: row.source_key,
        safe_state: json!({
            "asn": row.asn,
            "name": row.name,
            "normalized_name": row.normalized_name,
            "country_code": row.country_code,
            "operator_id": row.operator_id,
            "active": row.active,
        }),
        active: row.active,
    }));

    #[derive(sqlx::FromRow)]
    struct CoverageUnitRow {
        id: i64,
        source_key: String,
        country_code: String,
        unit_code: String,
        unit_name: String,
        level: String,
        active: bool,
    }
    let units: Vec<CoverageUnitRow> = sqlx::query_as(
        "SELECT id, source_key::text, country_code::text, unit_code,
                unit_name, level::text, active
         FROM network_coverage_units
         WHERE source_key = ANY($1)
         ORDER BY id
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_SNAPSHOTS_PER_TYPE)
    .fetch_all(&mut *conn)
    .await
    .context("load coverage unit snapshots")?;
    let unit_ids: Vec<i64> = units.iter().map(|unit| unit.id).collect();
    #[derive(sqlx::FromRow)]
    struct CoverageStatRow {
        unit_id: i64,
        technology: String,
        metric: String,
        value: f64,
        unit: String,
        period_date: NaiveDate,
        geography_type: String,
    }
    let mut stats_by_unit: HashMap<i64, Vec<CoverageStatRow>> = HashMap::new();
    if !unit_ids.is_empty() && !gated.is_empty() {
        let stats: Vec<CoverageStatRow> = sqlx::query_as(
            "SELECT DISTINCT ON (s.unit_id, s.source_key, s.technology,
                                 s.metric, s.geography_type)
                    s.unit_id, s.technology::text, s.metric::text,
                    s.value::float8 AS value, s.unit::text,
                    s.period_date, s.geography_type::text
             FROM network_coverage_stats s
             JOIN network_coverage_units u ON u.id = s.unit_id
             WHERE s.active
               AND s.source_key = ANY($1)
               AND u.source_key = ANY($1)
               AND s.unit_id = ANY($2)
             ORDER BY s.unit_id, s.source_key, s.technology, s.metric,
                      s.geography_type, s.period_date DESC, s.id DESC
             LIMIT $3",
        )
        .bind(gated)
        .bind(&unit_ids)
        .bind(MAX_COVERAGE_STATS_PER_SNAPSHOT)
        .fetch_all(&mut *conn)
        .await
        .context("load latest coverage stats for snapshots")?;
        for stat in stats {
            stats_by_unit.entry(stat.unit_id).or_default().push(stat);
        }
    }
    let mut coverage_snapshots = Vec::with_capacity(units.len());
    for unit in units {
        let mut latest_stats = stats_by_unit.remove(&unit.id).unwrap_or_default();
        latest_stats.sort_by(|left, right| {
            (
                left.technology.as_str(),
                left.metric.as_str(),
                left.geography_type.as_str(),
                left.period_date,
            )
                .cmp(&(
                    right.technology.as_str(),
                    right.metric.as_str(),
                    right.geography_type.as_str(),
                    right.period_date,
                ))
        });
        let stats_json: Vec<Value> = latest_stats
            .into_iter()
            .map(|stat| {
                json!({
                    "technology": stat.technology,
                    "metric": stat.metric,
                    "value": stat.value,
                    "unit": stat.unit,
                    "period_date": stat.period_date.to_string(),
                    "geography_type": stat.geography_type,
                    "level": unit.level,
                })
            })
            .collect();
        coverage_snapshots.push(SnapshotRow {
            entity_type: "COVERAGE_UNIT",
            entity_id: unit.id,
            source_key: unit.source_key,
            safe_state: json!({
                "unit_code": unit.unit_code,
                "unit_name": unit.unit_name,
                "country_code": unit.country_code,
                "level": unit.level,
                "latest_stats": stats_json,
                "active": unit.active,
            }),
            active: unit.active,
        });
    }
    rows.extend(coverage_snapshots);

    rows.sort_by(|left, right| {
        (left.entity_type, left.entity_id, left.source_key.as_str()).cmp(&(
            right.entity_type,
            right.entity_id,
            right.source_key.as_str(),
        ))
    });
    Ok(rows)
}

fn sorted_keys(state: &Value) -> Vec<String> {
    state
        .as_object()
        .map(|object| {
            object
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        })
        .unwrap_or_default()
}

fn diff_state(before: &Value, after: &Value) -> SafeDiff {
    let before_object = before.as_object();
    let after_object = after.as_object();
    let mut keys = BTreeSet::new();
    if let Some(object) = before_object {
        keys.extend(object.keys().cloned());
    }
    if let Some(object) = after_object {
        keys.extend(object.keys().cloned());
    }
    let mut changed_fields = Vec::new();
    let mut changed_before = Map::new();
    let mut changed_after = Map::new();
    for key in keys {
        let before_value = before_object
            .and_then(|object| object.get(&key))
            .cloned()
            .unwrap_or(Value::Null);
        let after_value = after_object
            .and_then(|object| object.get(&key))
            .cloned()
            .unwrap_or(Value::Null);
        if before_value != after_value {
            changed_fields.push(key.clone());
            changed_before.insert(key.clone(), before_value);
            changed_after.insert(key, after_value);
        }
    }
    SafeDiff {
        changed_fields,
        before: Value::Object(changed_before),
        after: Value::Object(changed_after),
    }
}

async fn process_snapshots(
    conn: &mut PgConnection,
    snapshots: &[SnapshotRow],
    snapshot_date: NaiveDate,
    now: DateTime<Utc>,
    stats: &mut RunStats,
) -> Result<Vec<NewChangeEvent>> {
    let prior_rows: Vec<PriorSnapshotRow> = sqlx::query_as(
        "SELECT DISTINCT ON (entity_type, entity_id, source_key)
                entity_type::text, entity_id, source_key::text,
                safe_state, active
         FROM network_entity_snapshots
         WHERE snapshot_date < $1
         ORDER BY entity_type, entity_id, source_key, snapshot_date DESC",
    )
    .bind(snapshot_date)
    .fetch_all(&mut *conn)
    .await
    .context("load prior snapshots")?;
    let mut prior: HashMap<(String, i64, String), PriorSnapshotRow> = HashMap::new();
    for row in prior_rows {
        prior.insert(
            (
                row.entity_type.clone(),
                row.entity_id,
                row.source_key.clone(),
            ),
            row,
        );
    }

    let mut events = Vec::new();
    for snapshot in snapshots {
        stats.seen += 1;
        let written = sqlx::query(
            "INSERT INTO network_entity_snapshots (
                 entity_type, entity_id, source_key, snapshot_date,
                 safe_state, fetched_at, active
             ) VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (entity_type, entity_id, source_key, snapshot_date)
             DO UPDATE SET
                 safe_state = EXCLUDED.safe_state,
                 fetched_at = EXCLUDED.fetched_at,
                 active = EXCLUDED.active,
                 updated_at = now()
             WHERE network_entity_snapshots.safe_state
                       IS DISTINCT FROM EXCLUDED.safe_state
                OR network_entity_snapshots.active IS DISTINCT FROM EXCLUDED.active",
        )
        .bind(snapshot.entity_type)
        .bind(snapshot.entity_id)
        .bind(&snapshot.source_key)
        .bind(snapshot_date)
        .bind(&snapshot.safe_state)
        .bind(now)
        .bind(snapshot.active)
        .execute(&mut *conn)
        .await
        .with_context(|| {
            format!(
                "upsert snapshot {} {} {}",
                snapshot.entity_type, snapshot.entity_id, snapshot.source_key
            )
        })?
        .rows_affected();
        if written == 0 {
            continue;
        }

        let key = (
            snapshot.entity_type.to_string(),
            snapshot.entity_id,
            snapshot.source_key.clone(),
        );
        let decision: Option<(&'static str, Vec<String>, Value, Value)> = match prior.get(&key) {
            None => {
                let after = snapshot.safe_state.clone();
                let fields = sorted_keys(&after);
                Some(("CREATED", fields, Value::Object(Map::new()), after))
            }
            Some(previous) => {
                let diff = diff_state(&previous.safe_state, &snapshot.safe_state);
                if diff.changed_fields.is_empty() {
                    None
                } else {
                    let kind = if previous.active && !snapshot.active {
                        "DEACTIVATED"
                    } else if !previous.active && snapshot.active {
                        "REACTIVATED"
                    } else {
                        "UPDATED"
                    };
                    Some((kind, diff.changed_fields, diff.before, diff.after))
                }
            }
        };
        let Some((change_kind, changed_fields, before, after)) = decision else {
            continue;
        };
        let entity_key = snapshot.entity_id.to_string();
        let event_id: Option<i64> = sqlx::query_scalar(
            "INSERT INTO network_change_events (
                 entity_type, entity_id, entity_key, source_key, change_kind,
                 changed_fields, before, after, snapshot_date
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (entity_type, entity_id, source_key, snapshot_date, change_kind)
             DO NOTHING
             RETURNING id",
        )
        .bind(snapshot.entity_type)
        .bind(snapshot.entity_id)
        .bind(&entity_key)
        .bind(&snapshot.source_key)
        .bind(change_kind)
        .bind(&changed_fields)
        .bind(&before)
        .bind(&after)
        .bind(snapshot_date)
        .fetch_optional(&mut *conn)
        .await
        .with_context(|| {
            format!(
                "insert change event {} {} {} {}",
                snapshot.entity_type, snapshot.entity_id, snapshot.source_key, change_kind
            )
        })?;
        if let Some(id) = event_id {
            stats.changed += 1;
            events.push(NewChangeEvent {
                id,
                entity_type: snapshot.entity_type,
                entity_id: snapshot.entity_id,
                entity_key,
                source_key: snapshot.source_key.clone(),
                change_kind,
                changed_fields,
                full_state: snapshot.safe_state.clone(),
                snapshot_date,
            });
        }
    }
    Ok(events)
}

async fn collect_trend_points(
    conn: &mut PgConnection,
    gated: &[String],
    snapshot_date: NaiveDate,
) -> Result<Vec<TrendPoint>> {
    let mut points = Vec::new();

    #[derive(sqlx::FromRow)]
    struct IxpTrendRow {
        source_key: String,
        ixp_id: i64,
        declared_speed_mbps: f64,
        operational_speed_mbps: f64,
        port_count: f64,
    }
    let ixp_rows: Vec<IxpTrendRow> = sqlx::query_as(
        "SELECT m.source_key::text AS source_key,
                i.id AS ixp_id,
                COALESCE(SUM(m.declared_speed_mbps), 0)::float8 AS declared_speed_mbps,
                COALESCE(SUM(m.operational_speed_mbps), 0)::float8 AS operational_speed_mbps,
                COALESCE(SUM(m.port_count), 0)::float8 AS port_count
         FROM network_ixp_members m
         JOIN network_ixps i ON i.id = m.ixp_id
         WHERE m.active AND i.active
           AND m.source_key = ANY($1)
           AND i.source_key = ANY($1)
         GROUP BY m.source_key, i.id
         ORDER BY i.id, m.source_key
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_TREND_ROWS_PER_QUERY)
    .fetch_all(&mut *conn)
    .await
    .context("compute IXP trend points")?;
    for row in ixp_rows {
        let entity_key = row.ixp_id.to_string();
        for (metric, value, unit) in [
            ("declared_ixp_speed_mbps", row.declared_speed_mbps, "Mbps"),
            (
                "operational_ixp_speed_mbps",
                row.operational_speed_mbps,
                "Mbps",
            ),
            ("declared_ixp_port_count", row.port_count, "count"),
        ] {
            points.push(TrendPoint {
                entity_type: "IXP",
                entity_key: entity_key.clone(),
                metric,
                period_date: snapshot_date,
                value,
                unit,
                source_key: row.source_key.clone(),
            });
        }
    }

    #[derive(sqlx::FromRow)]
    struct IxpCityTrendRow {
        source_key: String,
        city_id: i64,
        declared_speed_mbps: f64,
        operational_speed_mbps: f64,
        port_count: f64,
    }
    let ixp_city_rows: Vec<IxpCityTrendRow> = sqlx::query_as(
        "SELECT m.source_key::text AS source_key,
                c.id AS city_id,
                COALESCE(SUM(m.declared_speed_mbps), 0)::float8 AS declared_speed_mbps,
                COALESCE(SUM(m.operational_speed_mbps), 0)::float8 AS operational_speed_mbps,
                COALESCE(SUM(m.port_count), 0)::float8 AS port_count
         FROM network_ixp_members m
         JOIN network_ixps i ON i.id = m.ixp_id
         JOIN network_cities c ON c.id = i.city_id
         WHERE m.active AND i.active AND c.active
           AND m.source_key = ANY($1)
           AND i.source_key = ANY($1)
           AND c.source_key = ANY($1)
         GROUP BY c.id, m.source_key
         ORDER BY c.id, m.source_key
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_TREND_ROWS_PER_QUERY)
    .fetch_all(&mut *conn)
    .await
    .context("compute city IXP trend points")?;
    for row in ixp_city_rows {
        let entity_key = row.city_id.to_string();
        for (metric, value, unit) in [
            ("declared_ixp_speed_mbps", row.declared_speed_mbps, "Mbps"),
            (
                "operational_ixp_speed_mbps",
                row.operational_speed_mbps,
                "Mbps",
            ),
            ("declared_ixp_port_count", row.port_count, "count"),
        ] {
            points.push(TrendPoint {
                entity_type: "CITY",
                entity_key: entity_key.clone(),
                metric,
                period_date: snapshot_date,
                value,
                unit,
                source_key: row.source_key.clone(),
            });
        }
    }

    #[derive(sqlx::FromRow)]
    struct SourceCountRow {
        source_key: String,
        value: f64,
    }
    let route_rows: Vec<SourceCountRow> = sqlx::query_as(
        "SELECT r.source_key::text AS source_key, count(*)::float8 AS value
         FROM network_routes r
         WHERE r.active AND r.source_key = ANY($1)
         GROUP BY r.source_key
         ORDER BY r.source_key
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_TREND_ROWS_PER_QUERY)
    .fetch_all(&mut *conn)
    .await
    .context("compute routes_active trend points")?;
    for row in route_rows {
        points.push(TrendPoint {
            entity_type: "SOURCE",
            entity_key: row.source_key.clone(),
            metric: "routes_active",
            period_date: snapshot_date,
            value: row.value,
            unit: "count",
            source_key: row.source_key,
        });
    }

    #[derive(sqlx::FromRow)]
    struct EntityCountRow {
        source_key: String,
        entity_key: String,
        value: f64,
    }
    let landing_rows: Vec<EntityCountRow> = sqlx::query_as(
        "SELECT l.source_key::text AS source_key,
                l.country_code::text AS entity_key,
                count(*)::float8 AS value
         FROM network_landing_points l
         WHERE l.active
           AND l.scope = 'EUROPE'
           AND l.country_code IS NOT NULL
           AND l.source_key = ANY($1)
         GROUP BY l.source_key, l.country_code
         ORDER BY l.country_code, l.source_key
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_TREND_ROWS_PER_QUERY)
    .fetch_all(&mut *conn)
    .await
    .context("compute landings_active trend points")?;
    for row in landing_rows {
        points.push(TrendPoint {
            entity_type: "COUNTRY",
            entity_key: row.entity_key,
            metric: "landings_active",
            period_date: snapshot_date,
            value: row.value,
            unit: "count",
            source_key: row.source_key,
        });
    }
    let external_landing_rows: Vec<EntityCountRow> = sqlx::query_as(
        "SELECT l.source_key::text AS source_key,
                l.external_country_code::text AS entity_key,
                count(*)::float8 AS value
         FROM network_landing_points l
         WHERE l.active
           AND l.scope = 'EXTERNAL'
           AND l.external_country_code IS NOT NULL
           AND l.source_key = ANY($1)
         GROUP BY l.source_key, l.external_country_code
         ORDER BY l.external_country_code, l.source_key
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_TREND_ROWS_PER_QUERY)
    .fetch_all(&mut *conn)
    .await
    .context("compute landings_external trend points")?;
    for row in external_landing_rows {
        points.push(TrendPoint {
            entity_type: "COUNTRY",
            entity_key: row.entity_key,
            metric: "landings_external",
            period_date: snapshot_date,
            value: row.value,
            unit: "count",
            source_key: row.source_key,
        });
    }

    #[derive(sqlx::FromRow)]
    struct CoverageTrendRow {
        country_code: String,
        source_key: String,
        technology: String,
        period_date: NaiveDate,
        median_value: f64,
    }
    let coverage_rows: Vec<CoverageTrendRow> = sqlx::query_as(
        "WITH gated AS (
             SELECT s.unit_id, u.country_code::text AS country_code,
                    s.source_key::text AS source_key,
                    s.technology::text AS technology,
                    s.geography_type::text AS geography_type,
                    s.value::float8 AS value, s.period_date
             FROM network_coverage_stats s
             JOIN network_coverage_units u ON u.id = s.unit_id
             WHERE s.active AND u.active
               AND u.level = 'LAU'
               AND s.metric = 'COVERAGE_PCT'
               AND s.unit = 'percent'
               AND s.technology IN ('GIGABIT', '5G', 'FTTH')
               AND s.source_key = ANY($1)
               AND u.source_key = ANY($1)
         ),
         latest AS (
             SELECT country_code, source_key, technology,
                    max(period_date) AS period_date
             FROM gated
             GROUP BY country_code, source_key, technology
         ),
         latest_rows AS (
             SELECT g.unit_id, g.country_code, g.source_key, g.technology,
                    g.period_date, g.value, g.geography_type
             FROM gated g
             JOIN latest l
               ON l.country_code = g.country_code
              AND l.source_key = g.source_key
              AND l.technology = g.technology
              AND l.period_date = g.period_date
         ),
         -- One value per LAU unit/source/technology/latest period:
         -- PREMISES > OUTDOOR > INDOOR (deterministic, no unit double-count).
         unit_values AS (
             SELECT DISTINCT ON (
                        unit_id, country_code, source_key, technology, period_date
                    )
                    unit_id, country_code, source_key, technology, period_date,
                    value
             FROM latest_rows
             ORDER BY unit_id, country_code, source_key, technology, period_date,
                      CASE geography_type
                          WHEN 'PREMISES' THEN 0
                          WHEN 'OUTDOOR' THEN 1
                          WHEN 'INDOOR' THEN 2
                          ELSE 3
                      END,
                      geography_type
         )
         SELECT country_code, source_key, technology, period_date,
                percentile_cont(0.5) WITHIN GROUP (ORDER BY value)::float8
                    AS median_value
         FROM unit_values
         GROUP BY country_code, source_key, technology, period_date
         ORDER BY country_code, source_key, technology
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_TREND_ROWS_PER_QUERY)
    .fetch_all(&mut *conn)
    .await
    .context("compute coverage median trend points")?;
    for row in coverage_rows {
        let metric = match row.technology.as_str() {
            "GIGABIT" => "coverage_gigabit_pct",
            "5G" => "coverage_5g_pct",
            "FTTH" => "coverage_ftth_pct",
            _ => continue,
        };
        points.push(TrendPoint {
            entity_type: "COVERAGE",
            entity_key: row.country_code,
            metric,
            period_date: row.period_date,
            value: row.median_value,
            unit: "percent_median_units",
            source_key: row.source_key,
        });
    }

    #[derive(sqlx::FromRow)]
    struct BandwidthTrendRow {
        country_code: String,
        indicator: String,
        source_key: String,
        year: i32,
        value: f64,
    }
    let bandwidth_rows: Vec<BandwidthTrendRow> = sqlx::query_as(
        "SELECT country_code, indicator, source_key, year, value
         FROM (
             SELECT DISTINCT ON (b.country_code, b.indicator, b.source_key)
                    b.country_code::text AS country_code,
                    b.indicator::text AS indicator,
                    b.source_key::text AS source_key,
                    b.year::int AS year,
                    b.value::float8 AS value
             FROM network_country_bandwidth b
             WHERE b.active AND b.source_key = ANY($1)
             ORDER BY b.country_code, b.indicator, b.source_key, b.year DESC
         ) latest
         ORDER BY country_code, indicator, source_key
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_TREND_ROWS_PER_QUERY)
    .fetch_all(&mut *conn)
    .await
    .context("compute country bandwidth trend points")?;
    for row in bandwidth_rows {
        let (metric, unit) = match row.indicator.as_str() {
            "IT.NET.BNDW" => ("country_bandwidth_mbps", "Mbps"),
            "IT.NET.BNDW.PC" => ("country_bandwidth_bps_per_user", "bps_per_user"),
            _ => continue,
        };
        let period_date = NaiveDate::from_ymd_opt(row.year, 1, 1)
            .ok_or_else(|| anyhow!("invalid bandwidth year {}", row.year))?;
        points.push(TrendPoint {
            entity_type: "COUNTRY",
            entity_key: row.country_code,
            metric,
            period_date,
            value: row.value,
            unit,
            source_key: row.source_key,
        });
    }

    #[derive(sqlx::FromRow)]
    struct PerformanceTrendRow {
        country_code: String,
        source_key: String,
        period_end: NaiveDate,
        median_download: Option<f64>,
        median_latency: Option<f64>,
    }
    let performance_rows: Vec<PerformanceTrendRow> = sqlx::query_as(
        "WITH gated AS (
             SELECT s.country_code::text AS country_code,
                    s.source_key::text AS source_key,
                    s.period_end,
                    s.median_download_mbps::float8 AS dl,
                    s.median_latency_ms::float8 AS lat
             FROM network_performance_samples s
             WHERE s.active AND s.source_key = ANY($1)
         ),
         latest AS (
             SELECT country_code, source_key, max(period_end) AS period_end
             FROM gated
             GROUP BY country_code, source_key
         )
         SELECT g.country_code, g.source_key, l.period_end,
                (percentile_cont(0.5) WITHIN GROUP (ORDER BY g.dl)
                    FILTER (WHERE g.dl IS NOT NULL))::float8 AS median_download,
                (percentile_cont(0.5) WITHIN GROUP (ORDER BY g.lat)
                    FILTER (WHERE g.lat IS NOT NULL))::float8 AS median_latency
         FROM gated g
         JOIN latest l
           ON l.country_code = g.country_code
          AND l.source_key = g.source_key
          AND l.period_end = g.period_end
         GROUP BY g.country_code, g.source_key, l.period_end
         ORDER BY g.country_code, g.source_key
         LIMIT $2",
    )
    .bind(gated)
    .bind(MAX_TREND_ROWS_PER_QUERY)
    .fetch_all(&mut *conn)
    .await
    .context("compute measured performance trend points")?;
    for row in performance_rows {
        if let Some(value) = row.median_download {
            points.push(TrendPoint {
                entity_type: "COUNTRY",
                entity_key: row.country_code.clone(),
                metric: "measured_median_download_mbps",
                period_date: row.period_end,
                value,
                unit: "Mbps",
                source_key: row.source_key.clone(),
            });
        }
        if let Some(value) = row.median_latency {
            points.push(TrendPoint {
                entity_type: "COUNTRY",
                entity_key: row.country_code,
                metric: "measured_median_latency_ms",
                period_date: row.period_end,
                value,
                unit: "ms",
                source_key: row.source_key,
            });
        }
    }

    points.sort_by(|left, right| {
        (
            left.entity_type,
            left.metric,
            left.entity_key.as_str(),
            left.period_date,
            left.source_key.as_str(),
        )
            .cmp(&(
                right.entity_type,
                right.metric,
                right.entity_key.as_str(),
                right.period_date,
                right.source_key.as_str(),
            ))
    });
    points.truncate(MAX_TREND_POINTS_PER_RUN);
    Ok(points)
}

async fn process_trend_points(
    conn: &mut PgConnection,
    points: &[TrendPoint],
    now: DateTime<Utc>,
    stats: &mut RunStats,
) -> Result<()> {
    for point in points {
        stats.seen += 1;
        if !point.value.is_finite() {
            continue;
        }
        let value_text = format!("{:.4}", point.value);
        let written: Option<i64> = sqlx::query_scalar(
            "INSERT INTO network_trend_points (
                 entity_type, entity_key, metric, period_date, value, unit,
                 source_key, fetched_at, active
             ) VALUES ($1, $2, $3, $4, $5::numeric, $6, $7, $8, true)
             ON CONFLICT (entity_type, entity_key, metric, period_date, source_key)
             DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()
             WHERE network_trend_points.value IS DISTINCT FROM EXCLUDED.value
                OR network_trend_points.unit IS DISTINCT FROM EXCLUDED.unit
                OR network_trend_points.active IS DISTINCT FROM true
             RETURNING id",
        )
        .bind(point.entity_type)
        .bind(&point.entity_key)
        .bind(point.metric)
        .bind(point.period_date)
        .bind(&value_text)
        .bind(point.unit)
        .bind(&point.source_key)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .with_context(|| {
            format!(
                "upsert trend point {}/{}/{}/{}",
                point.entity_type, point.entity_key, point.metric, point.source_key
            )
        })?;
        if written.is_some() {
            stats.changed += 1;
        }
    }
    Ok(())
}

fn change_entity_prefix(entity_type: &str) -> &'static str {
    match entity_type {
        "ROUTE" => "route",
        "LANDING" => "landing",
        "FACILITY" => "facility",
        "IXP" => "ixp",
        "MEMBER" => "member",
        "CITY" => "city",
        "OPERATOR" => "operator",
        "COVERAGE_UNIT" => "coverage_unit",
        "ASN" => "asn",
        _ => "entity",
    }
}

fn change_entity_label_pl(entity_type: &str) -> &'static str {
    match entity_type {
        "ROUTE" => "trasa",
        "LANDING" => "punkt lądowania",
        "FACILITY" => "obiekt",
        "IXP" => "IXP",
        "MEMBER" => "członek IXP",
        "CITY" => "miasto",
        "OPERATOR" => "operator",
        "COVERAGE_UNIT" => "pokrycie",
        "ASN" => "ASN",
        _ => "obiekt",
    }
}

fn change_kind_label_pl(change_kind: &str) -> &'static str {
    match change_kind {
        "CREATED" => "utworzenie",
        "UPDATED" => "aktualizacja",
        "DEACTIVATED" => "dezaktywacja",
        "REACTIVATED" => "reaktywacja",
        _ => "zmiana",
    }
}

fn change_event_matches_watchlist(watchlist: &WatchlistRow, event: &NewChangeEvent) -> bool {
    let entity_matches = if event.entity_type == "COVERAGE_UNIT" {
        // Canonical coverage watchlists are COUNTRY + ISO2 country_code;
        // LAU unit_code is not a canonical CITY id, so CITY coverage alerts
        // are intentionally unsupported.
        watchlist.entity_type == "COUNTRY"
            && event.full_state.get("country_code").and_then(Value::as_str)
                == Some(watchlist.entity_key.as_str())
    } else {
        watchlist.entity_type == event.entity_type && watchlist.entity_key == event.entity_key
    };
    if !entity_matches {
        return false;
    }
    match watchlist.change_filter.as_str() {
        "ANY" => true,
        "ROUTE_CHANGED" => event.entity_type == "ROUTE",
        "CAPACITY_CHANGED" => {
            event.entity_type == "ROUTE"
                && event.change_kind != "CREATED"
                && event
                    .changed_fields
                    .iter()
                    .any(|field| field == "capacity_gbps" || field == "fiber_pairs")
        }
        "COVERAGE_CHANGED" => event.entity_type == "COVERAGE_UNIT",
        _ => false,
    }
}

async fn insert_alert(
    conn: &mut PgConnection,
    watchlist: &WatchlistRow,
    entity_id: &str,
    title: &str,
    body: &str,
    payload: &Value,
    snapshot_date: NaiveDate,
) -> Result<bool> {
    let dedupe_key = alert_dedupe_key(watchlist.id, NETWORK_CHANGE_EVENT, entity_id, snapshot_date);
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO alert_events (
             watchdog_id, user_id, event_type, entity_type, entity_id,
             title, body, payload, dedupe_key
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (watchdog_id, dedupe_key) DO NOTHING
         RETURNING id",
    )
    .bind(watchlist.watchdog_id)
    .bind(watchlist.user_id)
    .bind(NETWORK_CHANGE_EVENT)
    .bind(NETWORK_ENTITY)
    .bind(entity_id)
    .bind(title)
    .bind(body)
    .bind(payload)
    .bind(&dedupe_key)
    .fetch_optional(&mut *conn)
    .await
    .with_context(|| {
        format!(
            "insert alert event for watchlist {} entity {}",
            watchlist.id, entity_id
        )
    })?;
    Ok(inserted.is_some())
}

async fn process_change_alerts(
    conn: &mut PgConnection,
    watchlists: &[WatchlistRow],
    events: &[NewChangeEvent],
    stats: &mut RunStats,
) -> Result<()> {
    let mut alerts_inserted = 0usize;
    for event in events {
        if alerts_inserted >= MAX_ALERTS_PER_RUN {
            break;
        }
        let alert_entity_id = format!(
            "{}:{}",
            change_entity_prefix(event.entity_type),
            event.entity_id
        );
        for watchlist in watchlists {
            if alerts_inserted >= MAX_ALERTS_PER_RUN {
                break;
            }
            if !change_event_matches_watchlist(watchlist, event) {
                continue;
            }
            let label = change_entity_label_pl(event.entity_type);
            let kind_label = change_kind_label_pl(event.change_kind);
            let title = format!("Zmiana w sieci: {label} {}", event.entity_key);
            let fields = if event.changed_fields.is_empty() {
                "brak".to_string()
            } else {
                event.changed_fields.join(", ")
            };
            let body = format!(
                "Wykryto zmianę ({kind_label}) dla obiektu {label} {} w dniu {}. Zmienione pola: {fields}.",
                event.entity_key, event.snapshot_date
            );
            let payload = json!({
                "watchlist_id": watchlist.id,
                "filter": watchlist.change_filter,
                "trigger": "CHANGE",
                "change_event_id": event.id,
                "entity_type": event.entity_type,
                "entity_key": event.entity_key,
                "entity_id": alert_entity_id,
                "watchlist_entity_type": watchlist.entity_type,
                "watchlist_entity_key": watchlist.entity_key,
                "change_kind": event.change_kind,
                "changed_fields": event.changed_fields,
                "source_key": event.source_key,
                "snapshot_date": event.snapshot_date.to_string(),
            });
            if insert_alert(
                conn,
                watchlist,
                &alert_entity_id,
                &title,
                &body,
                &payload,
                event.snapshot_date,
            )
            .await?
            {
                alerts_inserted += 1;
                stats.changed += 1;
            }
        }
    }
    Ok(())
}

async fn outage_cutoff(conn: &mut PgConnection, now: DateTime<Utc>) -> Result<DateTime<Utc>> {
    let last_run: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT max(finished_at)
         FROM worker_runs
         WHERE worker = $1 AND status = 'OK' AND finished_at < $2",
    )
    .bind(WORKER)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .context("load previous worker run for outage window")?;
    Ok(last_run.unwrap_or_else(|| now - Duration::days(1)))
}

#[derive(sqlx::FromRow)]
struct OutageAlertRow {
    id: i64,
    source_key: String,
    scope: String,
    country_code: Option<String>,
    asn: Option<i64>,
    detected_at: Option<DateTime<Utc>>,
    city_id: Option<i64>,
    ixp_id: Option<i64>,
    city_canonical_id: Option<i64>,
    ixp_canonical_id: Option<i64>,
    asn_canonical_id: Option<i64>,
}

async fn process_outage_alerts(
    conn: &mut PgConnection,
    watchlists: &[WatchlistRow],
    gated: &[String],
    gated_set: &HashSet<String>,
    now: DateTime<Utc>,
    stats: &mut RunStats,
) -> Result<()> {
    let relevant: Vec<&WatchlistRow> = watchlists
        .iter()
        .filter(|watchlist| watchlist.change_filter == "OUTAGE" || watchlist.change_filter == "ANY")
        .collect();
    if relevant.is_empty() {
        return Ok(());
    }
    let cutoff = outage_cutoff(conn, now).await?;
    let snapshot_date = now.date_naive();
    let rows: Vec<OutageAlertRow> = sqlx::query_as(
        "SELECT o.id, o.source_key::text, o.scope::text,
                o.country_code::text AS country_code, o.asn, o.detected_at,
                o.city_id, o.ixp_id,
                c.id AS city_canonical_id,
                i.id AS ixp_canonical_id,
                a.id AS asn_canonical_id
         FROM network_outage_events o
         LEFT JOIN network_cities c
           ON c.id = o.city_id AND c.active AND c.source_key = ANY($3)
         LEFT JOIN network_ixps i
           ON i.id = o.ixp_id AND i.active AND i.source_key = ANY($3)
         LEFT JOIN network_asns a
           ON a.asn = o.asn AND a.active AND a.source_key = ANY($3)
         WHERE o.active
           AND o.created_at > $1
           AND o.created_at <= $2
           AND o.source_key = ANY($3)
         ORDER BY o.id
         LIMIT $4",
    )
    .bind(cutoff)
    .bind(now)
    .bind(gated)
    .bind(MAX_OUTAGE_ROWS)
    .fetch_all(&mut *conn)
    .await
    .context("load outage events since previous run")?;
    let mut alerts_inserted = 0usize;
    for row in rows {
        if alerts_inserted >= MAX_ALERTS_PER_RUN {
            break;
        }
        if !gated_set.contains(&row.source_key) {
            continue;
        }
        let mut targets: Vec<(&'static str, String)> = Vec::new();
        if row.scope == "COUNTRY"
            && let Some(country_code) = row
                .country_code
                .as_deref()
                .filter(|value| !value.is_empty())
        {
            targets.push(("COUNTRY", country_code.to_string()));
        }
        if row.scope == "ASN"
            && let Some(asn_id) = row.asn_canonical_id
        {
            targets.push(("ASN", asn_id.to_string()));
        }
        if let Some(city_id) = row.city_canonical_id {
            targets.push(("CITY", city_id.to_string()));
        }
        if let Some(ixp_id) = row.ixp_canonical_id {
            targets.push(("IXP", ixp_id.to_string()));
        }
        if targets.is_empty() {
            continue;
        }
        let alert_entity_id = format!("outage:{}", row.id);
        for watchlist in &relevant {
            if alerts_inserted >= MAX_ALERTS_PER_RUN {
                break;
            }
            let Some((target_type, target_key)) = targets.iter().find(|(entity_type, key)| {
                watchlist.entity_type == *entity_type && watchlist.entity_key == *key
            }) else {
                continue;
            };
            let title = "Nowe zdarzenie awaryjne w sieci".to_string();
            let label = match *target_type {
                "COUNTRY" => "kraju",
                "ASN" => "ASN",
                "CITY" => "miasta",
                "IXP" => "IXP",
                _ => "obiektu",
            };
            let body = format!(
                "Wykryto nowe zdarzenie awaryjne dla {label} {target_key} w dniu {snapshot_date}."
            );
            let payload = json!({
                "watchlist_id": watchlist.id,
                "filter": watchlist.change_filter,
                "trigger": "OUTAGE",
                "outage_id": row.id,
                "scope": row.scope,
                "country_code": row.country_code,
                "asn": row.asn,
                "asn_id": row.asn_canonical_id,
                "city_id": row.city_id,
                "ixp_id": row.ixp_id,
                "target_entity_type": target_type,
                "target_entity_key": target_key,
                "watchlist_entity_type": watchlist.entity_type,
                "watchlist_entity_key": watchlist.entity_key,
                "source_key": row.source_key,
                "detected_at": row.detected_at.map(|value| value.to_rfc3339()),
                "snapshot_date": snapshot_date.to_string(),
            });
            if insert_alert(
                conn,
                watchlist,
                &alert_entity_id,
                &title,
                &body,
                &payload,
                snapshot_date,
            )
            .await?
            {
                alerts_inserted += 1;
                stats.changed += 1;
            }
        }
    }
    Ok(())
}

async fn process_freshness_alerts(
    conn: &mut PgConnection,
    watchlists: &[WatchlistRow],
    gated: &[String],
    now: DateTime<Utc>,
    stats: &mut RunStats,
) -> Result<()> {
    let relevant: Vec<&WatchlistRow> = watchlists
        .iter()
        .filter(|watchlist| {
            watchlist.change_filter == "FRESHNESS_STALE" || watchlist.change_filter == "ANY"
        })
        .collect();
    if relevant.is_empty() {
        return Ok(());
    }
    let snapshot_date = now.date_naive();
    // `gated` already applies the canonical approved + enabled + consent gate
    // from GATED_SOURCE_SQL. Staleness matches the platform definition used by
    // the source list: stale flag OR never succeeded OR last success older than
    // COALESCE(freshness timer, catalog timer, 86400s).
    let stale_sources: Vec<String> = sqlx::query_scalar(
        "SELECT sc.key::text
         FROM source_catalog sc
         LEFT JOIN source_freshness sf ON sf.source_key = sc.key
         WHERE sc.key = ANY($1)
           AND (COALESCE(sf.stale, false)
                OR sf.last_success_at IS NULL
                OR sf.last_success_at
                    < $2 - make_interval(
                        secs => COALESCE(
                            sf.stale_after_secs, sc.stale_after_secs, 86400
                        )::double precision
                    ))
         ORDER BY sc.key
         LIMIT $3",
    )
    .bind(gated)
    .bind(now)
    .bind(MAX_STALE_SOURCES)
    .fetch_all(&mut *conn)
    .await
    .context("load stale sources for freshness alerts")?;
    let mut alerts_inserted = 0usize;
    for source_key in stale_sources {
        if alerts_inserted >= MAX_ALERTS_PER_RUN {
            break;
        }
        let alert_entity_id = format!("source:{source_key}");
        for watchlist in &relevant {
            if alerts_inserted >= MAX_ALERTS_PER_RUN {
                break;
            }
            if watchlist.entity_type != "SOURCE" || watchlist.entity_key != source_key {
                continue;
            }
            let title = "Nieaktualne dane źródła".to_string();
            let body = format!("Dane źródła {source_key} są nieaktualne.");
            let payload = json!({
                "watchlist_id": watchlist.id,
                "filter": watchlist.change_filter,
                "trigger": "FRESHNESS_STALE",
                "source_key": source_key,
                "stale": true,
                "snapshot_date": snapshot_date.to_string(),
            });
            if insert_alert(
                conn,
                watchlist,
                &alert_entity_id,
                &title,
                &body,
                &payload,
                snapshot_date,
            )
            .await?
            {
                alerts_inserted += 1;
                stats.changed += 1;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_parser_defaults_and_bounds() {
        assert_eq!(parse_retention_days(None).unwrap(), 730);
        assert_eq!(parse_retention_days(Some("")).unwrap(), 730);
        assert_eq!(parse_retention_days(Some(" 30 ")).unwrap(), 30);
        assert!(parse_retention_days(Some("0")).is_err());
        assert!(parse_retention_days(Some("-5")).is_err());
        assert!(parse_retention_days(Some("abc")).is_err());
    }

    #[test]
    fn dedupe_key_matches_formula() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let expected = hex::encode(Sha256::digest(b"7|NETWORK_CHANGE|route:1|2026-12-20"));
        assert_eq!(
            alert_dedupe_key(7, "NETWORK_CHANGE", "route:1", date),
            expected
        );
    }

    #[test]
    fn diff_reports_sorted_changed_fields_only() {
        let before = json!({
            "name": "old",
            "capacity_gbps": 100.0,
            "active": true,
        });
        let after = json!({
            "name": "new",
            "capacity_gbps": 200.0,
            "active": true,
        });
        let diff = diff_state(&before, &after);
        assert_eq!(
            diff.changed_fields,
            vec!["capacity_gbps".to_string(), "name".to_string()]
        );
        assert_eq!(diff.before, json!({"capacity_gbps": 100.0, "name": "old"}));
        assert_eq!(diff.after, json!({"capacity_gbps": 200.0, "name": "new"}));
    }

    #[test]
    fn member_entity_id_is_deterministic() {
        assert_eq!(member_entity_id(3, 4), member_entity_id(3, 4));
        assert_ne!(member_entity_id(3, 4), member_entity_id(4, 3));
    }
}
