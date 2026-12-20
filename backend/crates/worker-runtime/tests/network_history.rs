//! Contract tests for the DB-only `network-history-snapshot` worker.
//!
//! Non-ignored tests cover worker registration, retention parsing, dedupe-key
//! hashing, and the static no-HTTP/no-fetch-cache guarantee. Ignored tests use
//! synthetic rows in a local PostGIS database:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test network_history -- --ignored --test-threads=1`

use std::time::Duration;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_history::{
    DEFAULT_HISTORY_RETENTION_DAYS, HISTORY_RETENTION_ENV, WORKER, alert_dedupe_key,
    history_retention_days, member_entity_id, parse_retention_days, run_history_snapshot,
};
use worker_runtime::{RunStats, WorkerSource};

fn day(year: i32, month: u32, day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap()
}

fn sha256_hex(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

type ChangeEventTuple = (String, i64, String, String, Vec<String>, Value, Value);

fn assert_no_forbidden_json(value: &Value, forbidden_values: &[&str], path: &str) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let lower = key.to_ascii_lowercase();
                for forbidden in [
                    "raw",
                    "email",
                    "phone",
                    "contact",
                    "address",
                    "street",
                    "postcode",
                    "latitude",
                    "longitude",
                    "lat",
                    "lon",
                    "geom",
                    "geometry",
                    "location",
                    "coordinates",
                    "customer",
                    "note",
                ] {
                    let forbidden_key = match forbidden {
                        "location" => lower == "location" || lower == "location_point",
                        _ => {
                            lower == forbidden
                                || lower.starts_with(&format!("{forbidden}_"))
                                || lower.ends_with(&format!("_{forbidden}"))
                        }
                    };
                    assert!(
                        !forbidden_key,
                        "{path}.{key}: forbidden key in safe history JSON"
                    );
                }
                assert_no_forbidden_json(child, forbidden_values, &format!("{path}.{key}"));
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                assert_no_forbidden_json(item, forbidden_values, &format!("{path}[{index}]"));
            }
        }
        Value::String(text) => {
            for forbidden in forbidden_values {
                assert!(
                    !text.contains(forbidden),
                    "{path}: forbidden value {forbidden:?} leaked into safe history JSON"
                );
            }
        }
        _ => {}
    }
}

#[test]
fn worker_registration_maps_to_the_seeded_db_only_worker() {
    let source = WorkerSource::NetworkHistorySnapshot;
    assert_eq!(source.worker_name(), WORKER);
    assert_eq!(WORKER, "network-history-snapshot");
    assert_eq!(source.source_key(), "");
    assert_eq!(source.interval(), Duration::from_secs(86_400));
    assert_eq!(source.retry_interval(), Duration::from_secs(3_600));
    assert_eq!(
        source.wait_after(&Ok(Some(RunStats::default()))),
        Duration::from_secs(86_400)
    );
    assert_eq!(
        source.wait_after(&Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }))),
        Duration::from_secs(3_600)
    );
    assert_eq!(
        source.wait_after(&Err(anyhow::anyhow!("failure"))),
        Duration::from_secs(3_600)
    );
}

#[test]
fn retention_defaults_to_730_days_and_rejects_invalid_values() {
    assert_eq!(HISTORY_RETENTION_ENV, "HISTORY_RETENTION_DAYS");
    assert_eq!(DEFAULT_HISTORY_RETENTION_DAYS, 730);
    assert_eq!(parse_retention_days(None).unwrap(), 730);
    assert_eq!(parse_retention_days(Some("")).unwrap(), 730);
    assert_eq!(parse_retention_days(Some(" 90 ")).unwrap(), 90);
    assert_eq!(parse_retention_days(Some("3650")).unwrap(), 3650);
    for invalid in ["0", "-1", "abc", "1.5", "999999999999999999999999999"] {
        assert!(
            parse_retention_days(Some(invalid)).is_err(),
            "{invalid} must be rejected"
        );
    }
    if std::env::var(HISTORY_RETENTION_ENV).is_err() {
        assert_eq!(history_retention_days().unwrap(), 730);
    }
}

#[test]
fn alert_dedupe_key_is_sha256_of_watchlist_event_entity_and_snapshot_date() {
    let snapshot_date = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    let expected = sha256_hex("42|NETWORK_CHANGE|route:123|2026-12-20");
    assert_eq!(
        alert_dedupe_key(42, "NETWORK_CHANGE", "route:123", snapshot_date),
        expected
    );
    assert_eq!(expected.len(), 64);
}

#[test]
fn member_entity_id_is_deterministic_and_distinct() {
    let first = member_entity_id(11, 22);
    assert_eq!(first, member_entity_id(11, 22));
    assert_ne!(first, member_entity_id(22, 11));
    assert_ne!(member_entity_id(11, 22), member_entity_id(11, 23));
}

#[test]
fn history_worker_module_has_no_http_or_fetch_cache_dependency() {
    let source = include_str!("../src/network_history.rs");
    let production = source.split("#[cfg(test)]").next().unwrap_or(source);
    for forbidden in [
        "reqwest",
        "fetch_cache",
        "fetch_runtime",
        "http_cache",
        "ureq::",
        "hyper::",
        "TcpStream",
        "http://",
        "https://",
    ] {
        assert!(
            !production.contains(forbidden),
            "network_history.rs must stay DB-only; found {forbidden:?}"
        );
    }
}

async fn seed_pool_sources(pool: &PgPool) -> (i64, i64) {
    let city_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location, source_key,
             external_id, active
         ) VALUES (
             'PL', 'geonames:history-city', 'Warszawa Historyczna',
             'warszawa historyczna',
             ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
             'GEONAMES', 'geonames:history-city', true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("seed city");
    let operator_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, asn, operator_type,
             country_code, info_traffic, info_scope, info_types,
             info_prefixes4, info_prefixes6, active
         ) VALUES (
             'PEERINGDB', 'op:history', 'Synthetic Operator History',
             'synthetic operator history', 64500, 'NETWORK', 'PL',
             '1-5Gbps', 'Europe', ARRAY['NSP'], 12, 3, true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("seed operator");
    (city_id, operator_id)
}

