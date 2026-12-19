//! Admin data-status endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test data_status -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::{EXPECTED_SCHEMA_VERSION, Role, app};
use core_models::enums::INGEST_SOURCE_NAMES;

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_USER: &str = "203.0.113.90";
const IP_UNAUTH: &str = "203.0.113.91";
const IP_EMPTY: &str = "203.0.113.92";
const IP_SCHEMA: &str = "203.0.113.93";
const IP_COUNTS: &str = "203.0.113.94";
const IP_QUALITY: &str = "203.0.113.95";
const IP_ACTIVE: &str = "203.0.113.96";
const IP_DOWNLOAD: &str = "203.0.113.97";
const IP_SOURCES: &str = "203.0.113.98";
const IP_SENSITIVE: &str = "203.0.113.99";
const IP_FAILING: &str = "203.0.113.100";
const IP_CANONICAL: &str = "203.0.113.101";
const IP_BTS_COUNTS: &str = "203.0.113.102";
const IP_BTS_ZERO: &str = "203.0.113.103";
const IP_CELLS_GATED: &str = "203.0.113.104";

const RESOURCE_URL: &str = "https://ingest.example.test/private/data-status.zip";
const FILE_SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const ROW_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CHANNEL_KEY: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

struct SeedStation<'a> {
    source_type: &'a str,
    status: &'a str,
    location: Option<(f64, f64)>,
    precision: &'a str,
    with_channel: bool,
}

async fn seed_station(pool: &PgPool, station: SeedStation<'_>) -> Uuid {
    let business_key = Uuid::new_v4().simple().to_string();
    let id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO stations
             (business_key, source_type, station_name, station_kind, location,
              location_name, location_precision, status, row_hash)
         VALUES ($1, $2, 'Test station', 'FB',
                 CASE WHEN $3::float8 IS NULL THEN NULL
                      ELSE ST_SetSRID(ST_MakePoint($4::float8, $3::float8), 4326)::geography
                 END,
                 'Test', $5::location_precision, $6::station_status, $7)
         RETURNING id",
    )
    .bind(business_key)
    .bind(station.source_type)
    .bind(station.location.map(|(lat, _)| lat))
    .bind(station.location.map(|(_, lon)| lon))
    .bind(station.precision)
    .bind(station.status)
    .bind(ROW_HASH)
    .fetch_one(pool)
    .await
    .expect("station is seeded");

    if station.with_channel {
        sqlx::query(
            "INSERT INTO station_channels (station_id, channel_key, freq_tx_hz, row_hash)
             VALUES ($1, $2, 100000000, $3)",
        )
        .bind(id)
        .bind(CHANNEL_KEY)
        .bind(ROW_HASH)
        .execute(pool)
        .await
        .expect("station channel is seeded");
    }

    id
}

struct SeedRun<'a> {
    source_type: &'a str,
    status: &'a str,
    phase: &'a str,
    snapshot_date: Option<&'a str>,
    rows_read: i64,
    rows_total: Option<i64>,
    rows_processed: i64,
    error: Option<&'a str>,
    started_secs_ago: i64,
    finished_secs_ago: Option<i64>,
    last_progress_secs_ago: i64,
}

async fn seed_run(pool: &PgPool, run: SeedRun<'_>) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO ingest_runs
             (source_type, dataset_id, snapshot_date, resource_url, file_sha256,
              status, phase, rows_read, rows_total, rows_processed,
              rows_inserted, rows_updated, rows_expired, error,
              started_at, finished_at, last_progress_at)
         VALUES ($1, NULL, $2::date, $3, $4, $5, $6, $7, $8, $9, 1, 2, 3, $10,
                 now() - make_interval(secs => $11::double precision),
                 CASE WHEN $12::bigint IS NULL THEN NULL
                      ELSE now() - make_interval(secs => $12::double precision)
                 END,
                 now() - make_interval(secs => $13::double precision))
         RETURNING id",
    )
    .bind(run.source_type)
    .bind(run.snapshot_date)
    .bind(RESOURCE_URL)
    .bind(FILE_SHA256)
    .bind(run.status)
    .bind(run.phase)
    .bind(run.rows_read)
    .bind(run.rows_total)
    .bind(run.rows_processed)
    .bind(run.error)
    .bind(run.started_secs_ago)
    .bind(run.finished_secs_ago)
    .bind(run.last_progress_secs_ago)
    .fetch_one(pool)
    .await
    .expect("ingest run is seeded")
}