async fn seed_full_snapshot_fixture(
    pool: &PgPool,
) -> (i64, i64, i64, i64, i64, i64, i64, i64, i64, i64) {
    let (city_id, operator_id) = seed_pool_sources(pool).await;
    let route_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, length_km, capacity_gbps, fiber_pairs, rfs_year,
             confidence, active
         ) VALUES (
             'OSM', 'route:history-1', 'Synthetic Route History',
             'synthetic route history', 'TERRESTRIAL_FIBER', 'ACTIVE', true,
             ARRAY['Orange Polska'], 120.50, 400.00, 24, 2024, 'HIGH', true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("seed route");
    let pending_route: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, active
         ) VALUES (
             'OPEN_FIBRE_DATA', 'route:pending', 'Pending Route',
             'pending route', 'TERRESTRIAL_FIBER', 'ACTIVE', 'LOW', true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("seed pending route");
    let disabled_route: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, active
         ) VALUES (
             'IT_AGCOM_COVERAGE', 'route:disabled', 'Disabled Route',
             'disabled route', 'TERRESTRIAL_FIBER', 'ACTIVE', 'LOW', true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("seed disabled route");
    let landing_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, city_id, city_name, country_code,
             scope, location, location_precision, status, active
         ) VALUES (
             'HELCOM_CABLES', 'landing:history-1', 'Synthetic Landing History',
             $1, 'Warszawa', 'PL', 'EUROPE',
             ST_SetSRID(ST_MakePoint(18.6466, 54.3520), 4326)::geography,
             'EXACT_PUBLIC', 'ACTIVE', true
         ) RETURNING id",
    )
    .bind(city_id)
    .fetch_one(pool)
    .await
    .expect("seed landing");
    let facility_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_facilities (
             source_key, external_id, name, operator_id, city_id, city_name,
             country_code, facility_type, location, location_precision, status,
             net_count, ix_count, carrier_count, active
         ) VALUES (
             'PEERINGDB', 'fac:history-1', 'Synthetic Facility History',
             $1, $2, 'Warszawa', 'PL', 'DATACENTER',
             ST_SetSRID(ST_MakePoint(21.05, 52.25), 4326)::geography,
             'EXACT_PUBLIC', 'ACTIVE', 10, 4, 6, true
         ) RETURNING id",
    )
    .bind(operator_id)
    .bind(city_id)
    .fetch_one(pool)
    .await
    .expect("seed facility");
    let ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, operator_id, city_id, city_name,
             country_code, location_precision, status, net_count, fac_count,
             active
         ) VALUES (
             'PEERINGDB', 'ixp:history-1', 'Synthetic IXP History', $1, $2,
             'Warszawa', 'PL', 'UNKNOWN', 'ACTIVE', 50, 5, true
         ) RETURNING id",
    )
    .bind(operator_id)
    .bind(city_id)
    .fetch_one(pool)
    .await
    .expect("seed ixp");
    sqlx::query(
        "INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count,
             operational_port_count, rs_peer_port_count,
             declared_speed_mbps, operational_speed_mbps, active
         ) VALUES ($1, $2, 'PEERINGDB', 10, 8, 2, 100000, 80000, true)",
    )
    .bind(ixp_id)
    .bind(operator_id)
    .execute(pool)
    .await
    .expect("seed member");
    let asn_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_asns (
             asn, name, normalized_name, country_code, operator_id, source_key,
             active
         ) VALUES (
             64500, 'Synthetic AS64500 History', 'synthetic as64500 history',
             'PL', $1, 'ROUTEVIEWS', true
         ) RETURNING id",
    )
    .bind(operator_id)
    .fetch_one(pool)
    .await
    .expect("seed asn");
    let coverage_unit_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level, active
         ) VALUES (
             'ARCEP_COVERAGE', 'FR', 'FR-HISTORY-LAU-1',
             'Unité History', 'LAU', true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("seed coverage unit");
    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date,
             geography_type, active
         ) VALUES
             ($1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 72.5000, 'percent',
              '2026-09-30', 'PREMISES', true),
             ($1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 50.0000, 'percent',
              '2026-06-30', 'PREMISES', true),
             ($1, 'ARCEP_COVERAGE', '5G', 'COVERAGE_PCT', 81.0000, 'percent',
              '2026-09-30', 'OUTDOOR', true)",
    )
    .bind(coverage_unit_id)
    .execute(pool)
    .await
    .expect("seed coverage stats");
    (
        route_id,
        pending_route,
        disabled_route,
        landing_id,
        facility_id,
        ixp_id,
        operator_id,
        asn_id,
        coverage_unit_id,
        city_id,
    )
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn snapshot_lifecycle_safe_json_and_idempotency_match_contract(pool: PgPool) {
    let seeded = seed_full_snapshot_fixture(&pool).await;
    let (
        route_id,
        pending_route,
        disabled_route,
        _landing_id,
        _facility_id,
        ixp_id,
        operator_id,
        _asn_id,
        coverage_unit_id,
        _city_id,
    ) = seeded;
    let before_tables: Vec<i64> = {
        let mut counts = Vec::new();
        for table in [
            "network_routes",
            "network_landings",
            "network_landing_points",
            "network_facilities",
            "network_ixps",
            "network_ixp_members",
            "network_cities",
            "network_operators",
            "network_asns",
            "network_coverage_units",
            "network_coverage_stats",
            "network_import_runs",
            "fetch_cache",
            "source_catalog",
        ] {
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {}",
                table.replace("network_landings", "network_landing_points")
            )))
            .fetch_one(&pool)
            .await
            .unwrap_or_else(|error| panic!("count {table}: {error}"));
            counts.push(count);
        }
        counts
    };

    let first_now = day(2026, 12, 18);
    let first = run_history_snapshot(&pool, first_now, 730)
        .await
        .expect("first history snapshot");
    assert!(first.seen >= 9, "seen={}", first.seen);
    assert!(first.changed > 0, "first run must record changes");
    assert!(!first.skipped);

    let snapshots: Vec<(String, i64, String, String, bool, bool, String)> = sqlx::query_as(
        "SELECT entity_type::text, entity_id, source_key::text, safe_state::text,
                active, fetched_at = $1::timestamptz, snapshot_date::text
         FROM network_entity_snapshots
         ORDER BY entity_type, entity_id",
    )
    .bind(first_now)
    .fetch_all(&pool)
    .await
    .expect("read snapshots");
    assert_eq!(snapshots.len(), 9, "one snapshot per entity type");
    let entity_types: Vec<&str> = snapshots.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(
        entity_types,
        vec![
            "ASN",
            "CITY",
            "COVERAGE_UNIT",
            "FACILITY",
            "IXP",
            "LANDING",
            "MEMBER",
            "OPERATOR",
            "ROUTE"
        ]
    );
    for row in &snapshots {
        assert!(row.4, "{} {} must be active", row.0, row.1);
        assert!(row.5, "fetched_at must use injected now");
        assert_eq!(row.6, "2026-12-18");
        let state: Value = serde_json::from_str(&row.3).expect("valid safe_state json");
        assert_no_forbidden_json(
            &state,
            &[
                "14.5528", "53.4285", "18.6466", "54.3520", "21.05", "52.25", "21.0", "52.0",
            ],
            &row.0,
        );
        assert_eq!(state["active"], Value::Bool(true));
    }
    let route_state: Value = snapshots
        .iter()
        .find(|row| row.0 == "ROUTE")
        .map(|row| serde_json::from_str(&row.3).unwrap())
        .expect("route snapshot");
    assert_eq!(route_state["name"], "Synthetic Route History");
    assert_eq!(route_state["capacity_gbps"], 400.0);
    assert_eq!(route_state["fiber_pairs"], 24);
    assert_eq!(route_state["owners"], serde_json::json!(["Orange Polska"]));

    let landing_state: Value = snapshots
        .iter()
        .find(|row| row.0 == "LANDING")
        .map(|row| serde_json::from_str(&row.3).unwrap())
        .expect("landing snapshot");
    assert_eq!(landing_state["location_precision"], "EXACT_PUBLIC");
    assert_eq!(landing_state["has_location"], Value::Bool(true));
    assert_eq!(landing_state["scope"], "EUROPE");
    let facility_state: Value = snapshots
        .iter()
        .find(|row| row.0 == "FACILITY")
        .map(|row| serde_json::from_str(&row.3).unwrap())
        .expect("facility snapshot");
    assert_eq!(facility_state["has_location"], Value::Bool(true));
    assert_eq!(facility_state["net_count"], 10);

    let member_state: Value = snapshots
        .iter()
        .find(|row| row.0 == "MEMBER")
        .map(|row| serde_json::from_str(&row.3).unwrap())
        .expect("member snapshot");
    let member_row = snapshots
        .iter()
        .find(|row| row.0 == "MEMBER")
        .expect("member snapshot row");
    assert_eq!(member_row.1, member_entity_id(ixp_id, operator_id));
    assert_eq!(member_state["ixp_id"], ixp_id);
    assert_eq!(member_state["operator_id"], operator_id);
    assert_eq!(member_state["port_count"], 10);

    let coverage_state: Value = snapshots
        .iter()
        .find(|row| row.0 == "COVERAGE_UNIT")
        .map(|row| serde_json::from_str(&row.3).unwrap())
        .expect("coverage snapshot");
    let unit_id = snapshots
        .iter()
        .find(|row| row.0 == "COVERAGE_UNIT")
        .unwrap()
        .1;
    assert_eq!(unit_id, coverage_unit_id);
    assert_eq!(coverage_state["unit_code"], "FR-HISTORY-LAU-1");
    assert_eq!(coverage_state["level"], "LAU");
    let latest_stats = coverage_state["latest_stats"]
        .as_array()
        .expect("latest_stats array");
    assert_eq!(latest_stats.len(), 2, "latest period per tech/metric/geo");
    assert!(latest_stats.iter().any(|stat| {
        stat["technology"] == "FTTH"
            && stat["value"] == 72.5
            && stat["period_date"] == "2026-09-30"
            && stat["level"] == "LAU"
    }));
    assert!(
        !latest_stats
            .iter()
            .any(|stat| stat["technology"] == "FTTH" && stat["value"] == 50.0),
        "older FTTH period must not be included"
    );

    let changes: Vec<ChangeEventTuple> = sqlx::query_as(
        "SELECT entity_type::text, entity_id, entity_key::text, change_kind::text,
                changed_fields, before, after
         FROM network_change_events
         ORDER BY entity_type, entity_id",
    )
    .fetch_all(&pool)
    .await
    .expect("read change events");
    assert_eq!(changes.len(), 9);
    for change in &changes {
        assert_eq!(change.3, "CREATED");
        assert_eq!(change.2, change.1.to_string());
        assert!(!change.4.is_empty());
        assert_eq!(change.5, serde_json::json!({}));
        assert_eq!(change.6["active"], Value::Bool(true));
    }
    for forbidden_source in ["OPEN_FIBRE_DATA", "IT_AGCOM_COVERAGE", "BAXTEL"] {
        let snapshots_for_source: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM network_entity_snapshots WHERE source_key = $1",
        )
        .bind(forbidden_source)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(snapshots_for_source, 0, "{forbidden_source}");
        let changes_for_source: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_change_events WHERE source_key = $1")
                .bind(forbidden_source)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(changes_for_source, 0, "{forbidden_source}");
    }
    let pending_snapshot: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_entity_snapshots WHERE entity_type = 'ROUTE' AND entity_id = $1",
    )
    .bind(pending_route)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pending_snapshot, 0);
    let disabled_snapshot: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_entity_snapshots WHERE entity_type = 'ROUTE' AND entity_id = $1",
    )
    .bind(disabled_route)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(disabled_snapshot, 0);

    let trend_count_first: i64 = sqlx::query_scalar("SELECT count(*) FROM network_trend_points")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(trend_count_first > 0);
    let pending_trends: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_trend_points WHERE source_key = 'OPEN_FIBRE_DATA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pending_trends, 0);

    let rerun = run_history_snapshot(&pool, first_now, 730)
        .await
        .expect("same-day rerun");
    assert_eq!(rerun.changed, 0, "same-day rerun must be idempotent");
    let snapshot_count: i64 = sqlx::query_scalar("SELECT count(*) FROM network_entity_snapshots")
        .fetch_one(&pool)
        .await
        .unwrap();
    let change_count: i64 = sqlx::query_scalar("SELECT count(*) FROM network_change_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    let trend_count_second: i64 = sqlx::query_scalar("SELECT count(*) FROM network_trend_points")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(snapshot_count, 9);
    assert_eq!(change_count, 9);
    assert_eq!(trend_count_second, trend_count_first);

    // Day 2: one route field change, all other entities unchanged.
    let second_now = day(2026, 12, 19);
    sqlx::query(
        "UPDATE network_routes
         SET name = 'Synthetic Route History v2', capacity_gbps = 800.00
         WHERE id = $1",
    )
    .bind(route_id)
    .execute(&pool)
    .await
    .unwrap();
    let second = run_history_snapshot(&pool, second_now, 730)
        .await
        .expect("second day snapshot");
    assert!(second.changed > 0);
    let day2_changes: Vec<(String, i64, String, Vec<String>, Value, Value)> = sqlx::query_as(
        "SELECT entity_type::text, entity_id, change_kind::text, changed_fields,
                before, after
         FROM network_change_events
         WHERE snapshot_date = '2026-12-19'
         ORDER BY entity_type, entity_id",
    )
    .fetch_all(&pool)
    .await
    .expect("read day2 changes");
    assert_eq!(day2_changes.len(), 1, "only route changed");
    let route_change = &day2_changes[0];
    assert_eq!(route_change.0, "ROUTE");
    assert_eq!(route_change.1, route_id);
    assert_eq!(route_change.2, "UPDATED");
    assert_eq!(
        route_change.3,
        vec!["capacity_gbps".to_string(), "name".to_string()]
    );
    assert_eq!(
        route_change.4,
        serde_json::json!({"capacity_gbps": 400.0, "name": "Synthetic Route History"})
    );
    assert_eq!(
        route_change.5,
        serde_json::json!({"capacity_gbps": 800.0, "name": "Synthetic Route History v2"})
    );

    // Day 3: deactivate the route (soft delete).
    let third_now = day(2026, 12, 20);
    sqlx::query("UPDATE network_routes SET active = false WHERE id = $1")
        .bind(route_id)
        .execute(&pool)
        .await
        .unwrap();
    run_history_snapshot(&pool, third_now, 730)
        .await
        .expect("deactivate snapshot");
    let deactivated: (String, Vec<String>, Value, Value, bool) = sqlx::query_as(
        "SELECT ce.change_kind::text, ce.changed_fields, ce.before, ce.after,
                s.active
         FROM network_change_events ce
         JOIN network_entity_snapshots s
           ON s.entity_type = ce.entity_type AND s.entity_id = ce.entity_id
          AND s.source_key = ce.source_key AND s.snapshot_date = ce.snapshot_date
         WHERE ce.entity_type = 'ROUTE' AND ce.entity_id = $1
           AND ce.snapshot_date = '2026-12-20'",
    )
    .bind(route_id)
    .fetch_one(&pool)
    .await
    .expect("deactivated event");
    assert_eq!(deactivated.0, "DEACTIVATED");
    assert_eq!(deactivated.1, vec!["active".to_string()]);
    assert_eq!(deactivated.2, serde_json::json!({"active": true}));
    assert_eq!(deactivated.3, serde_json::json!({"active": false}));
    assert!(!deactivated.4);

    // Day 4: reactivate.
    let fourth_now = day(2026, 12, 21);
    sqlx::query("UPDATE network_routes SET active = true WHERE id = $1")
        .bind(route_id)
        .execute(&pool)
        .await
        .unwrap();
    run_history_snapshot(&pool, fourth_now, 730)
        .await
        .expect("reactivate snapshot");
    let reactivated: (String, Vec<String>, Value, Value) = sqlx::query_as(
        "SELECT change_kind::text, changed_fields, before, after
         FROM network_change_events
         WHERE entity_type = 'ROUTE' AND entity_id = $1
           AND snapshot_date = '2026-12-21'",
    )
    .bind(route_id)
    .fetch_one(&pool)
    .await
    .expect("reactivated event");
    assert_eq!(reactivated.0, "REACTIVATED");
    assert_eq!(reactivated.1, vec!["active".to_string()]);
    assert_eq!(reactivated.2, serde_json::json!({"active": false}));
    assert_eq!(reactivated.3, serde_json::json!({"active": true}));

    // Day 5: no data changes -> no new change events.
    let fifth_now = day(2026, 12, 22);
    let before_fifth: i64 = sqlx::query_scalar("SELECT count(*) FROM network_change_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    run_history_snapshot(&pool, fifth_now, 730)
        .await
        .expect("unchanged snapshot");
    let after_fifth: i64 = sqlx::query_scalar("SELECT count(*) FROM network_change_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        after_fifth, before_fifth,
        "unchanged entities must not emit events"
    );

    let after_tables: Vec<i64> = {
        let mut counts = Vec::new();
        for table in [
            "network_routes",
            "network_landings",
            "network_landing_points",
            "network_facilities",
            "network_ixps",
            "network_ixp_members",
            "network_cities",
            "network_operators",
            "network_asns",
            "network_coverage_units",
            "network_coverage_stats",
            "network_import_runs",
            "fetch_cache",
            "source_catalog",
        ] {
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {}",
                table.replace("network_landings", "network_landing_points")
            )))
            .fetch_one(&pool)
            .await
            .unwrap_or_else(|error| panic!("count {table}: {error}"));
            counts.push(count);
        }
        counts
    };
    assert_eq!(
        after_tables, before_tables,
        "domain/source tables untouched"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabled_and_pending_sources_are_not_snapshotted_or_trended(pool: PgPool) {
    let route_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, active
         ) VALUES (
             'OSM', 'route:gate-1', 'Gate Route', 'gate route',
             'TERRESTRIAL_FIBER', 'ACTIVE', 'HIGH', true
         ) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let pending_route: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, active
         ) VALUES (
             'OPEN_FIBRE_DATA', 'route:gate-pending', 'Pending Gate Route',
             'pending gate route', 'TERRESTRIAL_FIBER', 'ACTIVE', 'LOW', true
         ) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let disabled_route: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, active
         ) VALUES (
             'IT_AGCOM_COVERAGE', 'route:gate-disabled', 'Disabled Gate Route',
             'disabled gate route', 'TERRESTRIAL_FIBER', 'ACTIVE', 'LOW', true
         ) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let first_now = day(2026, 12, 18);
    run_history_snapshot(&pool, first_now, 730)
        .await
        .expect("first gated snapshot");
    let route_snapshots: Vec<(i64, String)> = sqlx::query_as(
        "SELECT entity_id, source_key::text FROM network_entity_snapshots
         WHERE entity_type = 'ROUTE' ORDER BY entity_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(route_snapshots, vec![(route_id, "OSM".to_string())]);
    for excluded in [pending_route, disabled_route] {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM network_entity_snapshots WHERE entity_id = $1",
        )
        .bind(excluded)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 0);
    }
    let trend_sources: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT source_key::text FROM network_trend_points
         WHERE metric = 'routes_active' ORDER BY source_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(trend_sources, vec!["OSM".to_string()]);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OSM'")
        .execute(&pool)
        .await
        .unwrap();
    let second_now = day(2026, 12, 19);
    run_history_snapshot(&pool, second_now, 730)
        .await
        .expect("disabled source snapshot");
    let day2_snapshot: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_entity_snapshots WHERE snapshot_date = '2026-12-19'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(day2_snapshot, 0, "disabled source must be hidden");
    let change_count: i64 = sqlx::query_scalar("SELECT count(*) FROM network_change_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        change_count, 1,
        "disabled source must not emit deactivation events"
    );
    let day2_trends: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_trend_points WHERE period_date = '2026-12-19'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(day2_trends, 0, "disabled source must not emit trend points");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn trend_points_aggregate_medians_units_and_latest_periods(pool: PgPool) {
    let empty_now = day(2026, 12, 18);
    let empty_stats = run_history_snapshot(&pool, empty_now, 730)
        .await
        .expect("empty snapshot");
    assert_eq!(empty_stats.seen, 0);
    assert_eq!(empty_stats.changed, 0);
    let empty_trend_count: i64 = sqlx::query_scalar("SELECT count(*) FROM network_trend_points")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        empty_trend_count, 0,
        "no data must not fabricate trend points"
    );

    // Routes: 2 active OSM + 1 inactive OSM + disabled/pending sources ignored.
    let route_ids: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, active
         ) VALUES
             ('OSM', 'route:t1', 'Trend Route 1', 'trend route 1', 'TERRESTRIAL_FIBER', 'ACTIVE', 'HIGH', true),
             ('OSM', 'route:t2', 'Trend Route 2', 'trend route 2', 'SUBMARINE_CABLE', 'ACTIVE', 'HIGH', true),
             ('OSM', 'route:t3', 'Trend Route 3', 'trend route 3', 'TERRESTRIAL_FIBER', 'ACTIVE', 'HIGH', false),
             ('OPEN_FIBRE_DATA', 'route:t4', 'Trend Route 4', 'trend route 4', 'TERRESTRIAL_FIBER', 'ACTIVE', 'LOW', true),
             ('IT_AGCOM_COVERAGE', 'route:t5', 'Trend Route 5', 'trend route 5', 'TERRESTRIAL_FIBER', 'ACTIVE', 'LOW', true)
         RETURNING id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(route_ids.len(), 5);

    // Landings: 2 active PL + 1 inactive PL + 1 active FR + 1 active external US.
    sqlx::query(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope,
             location_precision, status, active
         ) VALUES
             ('HELCOM_CABLES', 'landing:t1', 'Trend Landing 1', 'PL', 'EUROPE', 'UNKNOWN', 'ACTIVE', true),
             ('HELCOM_CABLES', 'landing:t2', 'Trend Landing 2', 'PL', 'EUROPE', 'UNKNOWN', 'ACTIVE', true),
             ('HELCOM_CABLES', 'landing:t3', 'Trend Landing 3', 'PL', 'EUROPE', 'UNKNOWN', 'ACTIVE', false),
             ('HELCOM_CABLES', 'landing:t4', 'Trend Landing 4', 'FR', 'EUROPE', 'UNKNOWN', 'ACTIVE', true)
         ",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope,
             external_country_code, external_country_name, location_precision,
             status, active
         ) VALUES (
             'HELCOM_CABLES', 'landing:t5', 'Trend Landing 5', NULL, 'EXTERNAL',
             'US', 'United States', 'UNKNOWN', 'ACTIVE', true
         )",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope,
             location_precision, status, active
         ) VALUES (
             'IT_AGCOM_COVERAGE', 'landing:disabled', 'Disabled Landing', 'PL',
             'EUROPE', 'UNKNOWN', 'ACTIVE', true
         )",
    )
    .execute(&pool)
    .await
    .unwrap();

    // IXP members aggregated per active gated IXP.
    let city_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location, source_key,
             external_id, active
         ) VALUES (
             'PL', 'geonames:trend-city', 'Warszawa Trend',
             'warszawa trend', ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
             'GEONAMES', 'geonames:trend-city', true
         ) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let op1: i64 = sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, operator_type,
             country_code, active
         ) VALUES ('PEERINGDB', 'op:t1', 'Trend Op 1', 'trend op 1', 'NETWORK', 'PL', true)
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let op2: i64 = sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, operator_type,
             country_code, active
         ) VALUES ('PEERINGDB', 'op:t2', 'Trend Op 2', 'trend op 2', 'NETWORK', 'PL', true)
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let op3: i64 = sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, operator_type,
             country_code, active
         ) VALUES ('PEERINGDB', 'op:t3', 'Trend Op 3', 'trend op 3', 'NETWORK', 'PL', true)
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, city_id, country_code,
             location_precision, status, active
         ) VALUES (
             'PEERINGDB', 'ixp:t1', 'Trend IXP', $1, 'PL', 'UNKNOWN', 'ACTIVE', true
         ) RETURNING id",
    )
    .bind(city_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count,
             operational_port_count, rs_peer_port_count,
             declared_speed_mbps, operational_speed_mbps, active
         ) VALUES
             ($1, $2, 'PEERINGDB', 10, 8, 2, 100000, 80000, true),
             ($1, $3, 'PEERINGDB', 20, 15, 5, 200000, 150000, true),
             ($1, $4, 'PEERINGDB', 999, 999, 0, 9999999, 9999999, false)
         ",
    )
    .bind(ixp_id)
    .bind(op1)
    .bind(op2)
    .bind(op3)
    .execute(&pool)
    .await
    .unwrap();

    // Coverage: 3 LAU FR FTTH values 10/20/100 at latest period -> median 20,
    // older period ignored, a COUNTRY-level unit ignored, 5G median 70.
    let units: Vec<i64> = {
        let mut ids = Vec::new();
        for index in 1..=3 {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO network_coverage_units (
                     source_key, country_code, unit_code, unit_name, level, active
                 ) VALUES (
                     'ARCEP_COVERAGE', 'FR', $1, $2, 'LAU', true
                 ) RETURNING id",
            )
            .bind(format!("FR-TREND-LAU-{index}"))
            .bind(format!("Unité Trend {index}"))
            .fetch_one(&pool)
            .await
            .unwrap();
            ids.push(id);
        }
        let country_unit: i64 = sqlx::query_scalar(
            "INSERT INTO network_coverage_units (
                 source_key, country_code, unit_code, unit_name, level, active
             ) VALUES (
                 'ARCEP_COVERAGE', 'FR', 'FR-TREND-COUNTRY', 'France Trend',
                 'COUNTRY', true
             ) RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let disabled_unit: i64 = sqlx::query_scalar(
            "INSERT INTO network_coverage_units (
                 source_key, country_code, unit_code, unit_name, level, active
             ) VALUES (
                 'IT_AGCOM_COVERAGE', 'DE', 'DE-TREND-LAU-1', 'Disabled Unit',
                 'LAU', true
             ) RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date,
                 geography_type, active
             ) VALUES
                 ($1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 10, 'percent', '2026-09-30', 'PREMISES', true),
                 ($2, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 20, 'percent', '2026-09-30', 'PREMISES', true),
                 ($3, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 100, 'percent', '2026-09-30', 'PREMISES', true),
                 ($1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 1, 'percent', '2026-06-30', 'PREMISES', true),
                 ($2, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 2, 'percent', '2026-06-30', 'PREMISES', true),
                 ($4, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 999, 'percent', '2026-09-30', 'PREMISES', true),
                 ($1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 1000, 'percent', '2026-09-30', 'OUTDOOR', true),
                 ($1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 2000, 'percent', '2026-09-30', 'INDOOR', true),
                 ($1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 5000, 'percent', '2026-06-30', 'OUTDOOR', true),
                 ($1, 'ARCEP_COVERAGE', '5G', 'COVERAGE_PCT', 60, 'percent', '2026-09-30', 'OUTDOOR', true),
                 ($2, 'ARCEP_COVERAGE', '5G', 'COVERAGE_PCT', 80, 'percent', '2026-09-30', 'OUTDOOR', true),
                 ($1, 'ARCEP_COVERAGE', '5G', 'COVERAGE_PCT', 999, 'percent', '2026-09-30', 'INDOOR', true),
                 ($1, 'ARCEP_COVERAGE', 'GIGABIT', 'COVERAGE_PCT', 50, 'percent', '2026-09-30', 'OUTDOOR', true),
                 ($1, 'ARCEP_COVERAGE', 'GIGABIT', 'COVERAGE_PCT', 5, 'percent', '2026-09-30', 'INDOOR', true),
                 ($2, 'ARCEP_COVERAGE', 'GIGABIT', 'COVERAGE_PCT', 90, 'percent', '2026-09-30', 'PREMISES', true),
                 ($5, 'IT_AGCOM_COVERAGE', 'FTTH', 'COVERAGE_PCT', 99, 'percent', '2026-09-30', 'PREMISES', true)
             ",
        )
        .bind(ids[0])
        .bind(ids[1])
        .bind(ids[2])
        .bind(country_unit)
        .bind(disabled_unit)
        .execute(&pool)
        .await
        .unwrap();
        ids.push(disabled_unit);
        ids
    };
    assert_eq!(units.len(), 4);

    // Country bandwidth: latest year per country/indicator only.
    sqlx::query(
        "INSERT INTO network_country_bandwidth (
             source_key, country_code, year, indicator, value, unit, active
         ) VALUES
             ('WORLD_BANK_BANDWIDTH', 'PL', 2024, 'IT.NET.BNDW', 100.0000, 'Mbps', true),
             ('WORLD_BANK_BANDWIDTH', 'PL', 2023, 'IT.NET.BNDW', 90.0000, 'Mbps', true),
             ('WORLD_BANK_BANDWIDTH', 'PL', 2024, 'IT.NET.BNDW.PC', 250.0000, 'bps_per_user', true),
             ('WORLD_BANK_BANDWIDTH', 'FR', 2024, 'IT.NET.BNDW', 500.0000, 'Mbps', true),
             ('WORLD_BANK_BANDWIDTH', 'PL', 2025, 'IT.NET.BNDW', 999.0000, 'Mbps', false)
         ",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Measured performance: latest period median per country/source.
    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, city_id, city_name, operator_key,
             network_kind, period_start, period_end, sample_count,
             median_download_mbps, median_latency_ms, active
         ) VALUES
             ('OOKLA_OPEN', 'PL', $1, 'Warszawa', 'all', 'FIXED',
              '2026-11-01', '2026-11-30', 200, 100.0, 10.0, true),
             ('OOKLA_OPEN', 'PL', $1, 'Warszawa', 'fixed-2', 'FIXED',
              '2026-11-01', '2026-11-30', 200, 300.0, 30.0, true),
             ('OOKLA_OPEN', 'PL', $1, 'Warszawa', 'old', 'FIXED',
              '2026-08-01', '2026-08-31', 200, 1.0, 2.0, true),
             ('MLAB_NDT', 'PL', $1, 'Warszawa', 'mlab', 'ALL',
              '2026-10-01', '2026-10-31', 200, 50.0, 15.0, true)
         ",
    )
    .bind(city_id)
    .execute(&pool)
    .await
    .unwrap();

    let now = day(2026, 12, 18);
    let stats = run_history_snapshot(&pool, now, 730)
        .await
        .expect("trend snapshot");
    assert!(stats.seen > 0);
    assert!(stats.changed > 0);

    #[derive(sqlx::FromRow)]
    struct TrendRow {
        entity_type: String,
        entity_key: String,
        metric: String,
        period_date: String,
        value: String,
        unit: String,
        source_key: String,
    }
    let points: Vec<TrendRow> = sqlx::query_as(
        "SELECT entity_type::text, entity_key::text, metric::text,
                period_date::text, value::text, unit::text, source_key::text
         FROM network_trend_points
         ORDER BY entity_type, entity_key, metric, source_key, period_date",
    )
    .fetch_all(&pool)
    .await
    .expect("read trend points");
    let find = |entity_type: &str, entity_key: &str, metric: &str, source_key: &str| -> &TrendRow {
        points
            .iter()
            .find(|row| {
                row.entity_type == entity_type
                    && row.entity_key == entity_key
                    && row.metric == metric
                    && row.source_key == source_key
            })
            .unwrap_or_else(|| {
                panic!(
                    "missing trend point {entity_type}/{entity_key}/{metric}/{source_key}: {points:?}",
                    points = points
                        .iter()
                        .map(|row| format!(
                            "{}/{}/{}/{}={} {} @ {}",
                            row.entity_type,
                            row.entity_key,
                            row.metric,
                            row.source_key,
                            row.value,
                            row.unit,
                            row.period_date
                        ))
                        .collect::<Vec<_>>()
                )
            })
    };

    let routes_active = find("SOURCE", "OSM", "routes_active", "OSM");
    assert_eq!(routes_active.value, "2.0000");
    assert_eq!(routes_active.unit, "count");
    assert_eq!(routes_active.period_date, "2026-12-18");
    assert!(!points.iter().any(|row| row.source_key == "OPEN_FIBRE_DATA"));
    assert!(
        !points
            .iter()
            .any(|row| row.source_key == "IT_AGCOM_COVERAGE")
    );

    let landings_pl = find("COUNTRY", "PL", "landings_active", "HELCOM_CABLES");
    assert_eq!(landings_pl.value, "2.0000");
    assert_eq!(landings_pl.unit, "count");
    let landings_fr = find("COUNTRY", "FR", "landings_active", "HELCOM_CABLES");
    assert_eq!(landings_fr.value, "1.0000");
    let external_us = find("COUNTRY", "US", "landings_external", "HELCOM_CABLES");
    assert_eq!(external_us.value, "1.0000");

    let ixpk = ixp_id.to_string();
    let declared = find("IXP", &ixpk, "declared_ixp_speed_mbps", "PEERINGDB");
    assert_eq!(declared.value, "300000.0000");
    assert_eq!(declared.unit, "Mbps");
    let operational = find("IXP", &ixpk, "operational_ixp_speed_mbps", "PEERINGDB");
    assert_eq!(operational.value, "230000.0000");
    assert_eq!(operational.unit, "Mbps");
    let ports = find("IXP", &ixpk, "declared_ixp_port_count", "PEERINGDB");
    assert_eq!(ports.value, "30.0000");
    assert_eq!(ports.unit, "count");
    let city_key = city_id.to_string();
    let city_declared = find("CITY", &city_key, "declared_ixp_speed_mbps", "PEERINGDB");
    assert_eq!(city_declared.value, "300000.0000");
    assert_eq!(city_declared.unit, "Mbps");

    let coverage_ftth = find("COVERAGE", "FR", "coverage_ftth_pct", "ARCEP_COVERAGE");
    assert_eq!(
        coverage_ftth.value, "20.0000",
        "PREMISES preferred per LAU unit; OUTDOOR/INDOOR duplicates must not double-weight (median of 10,20,100)"
    );
    assert_eq!(coverage_ftth.unit, "percent_median_units");
    assert_eq!(coverage_ftth.period_date, "2026-09-30");
    let coverage_5g = find("COVERAGE", "FR", "coverage_5g_pct", "ARCEP_COVERAGE");
    assert_eq!(
        coverage_5g.value, "70.0000",
        "OUTDOOR preferred over INDOOR per LAU unit"
    );
    assert_eq!(coverage_5g.unit, "percent_median_units");
    let coverage_gigabit = find("COVERAGE", "FR", "coverage_gigabit_pct", "ARCEP_COVERAGE");
    assert_eq!(
        coverage_gigabit.value, "70.0000",
        "OUTDOOR used when PREMISES missing; default PREMISES row; median of 50 and 90"
    );
    assert_eq!(coverage_gigabit.unit, "percent_median_units");
    assert_eq!(coverage_gigabit.period_date, "2026-09-30");
    assert!(
        !points
            .iter()
            .any(|row| row.entity_type == "COVERAGE" && row.entity_key == "DE"),
        "disabled coverage source must not produce points"
    );

    let bandwidth_mbps = find(
        "COUNTRY",
        "PL",
        "country_bandwidth_mbps",
        "WORLD_BANK_BANDWIDTH",
    );
    assert_eq!(bandwidth_mbps.value, "100.0000");
    assert_eq!(bandwidth_mbps.unit, "Mbps");
    assert_eq!(bandwidth_mbps.period_date, "2024-01-01");
    let bandwidth_pc = find(
        "COUNTRY",
        "PL",
        "country_bandwidth_bps_per_user",
        "WORLD_BANK_BANDWIDTH",
    );
    assert_eq!(bandwidth_pc.value, "250.0000");
    assert_eq!(bandwidth_pc.unit, "bps_per_user");
    let bandwidth_fr = find(
        "COUNTRY",
        "FR",
        "country_bandwidth_mbps",
        "WORLD_BANK_BANDWIDTH",
    );
    assert_eq!(bandwidth_fr.value, "500.0000");

    let download = find(
        "COUNTRY",
        "PL",
        "measured_median_download_mbps",
        "OOKLA_OPEN",
    );
    assert_eq!(download.value, "200.0000");
    assert_eq!(download.unit, "Mbps");
    assert_eq!(download.period_date, "2026-11-30");
    let latency = find("COUNTRY", "PL", "measured_median_latency_ms", "OOKLA_OPEN");
    assert_eq!(latency.value, "20.0000");
    assert_eq!(latency.unit, "ms");
    let mlab_download = find("COUNTRY", "PL", "measured_median_download_mbps", "MLAB_NDT");
    assert_eq!(mlab_download.value, "50.0000");
    assert_eq!(mlab_download.period_date, "2026-10-31");

    let rerun = run_history_snapshot(&pool, now, 730)
        .await
        .expect("same-day trend rerun");
    assert_eq!(rerun.changed, 0);
    let after_count: i64 = sqlx::query_scalar("SELECT count(*) FROM network_trend_points")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after_count, points.len() as i64);
}