async fn seed_network_site(pool: &PgPool, source_type: &str, site_category: &str) {
    sqlx::query(
        "INSERT INTO network_sites
             (business_key, source_type, network_type, site_category, row_hash)
         VALUES ($1, $2, 'GSM', $3, $4)",
    )
    .bind(Uuid::new_v4().simple().to_string())
    .bind(source_type)
    .bind(site_category)
    .bind(ROW_HASH)
    .execute(pool)
    .await
    .expect("network site is seeded");
}

async fn seed_cell_site(pool: &PgPool, external_id: &str, active: bool) {
    sqlx::query(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, location,
              fetched_at, active, license, attribution)
         VALUES ('OPENCELLID', $1, 'LTE', 260, 1, 900, 100,
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 now(), $2, 'CC BY-SA 4.0', 'OpenCelliD attribution')",
    )
    .bind(external_id)
    .bind(active)
    .execute(pool)
    .await
    .expect("cell site is seeded");
}

async fn seed_derived_bts_site(pool: &PgPool, site_key: &str, match_state: &str) {
    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location_precision, match_state,
              confidence, refreshed_at)
         VALUES ($1, 'ORANGE', 'UKE_PERMIT', $2, 90, now())",
    )
    .bind(site_key)
    .bind(match_state)
    .execute(pool)
    .await
    .expect("derived BTS site is seeded");
}

async fn bts_item_keys(app: &Router, jar: &CookieJar, ip: &str) -> Vec<String> {
    let response = send(
        app,
        request(
            Method::GET,
            "/api/v1/bts?bbox=20.9,52.1,21.2,52.3",
            ip,
            jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    body_json(response).await["items"]
        .as_array()
        .expect("bts items")
        .iter()
        .map(|item| item["site_key"].as_str().expect("bts site_key").to_string())
        .collect()
}

async fn seed_registry_entry(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO registry_entries
             (business_key, registry_type, source_type, row_hash)
         VALUES ($1, 'MARITIME_COAST', 'REGISTRY', $2)",
    )
    .bind(Uuid::new_v4().simple().to_string())
    .bind(ROW_HASH)
    .execute(pool)
    .await
    .expect("registry entry is seeded");
}

async fn seed_reference_channel(pool: &PgPool, name: &str, freq_hz: i64) {
    sqlx::query(
        "INSERT INTO reference_channels (channel_group, channel_name, freq_hz)
         VALUES ('PKP', $1, $2)",
    )
    .bind(name)
    .bind(freq_hz)
    .execute(pool)
    .await
    .expect("reference channel is seeded");
}

async fn seed_live_repeater(pool: &PgPool, source_id: &str) {
    sqlx::query(
        "INSERT INTO live_repeaters (source_type, source_id, row_hash)
         VALUES ('BRANDMEISTER', $1, $2)",
    )
    .bind(source_id)
    .bind(ROW_HASH)
    .execute(pool)
    .await
    .expect("live repeater is seeded");
}

async fn seed_web_sdr(pool: &PgPool, name: &str, url: &str, is_active: bool) {
    sqlx::query(
        "INSERT INTO web_sdr_receivers (name, url, is_active)
         VALUES ($1, $2, $3)",
    )
    .bind(name)
    .bind(url)
    .bind(is_active)
    .execute(pool)
    .await
    .expect("web sdr receiver is seeded");
}

async fn admin(app: &Router, state: &api_server::AppState, ip: &str, username: &str) -> CookieJar {
    let (jar, _) =
        login_as_admin(&state.db, state, app, ip, username, "data status password").await;
    jar
}

async fn get_status(app: &Router, jar: &CookieJar, ip: &str) -> Value {
    let response = send(
        app,
        request(
            Method::GET,
            "/api/v1/admin/data-status",
            ip,
            jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    body_json(response).await
}

fn source<'a>(body: &'a Value, source_type: &str) -> &'a Value {
    body["sources"]
        .as_array()
        .expect("sources array")
        .iter()
        .find(|source| source["source_type"] == source_type)
        .unwrap_or_else(|| panic!("missing source {source_type}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_requires_admin(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    seed_user(
        &state.db,
        "status-user",
        "status password",
        Role::User,
        true,
    )
    .await;

    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_USER,
        "status-user",
        "status password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/data-status",
            IP_USER,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/data-status",
            IP_UNAUTH,
            &CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_empty_database(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_EMPTY, "empty-admin").await;

    let body = get_status(&app, &jar, IP_EMPTY).await;
    assert!(
        body["generated_at"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );

    let database = &body["database"];
    assert!(
        database["postgres_version"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert!(
        database["postgis_version"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert!(
        database["schema_version"]
            .as_i64()
            .is_some_and(|version| version >= EXPECTED_SCHEMA_VERSION)
    );
    assert!(
        database["size_bytes"]
            .as_i64()
            .is_some_and(|value| value > 0)
    );

    for field in [
        "stations",
        "stations_active",
        "stations_expired",
        "stations_confirmed_dead",
        "channels",
        "network_sites",
        "bts_sites",
        "opencellid_cells",
        "bts_canonical_sites",
        "bts_matched_sites",
        "bts_ambiguous_sites",
        "registry_entries",
        "reference_channels",
        "live_repeaters",
        "live_sondes",
        "web_sdrs",
    ] {
        assert_eq!(body["counts"][field], 0, "counts.{field} must be zero");
    }

    for field in [
        "stations_missing_location",
        "stations_unknown_precision",
        "stations_without_channels",
        "sources_failing",
        "failed_runs_7d",
    ] {
        assert_eq!(body["quality"][field], 0, "quality.{field} must be zero");
    }

    assert!(
        body["source_counts"]
            .as_array()
            .expect("source counts")
            .is_empty()
    );
    assert!(
        body["active_runs"]
            .as_array()
            .expect("active runs")
            .is_empty()
    );
    let workers = body["workers"].as_array().expect("workers");
    assert_eq!(
        workers.len(),
        40,
        "the 40 seeded catalog workers appear before their first heartbeat"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "uke-dab-worker"),
        "the UKE DAB+ worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "uke-dvb-worker"),
        "the UKE DVB-T/T2 worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "gios-air-quality"),
        "the GIOŚ air-quality worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "lorawan-gateways"),
        "the LORAWAN worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "pzk-repeaters"),
        "the PZK repeater worker seed is listed: {body}"
    );
    assert!(
        workers.iter().any(|worker| worker["worker"] == "dvref-ysf"),
        "the disabled DVRef worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "sipam-maritime"),
        "the SIPAM maritime worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "efis-spectrum"),
        "the disabled EFIS spectrum worker seed is listed: {body}"
    );
    assert!(
        workers.iter().any(|worker| worker["worker"] == "c13-atlas"),
        "the RIPE Atlas probe worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "c13-peeringdb"),
        "the PeeringDB network-infrastructure worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "opencellid"),
        "the OpenCelliD worker seed is listed: {body}"
    );
    assert!(
        workers
            .iter()
            .any(|worker| worker["worker"] == "bts-matcher"),
        "the derived BTS matcher worker seed is listed: {body}"
    );
    for worker in workers {
        assert_eq!(worker["status"], "UNKNOWN");
        assert_eq!(worker["has_run"], false);
        assert!(worker["last_started_at"].is_null());
        assert!(worker["healthy"].is_null());
    }

    let sources = body["sources"].as_array().expect("sources");
    assert_eq!(sources.len(), 10);
    for source in sources {
        assert_eq!(source["expected"], true);
        assert!(source["last_success"].is_null());
        assert!(source["last_attempt"].is_null());
        assert_eq!(source["stale"], true);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_schema_version_matches_migrations(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_SCHEMA, "schema-admin").await;

    let body = get_status(&app, &jar, IP_SCHEMA).await;
    let expected = match sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(max(version), 0) FROM _sqlx_migrations WHERE success",
    )
    .fetch_one(&pool)
    .await
    {
        Ok(version) => version,
        Err(error)
            if error
                .as_database_error()
                .and_then(|database_error| database_error.code())
                .is_some_and(|code| code == "42501") =>
        {
            EXPECTED_SCHEMA_VERSION
        }
        Err(error) => panic!("schema version is readable in tests: {error}"),
    };

    assert_eq!(body["database"]["schema_version"], expected);
    assert!(expected >= EXPECTED_SCHEMA_VERSION);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_counts_and_quality(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_COUNTS, "counts-admin").await;

    seed_station(
        &pool,
        SeedStation {
            source_type: "RRL",
            status: "ACTIVE",
            location: Some((52.2297, 21.0122)),
            precision: "EXACT",
            with_channel: true,
        },
    )
    .await;
    seed_station(
        &pool,
        SeedStation {
            source_type: "RRL",
            status: "ACTIVE",
            location: None,
            precision: "UNKNOWN",
            with_channel: false,
        },
    )
    .await;
    seed_station(
        &pool,
        SeedStation {
            source_type: "PWP",
            status: "EXPIRED",
            location: None,
            precision: "UNKNOWN",
            with_channel: false,
        },
    )
    .await;
    seed_station(
        &pool,
        SeedStation {
            source_type: "GSM",
            status: "CONFIRMED_DEAD",
            location: None,
            precision: "UNKNOWN",
            with_channel: false,
        },
    )
    .await;

    seed_network_site(&pool, "RRL", "BTS").await;
    seed_network_site(&pool, "PWP", "OTHER").await;
    seed_registry_entry(&pool).await;
    seed_reference_channel(&pool, "PKP-1", 100_000_000).await;
    seed_reference_channel(&pool, "PKP-2", 200_000_000).await;
    seed_live_repeater(&pool, "BM-1").await;
    seed_live_repeater(&pool, "BM-2").await;
    sqlx::query("INSERT INTO live_sondes (serial) VALUES ('S1234567')")
        .execute(&pool)
        .await
        .expect("live sonde is seeded");
    seed_web_sdr(&pool, "Active one", "https://one.example.test/", true).await;
    seed_web_sdr(&pool, "Active two", "https://two.example.test/", true).await;
    seed_web_sdr(&pool, "Inactive", "https://inactive.example.test/", false).await;

    seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "FAILED",
            phase: "DONE",
            snapshot_date: None,
            rows_read: 1,
            rows_total: Some(1),
            rows_processed: 1,
            error: Some("recent failure"),
            started_secs_ago: 60,
            finished_secs_ago: Some(30),
            last_progress_secs_ago: 30,
        },
    )
    .await;
    seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "FAILED",
            phase: "DONE",
            snapshot_date: None,
            rows_read: 1,
            rows_total: Some(1),
            rows_processed: 1,
            error: Some("old failure"),
            started_secs_ago: 8 * 24 * 3600,
            finished_secs_ago: Some(8 * 24 * 3600 - 60),
            last_progress_secs_ago: 8 * 24 * 3600 - 60,
        },
    )
    .await;

    let body = get_status(&app, &jar, IP_COUNTS).await;

    assert_eq!(body["counts"]["stations"], 4);
    assert_eq!(body["counts"]["stations_active"], 2);
    assert_eq!(body["counts"]["stations_expired"], 1);
    assert_eq!(body["counts"]["stations_confirmed_dead"], 1);
    assert_eq!(body["counts"]["channels"], 1);
    assert_eq!(body["counts"]["network_sites"], 2);
    assert_eq!(
        body["counts"]["bts_sites"], 1,
        "only BTS sites are counted separately"
    );
    assert_eq!(body["counts"]["registry_entries"], 1);
    assert_eq!(body["counts"]["reference_channels"], 2);
    assert_eq!(body["counts"]["live_repeaters"], 2);
    assert_eq!(body["counts"]["live_sondes"], 1);
    assert_eq!(
        body["counts"]["web_sdrs"], 2,
        "inactive WebSDRs are excluded"
    );

    assert_eq!(body["quality"]["stations_missing_location"], 1);
    assert_eq!(body["quality"]["stations_unknown_precision"], 1);
    assert_eq!(body["quality"]["stations_without_channels"], 1);
    assert_eq!(
        body["quality"]["sources_failing"], 1,
        "RRL's latest attempt failed"
    );
    assert_eq!(body["quality"]["failed_runs_7d"], 1);

    assert_eq!(
        body["source_counts"],
        json!([
            {"source_type": "RRL", "stations": 2, "channels": 1},
            {"source_type": "PWP", "stations": 1, "channels": 0},
            {"source_type": "GSM", "stations": 1, "channels": 0},
        ])
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_counts_include_opencellid_and_canonical_bts(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_BTS_COUNTS, "bts-counts-admin").await;

    seed_cell_site(&pool, "CELL-ACTIVE-1", true).await;
    seed_cell_site(&pool, "CELL-ACTIVE-2", true).await;
    seed_cell_site(&pool, "CELL-INACTIVE", false).await;
    seed_network_site(&pool, "GSM", "BTS").await;
    seed_network_site(&pool, "GSM", "BTS").await;
    seed_derived_bts_site(&pool, "uke:0000000000000001", "MATCHED").await;
    seed_derived_bts_site(&pool, "uke:0000000000000002", "AMBIGUOUS").await;

    let body = get_status(&app, &jar, IP_BTS_COUNTS).await;
    let counts = &body["counts"];

    assert_eq!(
        counts["opencellid_cells"], 2,
        "active OpenCelliD cells are counted even without the matcher"
    );
    assert_eq!(
        counts["bts_canonical_sites"], 2,
        "every derived BTS site is counted"
    );
    assert_eq!(counts["bts_matched_sites"], 1);
    assert_eq!(counts["bts_ambiguous_sites"], 1);
    assert_eq!(
        counts["bts_sites"], 2,
        "the raw UKE BTS subtotal keeps its network_sites semantics"
    );
    assert_eq!(counts["network_sites"], 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_bts_counts_are_zero_before_matcher_runs(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_BTS_ZERO, "bts-zero-admin").await;

    seed_cell_site(&pool, "CELL-PENDING-1", true).await;
    seed_cell_site(&pool, "CELL-PENDING-2", true).await;
    seed_network_site(&pool, "GSM", "BTS").await;
    seed_network_site(&pool, "GSM", "BTS").await;

    let body = get_status(&app, &jar, IP_BTS_ZERO).await;
    let counts = &body["counts"];

    assert_eq!(counts["bts_canonical_sites"], 0);
    assert_eq!(counts["bts_matched_sites"], 0);
    assert_eq!(counts["bts_ambiguous_sites"], 0);
    assert_eq!(
        counts["opencellid_cells"], 2,
        "raw OpenCelliD inventory is visible before the first matcher run"
    );
    assert_eq!(counts["bts_sites"], 2);
    assert_eq!(counts["network_sites"], 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_counts_active_cells_even_when_opencellid_is_disabled(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_CELLS_GATED, "cells-gated-admin").await;

    let fixtures = common::bts::seed(&pool).await;
    let before = bts_item_keys(&app, &jar, IP_CELLS_GATED).await;
    assert!(
        before.iter().any(|key| key == &fixtures.cell_only_key),
        "the cell-only canonical site is visible while OPENCELLID is enabled: {before:?}"
    );

    common::bts::set_opencellid_gate(&pool, false, "approved").await;

    let body = get_status(&app, &jar, IP_CELLS_GATED).await;
    assert_eq!(
        body["counts"]["opencellid_cells"], 4,
        "admin inventory counts the active physical cells regardless of the source gate"
    );
    assert!(
        body["counts"]["bts_canonical_sites"]
            .as_i64()
            .unwrap_or_default()
            > 0,
        "the derived layer is still counted while OPENCELLID is gated"
    );

    let after = bts_item_keys(&app, &jar, IP_CELLS_GATED).await;
    assert!(
        !after.iter().any(|key| key == &fixtures.cell_only_key),
        "the gated OpenCelliD-only site must not leak through /api/v1/bts: {after:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_source_counts_follow_canonical_source_order(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_CANONICAL, "canonical-admin").await;

    // One station for every source the platform expects a run for. The
    // canonical order is not alphabetical, so a fallback to the column's
    // default collation would fail the assertion below.
    for source_type in INGEST_SOURCE_NAMES {
        seed_station(
            &pool,
            SeedStation {
                source_type,
                status: "ACTIVE",
                location: None,
                precision: "UNKNOWN",
                with_channel: matches!(source_type, "RRL" | "REGISTRY"),
            },
        )
        .await;
    }

    // Unknown source types rank after every canonical source and keep a stable
    // alphabetical order among themselves.
    for source_type in ["wykaz", "osm"] {
        seed_station(
            &pool,
            SeedStation {
                source_type,
                status: "ACTIVE",
                location: None,
                precision: "UNKNOWN",
                with_channel: false,
            },
        )
        .await;
    }

    let body = get_status(&app, &jar, IP_CANONICAL).await;
    let rows = body["source_counts"].as_array().expect("source counts");
    let order: Vec<&str> = rows
        .iter()
        .map(|row| row["source_type"].as_str().expect("source_type"))
        .collect();

    let mut expected = INGEST_SOURCE_NAMES.to_vec();
    expected.extend(["osm", "wykaz"]);
    assert_eq!(order, expected);

    for row in rows {
        assert_eq!(row["stations"], 1, "{row}");
        let expected_channels = if matches!(
            row["source_type"].as_str().expect("source_type"),
            "RRL" | "REGISTRY"
        ) {
            1
        } else {
            0
        };
        assert_eq!(row["channels"], expected_channels, "{row}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_sources_failing_uses_the_latest_attempt(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_FAILING, "failing-admin").await;

    // RRL failed earlier but its latest attempt succeeded.
    seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "FAILED",
            phase: "DONE",
            snapshot_date: None,
            rows_read: 2,
            rows_total: Some(2),
            rows_processed: 2,
            error: Some("earlier failure"),
            started_secs_ago: 7200,
            finished_secs_ago: Some(7140),
            last_progress_secs_ago: 7140,
        },
    )
    .await;
    seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "SUCCEEDED",
            phase: "DONE",
            snapshot_date: Some("2026-11-30"),
            rows_read: 10,
            rows_total: Some(10),
            rows_processed: 10,
            error: None,
            started_secs_ago: 3600,
            finished_secs_ago: Some(3540),
            last_progress_secs_ago: 3540,
        },
    )
    .await;

    // PWP succeeded earlier but its latest attempt failed.
    seed_run(
        &pool,
        SeedRun {
            source_type: "PWP",
            status: "SUCCEEDED",
            phase: "DONE",
            snapshot_date: Some("2026-11-29"),
            rows_read: 8,
            rows_total: Some(8),
            rows_processed: 8,
            error: None,
            started_secs_ago: 10_800,
            finished_secs_ago: Some(10_740),
            last_progress_secs_ago: 10_740,
        },
    )
    .await;
    seed_run(
        &pool,
        SeedRun {
            source_type: "PWP",
            status: "FAILED",
            phase: "DONE",
            snapshot_date: None,
            rows_read: 0,
            rows_total: Some(0),
            rows_processed: 0,
            error: Some("latest failure"),
            started_secs_ago: 3600,
            finished_secs_ago: Some(3540),
            last_progress_secs_ago: 3540,
        },
    )
    .await;

    // GSM has only a failing attempt.
    seed_run(
        &pool,
        SeedRun {
            source_type: "GSM",
            status: "FAILED",
            phase: "DONE",
            snapshot_date: None,
            rows_read: 1,
            rows_total: Some(1),
            rows_processed: 1,
            error: Some("only failure"),
            started_secs_ago: 3600,
            finished_secs_ago: Some(3540),
            last_progress_secs_ago: 3540,
        },
    )
    .await;

    let body = get_status(&app, &jar, IP_FAILING).await;

    assert_eq!(
        body["quality"]["sources_failing"], 2,
        "PWP and GSM have a failing latest attempt"
    );
    assert_eq!(
        body["quality"]["failed_runs_7d"], 3,
        "the historical count still includes RRL's earlier failure"
    );

    assert_eq!(source(&body, "RRL")["last_attempt"]["status"], "SUCCEEDED");
    assert_eq!(source(&body, "PWP")["last_attempt"]["status"], "FAILED");
    assert_eq!(source(&body, "GSM")["last_attempt"]["status"], "FAILED");
    assert!(source(&body, "AIRPORT")["last_attempt"].is_null());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_quality_ignores_inactive_stations(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_QUALITY, "quality-admin").await;

    for status in ["EXPIRED", "CONFIRMED_DEAD"] {
        seed_station(
            &pool,
            SeedStation {
                source_type: "RRL",
                status,
                location: None,
                precision: "UNKNOWN",
                with_channel: false,
            },
        )
        .await;
    }

    let body = get_status(&app, &jar, IP_QUALITY).await;
    assert_eq!(body["counts"]["stations"], 2);
    assert_eq!(body["quality"]["stations_missing_location"], 0);
    assert_eq!(body["quality"]["stations_unknown_precision"], 0);
    assert_eq!(body["quality"]["stations_without_channels"], 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_active_and_stalled_runs(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_ACTIVE, "active-admin").await;

    let stalled = seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "RUNNING",
            phase: "WRITE",
            snapshot_date: None,
            rows_read: 100,
            rows_total: Some(100),
            rows_processed: 50,
            error: None,
            started_secs_ago: 600,
            finished_secs_ago: None,
            last_progress_secs_ago: 300,
        },
    )
    .await;
    let fresh = seed_run(
        &pool,
        SeedRun {
            source_type: "PWP",
            status: "RUNNING",
            phase: "WRITE",
            snapshot_date: None,
            rows_read: 200,
            rows_total: Some(200),
            rows_processed: 50,
            error: None,
            started_secs_ago: 60,
            finished_secs_ago: None,
            last_progress_secs_ago: 10,
        },
    )
    .await;

    let body = get_status(&app, &jar, IP_ACTIVE).await;
    let runs = body["active_runs"].as_array().expect("active runs");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["id"], stalled, "oldest run is first");
    assert_eq!(runs[1]["id"], fresh);

    assert_eq!(runs[0]["phase"], "WRITE");
    assert_eq!(runs[0]["rows_total"], 100);
    assert_eq!(runs[0]["rows_processed"], 50);
    assert_eq!(runs[0]["stalled"], true);
    let stalled_elapsed = runs[0]["elapsed_seconds"].as_i64().expect("elapsed");
    assert!(
        (590..=610).contains(&stalled_elapsed),
        "stalled elapsed={stalled_elapsed}"
    );
    let stalled_pct = runs[0]["progress_pct"].as_f64().expect("progress");
    assert!((stalled_pct - 50.0).abs() < 0.001);

    assert_eq!(runs[1]["stalled"], false);
    let fresh_elapsed = runs[1]["elapsed_seconds"].as_i64().expect("elapsed");
    assert!(
        (50..=70).contains(&fresh_elapsed),
        "fresh elapsed={fresh_elapsed}"
    );
    let fresh_pct = runs[1]["progress_pct"].as_f64().expect("progress");
    assert!((fresh_pct - 25.0).abs() < 0.001);
    assert!(runs[0]["last_progress_at"].is_string());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_download_phase_is_not_stalled(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_DOWNLOAD, "download-admin").await;

    let id = seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "RUNNING",
            phase: "DOWNLOAD",
            snapshot_date: None,
            rows_read: 0,
            rows_total: None,
            rows_processed: 0,
            error: None,
            started_secs_ago: 600,
            finished_secs_ago: None,
            last_progress_secs_ago: 300,
        },
    )
    .await;

    let body = get_status(&app, &jar, IP_DOWNLOAD).await;
    let runs = body["active_runs"].as_array().expect("active runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["id"], id);
    assert_eq!(runs[0]["phase"], "DOWNLOAD");
    assert_eq!(runs[0]["stalled"], false);
    assert!(
        runs[0]["progress_pct"].is_null(),
        "no total means no percent"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_latest_success_and_stale_source(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_SOURCES, "sources-admin").await;

    let forty_days = 40 * 24 * 3600;
    let rrl_success = seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "SUCCEEDED",
            phase: "DONE",
            snapshot_date: Some("2026-01-15"),
            rows_read: 100,
            rows_total: Some(100),
            rows_processed: 100,
            error: None,
            started_secs_ago: forty_days,
            finished_secs_ago: Some(forty_days - 300),
            last_progress_secs_ago: forty_days - 300,
        },
    )
    .await;
    let rrl_failed = seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "FAILED",
            phase: "DONE",
            snapshot_date: None,
            rows_read: 5,
            rows_total: Some(5),
            rows_processed: 5,
            error: Some("download failed"),
            started_secs_ago: 24 * 3600,
            finished_secs_ago: Some(24 * 3600 - 60),
            last_progress_secs_ago: 24 * 3600 - 60,
        },
    )
    .await;
    let gsm_success = seed_run(
        &pool,
        SeedRun {
            source_type: "GSM",
            status: "SUCCEEDED",
            phase: "DONE",
            snapshot_date: Some("2026-03-01"),
            rows_read: 40,
            rows_total: Some(40),
            rows_processed: 40,
            error: None,
            started_secs_ago: 3600,
            finished_secs_ago: Some(3300),
            last_progress_secs_ago: 3300,
        },
    )
    .await;
    let airport_failed = seed_run(
        &pool,
        SeedRun {
            source_type: "AIRPORT",
            status: "FAILED",
            phase: "DONE",
            snapshot_date: None,
            rows_read: 3,
            rows_total: Some(3),
            rows_processed: 3,
            error: Some("parse failed"),
            started_secs_ago: 7200,
            finished_secs_ago: Some(7140),
            last_progress_secs_ago: 7140,
        },
    )
    .await;
    let pwp_legacy = seed_run(
        &pool,
        SeedRun {
            source_type: "PWP",
            status: "SUCCEEDED",
            phase: "DOWNLOAD",
            snapshot_date: None,
            rows_read: 12,
            rows_total: None,
            rows_processed: 0,
            error: None,
            started_secs_ago: 3600,
            finished_secs_ago: Some(3300),
            last_progress_secs_ago: 3300,
        },
    )
    .await;

    sqlx::query("UPDATE ingest_runs SET rows_skipped = 7, rows_deduplicated = 3 WHERE id = $1")
        .bind(rrl_success)
        .execute(&pool)
        .await
        .expect("quality counters are seeded");

    let body = get_status(&app, &jar, IP_SOURCES).await;
    assert_eq!(body["sources"].as_array().expect("sources").len(), 10);
    assert_eq!(
        body["quality"]["sources_failing"], 2,
        "RRL and AIRPORT have a failing latest attempt"
    );

    let rrl = source(&body, "RRL");
    assert_eq!(rrl["last_success"]["id"], rrl_success);
    assert_eq!(rrl["last_success"]["status"], "SUCCEEDED");
    assert_eq!(rrl["last_success"]["phase"], "DONE");
    assert_eq!(rrl["last_success"]["snapshot_date"], "2026-01-15");
    assert_eq!(rrl["last_success"]["rows_read"], 100);
    assert_eq!(rrl["last_success"]["rows_skipped"], 7);
    assert_eq!(rrl["last_success"]["rows_deduplicated"], 3);
    let age = rrl["last_success"]["age_seconds"]
        .as_i64()
        .expect("success age");
    assert!(age > 35 * 24 * 3600, "age={age}");
    assert_eq!(rrl["last_attempt"]["id"], rrl_failed);
    assert_eq!(rrl["last_attempt"]["status"], "FAILED");
    assert_eq!(rrl["last_attempt"]["error"], "download failed");
    assert!(rrl["last_success"]["error"].is_null());
    assert_eq!(rrl["stale"], true);

    let gsm = source(&body, "GSM");
    assert_eq!(gsm["last_success"]["id"], gsm_success);
    assert_eq!(gsm["last_attempt"]["id"], gsm_success);
    assert!(gsm["last_attempt"]["error"].is_null());
    assert_eq!(gsm["stale"], false);

    let airport = source(&body, "AIRPORT");
    assert!(airport["last_success"].is_null());
    assert_eq!(airport["last_attempt"]["id"], airport_failed);
    assert_eq!(airport["last_attempt"]["error"], "parse failed");
    assert_eq!(airport["stale"], true);

    let pwp = source(&body, "PWP");
    assert_eq!(pwp["last_success"]["id"], pwp_legacy);
    assert_eq!(
        pwp["last_success"]["phase"], "DONE",
        "legacy DOWNLOAD success is normalized to DONE"
    );
    assert_eq!(pwp["last_success"]["rows_read"], 12);
    assert!(
        pwp["last_success"]["rows_skipped"].is_null(),
        "historical runs keep NULL counters"
    );
    assert!(pwp["last_success"]["rows_deduplicated"].is_null());
    assert_eq!(pwp["stale"], false);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_status_never_exposes_resource_url_or_sha(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let jar = admin(&app, &state, IP_SENSITIVE, "sensitive-status-admin").await;

    seed_run(
        &pool,
        SeedRun {
            source_type: "RRL",
            status: "SUCCEEDED",
            phase: "DONE",
            snapshot_date: None,
            rows_read: 10,
            rows_total: Some(10),
            rows_processed: 10,
            error: None,
            started_secs_ago: 3600,
            finished_secs_ago: Some(3300),
            last_progress_secs_ago: 3300,
        },
    )
    .await;

    let body = get_status(&app, &jar, IP_SENSITIVE).await;
    let raw = body.to_string();
    for needle in ["resource_url", "file_sha256", RESOURCE_URL, FILE_SHA256] {
        assert!(
            !raw.contains(needle),
            "response must not expose {needle}: {raw}"
        );
    }

    let success = &source(&body, "RRL")["last_success"];
    assert!(success.get("resource_url").is_none());
    assert!(success.get("file_sha256").is_none());
}