async fn seed_alert_fixture(pool: &PgPool) -> (i64, i64, i64) {
    let user1: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('history-watch-user', 'hash', 'user') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let user2: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('history-watch-other', 'hash', 'user') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let watchdog1: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code
         ) VALUES (
             $1, 'Watch history 1', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/11/token1', '1465'
         ) RETURNING id",
    )
    .bind(user1)
    .fetch_one(pool)
    .await
    .unwrap();
    let watchdog2: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code
         ) VALUES (
             $1, 'Watch history 2', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/12/token2', '1465'
         ) RETURNING id",
    )
    .bind(user2)
    .fetch_one(pool)
    .await
    .unwrap();

    let route_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, capacity_gbps, active
         ) VALUES (
             'OSM', 'route:watch-1', 'Route SECRET_ROUTE_NAME',
             'route secret route name', 'TERRESTRIAL_FIBER', 'ACTIVE', 'HIGH',
             100.00, true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let coverage_unit_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level, active
         ) VALUES (
             'ARCEP_COVERAGE', 'FR', 'FR-WATCH-LAU-1', 'Unité Watch', 'LAU', true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date,
             geography_type, active
         ) VALUES (
             $1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 72.5, 'percent',
             '2026-09-30', 'PREMISES', true
         )",
    )
    .bind(coverage_unit_id)
    .execute(pool)
    .await
    .unwrap();

    let outage_now = day(2026, 12, 20);
    let outage_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, detected_at,
             active, created_at
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:watch-1',
             'Outage SECRET_OUTAGE_TITLE test@example.com', 'COUNTRY', 'PL',
             $1, true, $2
         ) RETURNING id",
    )
    .bind(outage_now - chrono::Duration::hours(2))
    .bind(outage_now - chrono::Duration::hours(1))
    .fetch_one(pool)
    .await
    .unwrap();

    sqlx::query(
        "UPDATE source_freshness
         SET stale = true, last_success_at = $1 - interval '30 days'
         WHERE source_key = 'OONI'",
    )
    .bind(outage_now)
    .execute(pool)
    .await
    .unwrap();

    let route_key = route_id.to_string();
    let watchlist_specs = vec![
        (user1, watchdog1, "ROUTE", route_key.clone(), "ANY"),
        (
            user1,
            watchdog1,
            "ROUTE",
            route_key.clone(),
            "ROUTE_CHANGED",
        ),
        (
            user1,
            watchdog1,
            "ROUTE",
            route_key.clone(),
            "CAPACITY_CHANGED",
        ),
        (
            user1,
            watchdog1,
            "COUNTRY",
            "FR".to_string(),
            "COVERAGE_CHANGED",
        ),
        (user1, watchdog1, "COUNTRY", "PL".to_string(), "OUTAGE"),
        (
            user1,
            watchdog1,
            "SOURCE",
            "OONI".to_string(),
            "FRESHNESS_STALE",
        ),
        (user1, watchdog2, "ROUTE", route_key, "ANY"),
    ];
    for (user, watchdog, entity_type, entity_key, filter) in watchlist_specs {
        sqlx::query(
            "INSERT INTO network_watchlist (
                 user_id, watchdog_id, entity_type, entity_key, change_filter
             ) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(user)
        .bind(watchdog)
        .bind(entity_type)
        .bind(&entity_key)
        .bind(filter)
        .execute(pool)
        .await
        .unwrap_or_else(|error| {
            panic!("insert watchlist {entity_type}/{entity_key}/{filter}: {error}")
        });
    }
    (route_id, coverage_unit_id, outage_id)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn watchlist_alerts_filters_dedupe_wrong_owner_and_payload_contract(pool: PgPool) {
    let (route_id, coverage_unit_id, outage_id) = seed_alert_fixture(&pool).await;
    let user1: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE username = 'history-watch-user'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let user2: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE username = 'history-watch-other'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let watchdog1: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM watchdogs WHERE name = 'Watch history 1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let watchdog2: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM watchdogs WHERE name = 'Watch history 2'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let wrong_watchlist_id: i64 =
        sqlx::query_scalar("SELECT id FROM network_watchlist WHERE watchdog_id = $1")
            .bind(watchdog2)
            .fetch_one(&pool)
            .await
            .unwrap();

    let first_now = day(2026, 12, 20);
    let first = run_history_snapshot(&pool, first_now, 730)
        .await
        .expect("watchlist snapshot day 1");
    assert!(first.changed > 0);

    #[derive(sqlx::FromRow)]
    struct AlertRow {
        watchdog_id: uuid::Uuid,
        user_id: uuid::Uuid,
        event_type: String,
        entity_type: String,
        entity_id: String,
        title: String,
        body: String,
        payload: Value,
        dedupe_key: String,
    }
    let alerts: Vec<AlertRow> = sqlx::query_as(
        "SELECT watchdog_id, user_id, event_type::text, entity_type::text,
                entity_id, title, body, payload, dedupe_key::text
         FROM alert_events
         ORDER BY entity_id, dedupe_key",
    )
    .fetch_all(&pool)
    .await
    .expect("read alerts");
    assert_eq!(
        alerts.len(),
        5,
        "route ANY + ROUTE_CHANGED + coverage + outage + freshness (wrong owner excluded)"
    );
    assert!(
        alerts.iter().all(|alert| alert.watchdog_id == watchdog1),
        "wrong-owner watchdog must never receive alerts"
    );
    assert_eq!(
        {
            let count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM alert_events WHERE watchdog_id = $1")
                    .bind(watchdog2)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            count
        },
        0
    );
    for alert in &alerts {
        assert_eq!(alert.event_type, "NETWORK_CHANGE");
        assert_eq!(alert.entity_type, "NETWORK");
        assert_eq!(alert.user_id, user1);
        assert!(!alert.title.is_empty());
        assert!(!alert.body.is_empty());
        assert!(alert.title.contains("sieci") || alert.title.contains("źródła"));
        assert!(
            alert.body.contains("Wykryto") || alert.body.contains("Dane źródła"),
            "{}",
            alert.body
        );
        assert_eq!(alert.dedupe_key.len(), 64);
        assert_no_forbidden_json(
            &alert.payload,
            &[
                "SECRET_ROUTE_NAME",
                "SECRET_OUTAGE_TITLE",
                "test@example.com",
            ],
            &alert.entity_id,
        );
        let watchlist_id = alert.payload["watchlist_id"]
            .as_i64()
            .expect("payload watchlist_id");
        let expected = alert_dedupe_key(
            watchlist_id,
            "NETWORK_CHANGE",
            &alert.entity_id,
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
        );
        assert_eq!(
            alert.dedupe_key, expected,
            "dedupe key must hash watchlist|event|entity|date"
        );
        for forbidden in [
            "SECRET_ROUTE_NAME",
            "SECRET_OUTAGE_TITLE",
            "test@example.com",
        ] {
            assert!(!alert.title.contains(forbidden));
            assert!(!alert.body.contains(forbidden));
        }
        assert!(
            alert.payload["watchlist_id"].as_i64() != Some(wrong_watchlist_id),
            "wrong-owner watchlist must not produce an alert"
        );
    }
    let route_alerts: Vec<&AlertRow> = alerts
        .iter()
        .filter(|alert| alert.entity_id == format!("route:{route_id}"))
        .collect();
    assert_eq!(route_alerts.len(), 2, "route ANY + ROUTE_CHANGED on day 1");
    let coverage_alert = alerts
        .iter()
        .find(|alert| alert.entity_id == format!("coverage_unit:{coverage_unit_id}"))
        .expect("coverage alert");
    assert!(coverage_alert.payload["filter"] == "COVERAGE_CHANGED");
    let outage_alert = alerts
        .iter()
        .find(|alert| alert.entity_id == format!("outage:{outage_id}"))
        .expect("outage alert");
    assert!(outage_alert.payload["trigger"] == "OUTAGE");
    assert_eq!(outage_alert.payload["scope"], "COUNTRY");
    assert_eq!(outage_alert.payload["country_code"], "PL");
    let freshness_alert = alerts
        .iter()
        .find(|alert| alert.entity_id == "source:OONI")
        .expect("freshness alert");
    assert!(freshness_alert.payload["trigger"] == "FRESHNESS_STALE");

    let rerun = run_history_snapshot(&pool, first_now, 730)
        .await
        .expect("watchlist same-day rerun");
    assert_eq!(rerun.changed, 0);
    let after_rerun: i64 = sqlx::query_scalar("SELECT count(*) FROM alert_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after_rerun, 5, "same-day rerun must not duplicate alerts");

    // Day 2: route capacity changes, coverage stat changes, stale source stays
    // stale, old outage falls outside the new window.
    let second_now = day(2026, 12, 21);
    sqlx::query("UPDATE network_routes SET capacity_gbps = 250.00 WHERE id = $1")
        .bind(route_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE network_coverage_stats SET value = 80.0
         WHERE unit_id = $1 AND technology = 'FTTH'",
    )
    .bind(coverage_unit_id)
    .execute(&pool)
    .await
    .unwrap();
    run_history_snapshot(&pool, second_now, 730)
        .await
        .expect("watchlist snapshot day 2");
    let all_alerts: Vec<AlertRow> = sqlx::query_as(
        "SELECT watchdog_id, user_id, event_type::text, entity_type::text,
                entity_id, title, body, payload, dedupe_key::text
         FROM alert_events
         ORDER BY entity_id, dedupe_key",
    )
    .fetch_all(&pool)
    .await
    .expect("read final alerts");
    let day2: Vec<&AlertRow> = all_alerts
        .iter()
        .filter(|alert| alert.payload["snapshot_date"] == "2026-12-21")
        .collect();
    assert_eq!(
        day2.len(),
        5,
        "day2: route ANY/ROUTE_CHANGED/CAPACITY_CHANGED + coverage + freshness, no old outage; got {:?}",
        day2.iter()
            .map(|alert| format!(
                "{} filter={} trigger={}",
                alert.entity_id, alert.payload["filter"], alert.payload["trigger"]
            ))
            .collect::<Vec<_>>()
    );
    assert!(
        !day2
            .iter()
            .any(|alert| alert.entity_id == format!("outage:{outage_id}")),
        "old outage must not re-alert on the next day"
    );
    let capacity_alert = day2
        .iter()
        .find(|alert| alert.payload["filter"] == "CAPACITY_CHANGED")
        .expect("capacity changed alert");
    assert_eq!(capacity_alert.entity_id, format!("route:{route_id}"));
    assert_eq!(
        capacity_alert.payload["changed_fields"],
        serde_json::json!(["capacity_gbps"])
    );
    assert!(
        day2.iter()
            .any(|alert| alert.entity_id == format!("coverage_unit:{coverage_unit_id}"))
    );
    assert!(day2.iter().any(|alert| alert.entity_id == "source:OONI"));
    let watch2_user: uuid::Uuid = sqlx::query_scalar("SELECT user_id FROM watchdogs WHERE id = $1")
        .bind(watchdog2)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(watch2_user, user2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn freshness_alerts_follow_platform_staleness_and_source_gating(pool: PgPool) {
    let user_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('history-freshness-user', 'hash', 'user') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let watchdog_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code
         ) VALUES (
             $1, 'Freshness watch', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/31/token', '1465'
         ) RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let now = day(2026, 12, 20);
    let old = now - chrono::Duration::hours(2);
    let fresh = now - chrono::Duration::minutes(5);
    let default_timer_stale = now - chrono::Duration::hours(25);
    let default_timer_fresh = now - chrono::Duration::hours(23);

    // OLD_LAST_SUCCESS: sf.stale=false, sf.stale_after_secs NULL, source_catalog
    // stale_after_secs=3600, last_success_at 2h old -> stale via COALESCE.
    sqlx::query("UPDATE source_catalog SET stale_after_secs = 3600 WHERE key = 'OONI'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO source_freshness (
             source_key, last_success_at, data_freshness, stale_after_secs, stale
         ) VALUES ('OONI', $1, 'DAILY', NULL, false)
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = EXCLUDED.last_success_at,
             stale = false,
             stale_after_secs = NULL",
    )
    .bind(old)
    .execute(&pool)
    .await
    .unwrap();

    // NULL_LAST_SUCCESS: never succeeded, all stale flags/timers null -> stale
    // through the isolated last_success_at IS NULL branch.
    sqlx::query("UPDATE source_catalog SET stale_after_secs = NULL WHERE key = 'ROUTEVIEWS'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO source_freshness (
             source_key, last_success_at, data_freshness, stale_after_secs, stale
         ) VALUES ('ROUTEVIEWS', NULL, 'WEEKLY', NULL, false)
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = NULL,
             stale = false,
             stale_after_secs = NULL",
    )
    .execute(&pool)
    .await
    .unwrap();

    // FRESH: sf.stale_after_secs populated (3600) and recent success -> fresh.
    sqlx::query("UPDATE source_catalog SET stale_after_secs = 3600 WHERE key = 'WIKIDATA'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO source_freshness (
             source_key, last_success_at, data_freshness, stale_after_secs, stale
         ) VALUES ('WIKIDATA', $1, 'WEEKLY', 3600, false)
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = EXCLUDED.last_success_at,
             stale = false,
             stale_after_secs = 3600",
    )
    .bind(fresh)
    .execute(&pool)
    .await
    .unwrap();

    // FRESH_VIA_CATALOG: sf.stale_after_secs NULL, source_catalog 3600, recent.
    sqlx::query("UPDATE source_catalog SET stale_after_secs = 3600 WHERE key = 'WRI_AQUEDUCT'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO source_freshness (
             source_key, last_success_at, data_freshness, stale_after_secs, stale
         ) VALUES ('WRI_AQUEDUCT', $1, 'YEARLY', NULL, false)
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = EXCLUDED.last_success_at,
             stale = false,
             stale_after_secs = NULL",
    )
    .bind(fresh)
    .execute(&pool)
    .await
    .unwrap();

    // APPROVED CONSENT_OK: approved+enabled+consent_required=true WITH recorded
    // evidence is gated in and alerts; old success via catalog timer -> alert.
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, enabled, auth_mode,
             key_free, terms_url, license_status, privacy_review,
             data_freshness, refresh_interval_secs, daily_budget,
             stale_after_secs, confidence, consent_required, consent_reference,
             consent_date
         ) VALUES (
             'TEST_HISTORY_CONSENT_OK', 'Synthetic consent source',
             'NETWORK_INFRA', 'Synthetic license', 'Synthetic attribution',
             true, 'FREE_NO_KEY', true, 'https://example.test/terms',
             'approved', 'Synthetic privacy review; no personal data.',
             'DAILY', 3600, 1, 3600, 'MEDIUM', true, 'SYNTH-CONSENT-REF',
             '2026-12-18'
         )",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO source_freshness (
             source_key, last_success_at, data_freshness, stale_after_secs, stale
         ) VALUES ('TEST_HISTORY_CONSENT_OK', $1, 'DAILY', NULL, false)",
    )
    .bind(old)
    .execute(&pool)
    .await
    .unwrap();

    // DEFAULT_86400_STALE/FRESH: non-null last_success_at with both freshness
    // and catalog timers NULL, isolating COALESCE(..., 86400) fallback:
    // 25h old -> stale alert; 23h old -> fresh and no alert.
    for (key, name) in [
        (
            "TEST_HISTORY_DEFAULT_STALE",
            "Synthetic default stale source",
        ),
        (
            "TEST_HISTORY_DEFAULT_FRESH",
            "Synthetic default fresh source",
        ),
    ] {
        sqlx::query(
            "INSERT INTO source_catalog (
                 key, name, category, license, attribution, enabled, auth_mode,
                 key_free, terms_url, license_status, privacy_review,
                 data_freshness, refresh_interval_secs, daily_budget,
                 stale_after_secs, confidence, consent_required
             ) VALUES (
                 $1, $2, 'NETWORK_INFRA', 'Synthetic license',
                 'Synthetic attribution', true, 'FREE_NO_KEY', true,
                 'https://example.test/terms', 'approved',
                 'Synthetic privacy review; no personal data.',
                 'DAILY', 3600, 1, NULL, 'MEDIUM', false
             )",
        )
        .bind(key)
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO source_freshness (
             source_key, last_success_at, data_freshness, stale_after_secs, stale
         ) VALUES
             ('TEST_HISTORY_DEFAULT_STALE', $1, 'DAILY', NULL, false),
             ('TEST_HISTORY_DEFAULT_FRESH', $2, 'DAILY', NULL, false)",
    )
    .bind(default_timer_stale)
    .bind(default_timer_fresh)
    .execute(&pool)
    .await
    .unwrap();

    // Disabled/pending/consent-pending sources must stay hidden even with old
    // or null freshness state. (The source_catalog_consent_chk constraint makes
    // approved+consent_required=true without evidence impossible; BAXTEL covers
    // the pending consent-required case, and CONSENT_OK above proves valid
    // recorded consent is admitted.)
    sqlx::query(
        "UPDATE source_catalog SET stale_after_secs = 3600 WHERE key = 'IT_AGCOM_COVERAGE'",
    )
    .execute(&pool)
    .await
    .unwrap();
    for key in ["IT_AGCOM_COVERAGE", "OPEN_FIBRE_DATA", "BAXTEL"] {
        sqlx::query(
            "INSERT INTO source_freshness (
                 source_key, last_success_at, data_freshness, stale_after_secs, stale
             ) VALUES ($1, $2, 'DAILY', NULL, false)
             ON CONFLICT (source_key) DO UPDATE SET
                 last_success_at = EXCLUDED.last_success_at,
                 stale = false,
                 stale_after_secs = NULL",
        )
        .bind(key)
        .bind(old)
        .execute(&pool)
        .await
        .unwrap();
    }

    for source_key in [
        "OONI",
        "ROUTEVIEWS",
        "WIKIDATA",
        "WRI_AQUEDUCT",
        "TEST_HISTORY_CONSENT_OK",
        "TEST_HISTORY_DEFAULT_STALE",
        "TEST_HISTORY_DEFAULT_FRESH",
        "IT_AGCOM_COVERAGE",
        "OPEN_FIBRE_DATA",
        "BAXTEL",
    ] {
        sqlx::query(
            "INSERT INTO network_watchlist (
                 user_id, watchdog_id, entity_type, entity_key, change_filter
             ) VALUES ($1, $2, 'SOURCE', $3, 'FRESHNESS_STALE')",
        )
        .bind(user_id)
        .bind(watchdog_id)
        .bind(source_key)
        .execute(&pool)
        .await
        .unwrap();
    }

    run_history_snapshot(&pool, now, 730)
        .await
        .expect("freshness snapshot");
    let alerts: Vec<(String, Value)> =
        sqlx::query_as("SELECT entity_id, payload FROM alert_events ORDER BY entity_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let ids: Vec<&str> = alerts.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "source:OONI",
            "source:ROUTEVIEWS",
            "source:TEST_HISTORY_CONSENT_OK",
            "source:TEST_HISTORY_DEFAULT_STALE"
        ],
        "old/null/25h-default-stale alerts; fresh/default-fresh/disabled/pending and consent-pending skipped"
    );
    for (id, payload) in &alerts {
        assert_eq!(payload["trigger"], "FRESHNESS_STALE");
        assert_eq!(payload["stale"], true);
        assert_eq!(payload["source_key"], id.strip_prefix("source:").unwrap());
    }
    for hidden in [
        "source:WIKIDATA",
        "source:WRI_AQUEDUCT",
        "source:TEST_HISTORY_DEFAULT_FRESH",
        "source:IT_AGCOM_COVERAGE",
        "source:OPEN_FIBRE_DATA",
        "source:BAXTEL",
    ] {
        assert!(!ids.contains(&hidden), "{hidden} must not alert");
    }
    let ooni_stale: bool =
        sqlx::query_scalar("SELECT stale FROM source_freshness WHERE source_key = 'OONI'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        !ooni_stale,
        "worker computes platform staleness without mutating source_freshness"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn watchlist_canonical_keys_cover_outage_asn_city_ixp_and_restrict_coverage(pool: PgPool) {
    let user_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('history-canonical-user', 'hash', 'user') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let watchdog_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code
         ) VALUES (
             $1, 'Canonical watch', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/32/token', '1465'
         ) RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let city_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location, source_key,
             external_id, active
         ) VALUES (
             'PL', 'geonames:canon-city', 'Canon City', 'canon city',
             ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
             'GEONAMES', 'geonames:canon-city', true
         ) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, city_id, country_code,
             location_precision, status, active
         ) VALUES (
             'PEERINGDB', 'ixp:canon-1', 'Canon IXP', $1, 'PL', 'UNKNOWN',
             'ACTIVE', true
         ) RETURNING id",
    )
    .bind(city_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let asn_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_asns (
             asn, name, normalized_name, country_code, source_key, active
         ) VALUES (
             64511, 'Canonical AS64511', 'canonical as64511', 'PL',
             'ROUTEVIEWS', true
         ) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let coverage_unit_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level, active
         ) VALUES (
             'ARCEP_COVERAGE', 'FR', 'FR-CANON-LAU-1', 'Unité Canon', 'LAU', true
         ) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date,
             geography_type, active
         ) VALUES (
             $1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 72.5, 'percent',
             '2026-09-30', 'PREMISES', true
         )",
    )
    .bind(coverage_unit_id)
    .execute(&pool)
    .await
    .unwrap();

    let now = day(2026, 12, 20);
    let created_at = now - chrono::Duration::hours(1);
    let detected_at = now - chrono::Duration::hours(2);
    let outage_asn: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, asn, detected_at, active,
             created_at
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:canon-asn', 'Synthetic ASN outage',
             'ASN', 64511, $1, true, $2
         ) RETURNING id",
    )
    .bind(detected_at)
    .bind(created_at)
    .fetch_one(&pool)
    .await
    .unwrap();
    let outage_orphan_asn: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, asn, detected_at, active,
             created_at
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:canon-orphan-asn',
             'Synthetic orphan ASN outage', 'ASN', 64599, $1, true, $2
         ) RETURNING id",
    )
    .bind(detected_at)
    .bind(created_at)
    .fetch_one(&pool)
    .await
    .unwrap();
    let outage_city_ixp: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, city_id, ixp_id,
             detected_at, active, created_at
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:canon-city-ixp',
             'Synthetic city/IXP outage', 'COUNTRY', 'PL', $1, $2, $3, true, $4
         ) RETURNING id",
    )
    .bind(city_id)
    .bind(ixp_id)
    .bind(detected_at)
    .bind(created_at)
    .fetch_one(&pool)
    .await
    .unwrap();

    let city_key = city_id.to_string();
    let ixp_key = ixp_id.to_string();
    let asn_key = asn_id.to_string();
    let watchlist_specs = vec![
        ("CITY", city_key.as_str(), "OUTAGE"),
        ("CITY", "FR-CANON-LAU-1", "COVERAGE_CHANGED"),
        ("COUNTRY", "FR", "COVERAGE_CHANGED"),
        ("IXP", ixp_key.as_str(), "OUTAGE"),
        ("IXP", ixp_key.as_str(), "ANY"),
        ("ASN", asn_key.as_str(), "OUTAGE"),
        ("ASN", "64511", "OUTAGE"),
        ("COUNTRY", "PL", "OUTAGE"),
    ];
    for (entity_type, entity_key, filter) in watchlist_specs {
        sqlx::query(
            "INSERT INTO network_watchlist (
                 user_id, watchdog_id, entity_type, entity_key, change_filter
             ) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(user_id)
        .bind(watchdog_id)
        .bind(entity_type)
        .bind(entity_key)
        .bind(filter)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| {
            panic!("insert canonical watchlist {entity_type}/{entity_key}/{filter}: {error}")
        });
    }
    let city_coverage_watchlist: i64 = sqlx::query_scalar(
        "SELECT id FROM network_watchlist
         WHERE entity_type = 'CITY' AND entity_key = 'FR-CANON-LAU-1'
           AND change_filter = 'COVERAGE_CHANGED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let legacy_asn_watchlist: i64 = sqlx::query_scalar(
        "SELECT id FROM network_watchlist
         WHERE entity_type = 'ASN' AND entity_key = '64511'
           AND change_filter = 'OUTAGE'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    run_history_snapshot(&pool, now, 730)
        .await
        .expect("canonical watchlist snapshot");
    #[derive(sqlx::FromRow)]
    struct AlertRow {
        entity_id: String,
        payload: Value,
    }
    let alerts: Vec<AlertRow> = sqlx::query_as(
        "SELECT entity_id, payload FROM alert_events ORDER BY entity_id, payload::text",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let find = |entity_id: &str, watchlist_type: &str, watchlist_key: &str| -> &AlertRow {
        alerts
            .iter()
            .find(|alert| {
                alert.entity_id == entity_id
                    && alert.payload["watchlist_entity_type"] == watchlist_type
                    && alert.payload["watchlist_entity_key"] == watchlist_key
            })
            .unwrap_or_else(|| {
                panic!(
                    "missing alert {entity_id}/{watchlist_type}/{watchlist_key}: {:?}",
                    alerts
                        .iter()
                        .map(|alert| format!(
                            "{}:{}:{} filter={} trigger={}",
                            alert.entity_id,
                            alert.payload["watchlist_entity_type"],
                            alert.payload["watchlist_entity_key"],
                            alert.payload["filter"],
                            alert.payload["trigger"]
                        ))
                        .collect::<Vec<_>>()
                )
            })
    };

    let asn_outage = find(&format!("outage:{outage_asn}"), "ASN", &asn_key);
    assert_eq!(asn_outage.payload["filter"], "OUTAGE");
    assert_eq!(asn_outage.payload["trigger"], "OUTAGE");
    assert_eq!(asn_outage.payload["asn"], 64511);
    assert_eq!(asn_outage.payload["asn_id"], asn_id);

    let city_outage = find(&format!("outage:{outage_city_ixp}"), "CITY", &city_key);
    assert_eq!(city_outage.payload["city_id"], city_id);
    let ixp_outage = find(&format!("outage:{outage_city_ixp}"), "IXP", &ixp_key);
    assert_eq!(ixp_outage.payload["ixp_id"], ixp_id);
    let ixp_change = find(&format!("ixp:{ixp_id}"), "IXP", &ixp_key);
    assert_eq!(ixp_change.payload["trigger"], "CHANGE");
    assert_eq!(ixp_change.payload["entity_type"], "IXP");
    let country_outage = find(&format!("outage:{outage_city_ixp}"), "COUNTRY", "PL");
    assert_eq!(country_outage.payload["target_entity_type"], "COUNTRY");

    let coverage_alert = find(
        &format!("coverage_unit:{coverage_unit_id}"),
        "COUNTRY",
        "FR",
    );
    assert_eq!(coverage_alert.payload["filter"], "COVERAGE_CHANGED");
    assert_eq!(coverage_alert.payload["entity_type"], "COVERAGE_UNIT");

    assert_eq!(alerts.len(), 7, "canonical watchlist alert set");
    assert!(
        !alerts
            .iter()
            .any(|alert| alert.entity_id == format!("outage:{outage_orphan_asn}")),
        "ASN outage without mapped active gated network_asns row must be skipped"
    );
    for prohibited in [city_coverage_watchlist, legacy_asn_watchlist] {
        assert!(
            !alerts
                .iter()
                .any(|alert| alert.payload["watchlist_id"] == prohibited),
            "watchlist {prohibited} uses a non-canonical key and must not alert"
        );
    }
    assert!(
        alerts
            .iter()
            .filter(|alert| alert.entity_id == format!("outage:{outage_city_ixp}"))
            .all(|alert| alert.payload["trigger"] == "OUTAGE"),
        "country/city/ixp outage watchers all match the same outage safely"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn retention_deletes_old_snapshots_changes_and_trend_points_only(pool: PgPool) {
    let now = day(2026, 12, 20);
    let retention_days = 60;
    sqlx::query(
        "INSERT INTO network_entity_snapshots (
             entity_type, entity_id, source_key, snapshot_date, safe_state, active
         ) VALUES
             ('ROUTE', 9001, 'OSM', '2026-09-01', '{}'::jsonb, true),
             ('ROUTE', 9002, 'OSM', '2026-11-01', '{}'::jsonb, true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_change_events (
             entity_type, entity_id, source_key, change_kind, snapshot_date
         ) VALUES
             ('ROUTE', 9001, 'OSM', 'CREATED', '2026-09-01'),
             ('ROUTE', 9002, 'OSM', 'CREATED', '2026-11-01')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_trend_points (
             entity_type, entity_key, metric, period_date, value, unit,
             source_key, fetched_at, active
         ) VALUES
             ('COUNTRY', 'PL', 'routes_active', '2026-09-01', 1, 'count', 'OSM',
              '2026-09-01T00:00:00Z', true),
             ('COUNTRY', 'PL', 'routes_active', '2026-11-01', 2, 'count', 'OSM',
              '2026-11-01T00:00:00Z', true),
             ('COUNTRY', 'PL', 'country_bandwidth_mbps', '2025-01-01', 10, 'Mbps',
              'WORLD_BANK_BANDWIDTH', $1, true)",
    )
    .bind(now)
    .execute(&pool)
    .await
    .unwrap();
    let before_import_runs: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();

    let stats = run_history_snapshot(&pool, now, retention_days)
        .await
        .expect("retention run");
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);

    let snapshots: Vec<i64> =
        sqlx::query_scalar("SELECT entity_id FROM network_entity_snapshots ORDER BY entity_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(snapshots, vec![9002]);
    let changes: Vec<i64> =
        sqlx::query_scalar("SELECT entity_id FROM network_change_events ORDER BY entity_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(changes, vec![9002]);
    let trends: Vec<(String, String)> = sqlx::query_as(
        "SELECT metric::text, period_date::text FROM network_trend_points
         ORDER BY metric, period_date",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        trends,
        vec![
            (
                "country_bandwidth_mbps".to_string(),
                "2025-01-01".to_string()
            ),
            ("routes_active".to_string(), "2026-11-01".to_string())
        ],
        "old fetched/period trend point removed; fresh latest-year point kept"
    );
    let after_import_runs: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after_import_runs, before_import_runs);
    assert_eq!(after_import_runs, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn run_once_records_heartbeat_and_worker_run_without_source_freshness(pool: PgPool) {
    let store = blob_store::ManualImportStore::in_memory();
    let now = day(2026, 12, 20);
    let freshness_before: (i64, i64) =
        sqlx::query_as("SELECT count(*), count(*) FILTER (WHERE stale) FROM source_freshness")
            .fetch_one(&pool)
            .await
            .unwrap();
    let stats =
        worker_runtime::run_once_at(&pool, &store, WorkerSource::NetworkHistorySnapshot, now)
            .await
            .expect("run_once_at network history")
            .expect("run stats");
    assert_eq!(stats, RunStats::default());

    let heartbeat: (String, i32, i64, i64) = sqlx::query_as(
        "SELECT status::text, expected_interval_secs, items_seen, items_changed
         FROM worker_heartbeats WHERE worker = 'network-history-snapshot'",
    )
    .fetch_one(&pool)
    .await
    .expect("worker heartbeat");
    assert_eq!(heartbeat, ("OK".to_string(), 86_400, 0, 0));

    let run: (String, bool, i64, i64) = sqlx::query_as(
        "SELECT status::text, finished_at >= started_at, items_seen, items_changed
         FROM worker_runs WHERE worker = 'network-history-snapshot'",
    )
    .fetch_one(&pool)
    .await
    .expect("worker run");
    assert_eq!(run, ("OK".to_string(), true, 0, 0));

    let freshness_after: (i64, i64) =
        sqlx::query_as("SELECT count(*), count(*) FILTER (WHERE stale) FROM source_freshness")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(freshness_after, freshness_before);
    let import_runs: i64 = sqlx::query_scalar("SELECT count(*) FROM network_import_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(import_runs, 0);
    let fetch_cache_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM fetch_cache")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fetch_cache_rows, 0);
}
