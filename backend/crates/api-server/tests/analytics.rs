//! Phase D1 coverage-analytics API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test analytics -- --ignored`
//!
//! The endpoint is authenticated, read-only, and current-state only. It counts
//! active UKE stations and active channels under an active station, never
//! selects `raw`, and gates worker freshness on an enabled/approved source with
//! an actual attempt.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const COVERAGE: &str = "/api/v1/analytics/coverage";
const TRENDS: &str = "/api/v1/analytics/coverage/trends";
const IP_AUTH: &str = "198.51.100.240";
const IP_EMPTY: &str = "198.51.100.241";
const IP_MIXED: &str = "198.51.100.242";
const IP_FRESHNESS: &str = "198.51.100.243";
const IP_FILTERS: &str = "198.51.100.244";
const IP_VALIDATION: &str = "198.51.100.245";
const IP_TRENDS_EMPTY: &str = "198.51.100.246";
const IP_TRENDS_DATA: &str = "198.51.100.247";
const IP_TRENDS_AUTH: &str = "198.51.100.248";
const IP_TRENDS_GAPS: &str = "198.51.100.249";
const IP_UNKNOWN_TERYT: &str = "198.51.100.190";

const REGION_CODES: [&str; 16] = [
    "02", "04", "06", "08", "10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30", "32",
];

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, jar: &CookieJar, ip: &str) -> Value {
    get_json_uri(app, COVERAGE, jar, ip).await
}

async fn get_json_uri(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn without_generated_at(body: &Value) -> Value {
    let mut value = body.clone();
    if let Some(object) = value.as_object_mut() {
        object.remove("generated_at");
    }
    value
}

fn assert_no_raw(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize coverage");

    assert!(!serialized.contains("\"raw\""), "raw is not an API field");
    assert!(
        !serialized.contains("RAW_SECRET_ANALYTICS"),
        "raw data must never reach the coverage response"
    );
}

fn region<'a>(body: &'a Value, code: Option<&str>) -> &'a Value {
    body["by_region"]
        .as_array()
        .expect("by_region")
        .iter()
        .find(|row| {
            if let Some(code) = code {
                row["teryt_code"] == code
            } else {
                row["teryt_code"].is_null()
            }
        })
        .unwrap_or_else(|| panic!("missing region {code:?}: {body}"))
}

fn band<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["by_band"]
        .as_array()
        .expect("by_band")
        .iter()
        .find(|row| row["band"] == name)
        .unwrap_or_else(|| panic!("missing band {name}: {body}"))
}

fn freshness<'a>(body: &'a Value, source: &str) -> Option<&'a Value> {
    body["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .find(|row| row["source"] == source)
}

fn operator<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["by_operator"]
        .as_array()
        .expect("by_operator")
        .iter()
        .find(|row| row["operator"] == name)
        .unwrap_or_else(|| panic!("missing operator {name}: {body}"))
}

fn source_row<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .find(|row| row["source"] == name)
        .unwrap_or_else(|| panic!("missing source {name}: {body}"))
}

fn freshness_len(body: &Value) -> usize {
    body["freshness"].as_array().expect("freshness").len()
}

fn assert_band(row: &Value, stations: i64, channels: i64) {
    assert_eq!(row["stations"], stations, "{row}");
    assert_eq!(row["channels"], channels, "{row}");
}

fn assert_bands(body: &Value, counts: [(i64, i64); 5]) {
    for (name, (stations, channels)) in ["HF", "VHF", "UHF", "SHF", "EHF"].into_iter().zip(counts) {
        assert_band(band(body, name), stations, channels);
    }
}

fn assert_totals(
    body: &Value,
    stations: i64,
    geolocated: i64,
    channels: i64,
    operators: i64,
    sources: i64,
) {
    assert_eq!(body["totals"]["stations"], stations, "{body}");
    assert_eq!(body["totals"]["geolocated"], geolocated, "{body}");
    assert_eq!(body["totals"]["channels"], channels, "{body}");
    assert_eq!(body["totals"]["operators"], operators, "{body}");
    assert_eq!(body["totals"]["sources"], sources, "{body}");
}

fn assert_quality(
    body: &Value,
    missing_location: i64,
    missing_operator: i64,
    unknown_quality: i64,
) {
    assert_eq!(
        body["quality"]["missing_location"], missing_location,
        "{body}"
    );
    assert_eq!(
        body["quality"]["missing_operator"], missing_operator,
        "{body}"
    );
    assert_eq!(
        body["quality"]["unknown_quality"], unknown_quality,
        "{body}"
    );
}

fn assert_regions_empty_except(body: &Value, expected: &[(&str, i64, i64)]) {
    for code in REGION_CODES {
        let row = region(body, Some(code));
        let (expected_stations, expected_geolocated) = expected
            .iter()
            .find(|(expected_code, _, _)| *expected_code == code)
            .map(|(_, stations, geolocated)| (*stations, *geolocated))
            .unwrap_or((0, 0));
        assert_eq!(row["stations"], expected_stations, "{code}: {body}");
        assert_eq!(row["geolocated"], expected_geolocated, "{code}: {body}");
    }
    let unassigned = expected
        .iter()
        .find(|(code, _, _)| *code == "none")
        .map(|(_, stations, geolocated)| (*stations, *geolocated))
        .unwrap_or((0, 0));
    let row = region(body, None);
    assert_eq!(row["stations"], unassigned.0, "unassigned: {body}");
    assert_eq!(row["geolocated"], unassigned.1, "unassigned: {body}");
}

async fn insert_history_station(
    pool: &PgPool,
    station_id: Uuid,
    snapshot_date: &str,
    status: &str,
    location: Option<(f64, f64)>,
) {
    sqlx::query(
        "INSERT INTO station_state_history
             (station_id, snapshot_date, business_key, source_type,
              station_kind, location, status)
         VALUES (
             $1, $2::date, $3, 'RRL', 'FB',
             CASE WHEN $4::float8 IS NULL THEN NULL
                  ELSE ST_SetSRID(ST_MakePoint($5::float8, $4::float8), 4326)::geography
             END,
             $6::station_status
         )",
    )
    .bind(station_id)
    .bind(snapshot_date)
    .bind(format!("{snapshot_date}-{station_id}"))
    .bind(location.map(|(_, lat)| lat))
    .bind(location.map(|(lon, _)| lon))
    .bind(status)
    .execute(pool)
    .await
    .expect("station history");
}

async fn insert_history_channel(
    pool: &PgPool,
    station_id: Uuid,
    snapshot_date: &str,
    channel_key: &str,
    status: &str,
) {
    sqlx::query(
        "INSERT INTO station_channel_state_history
             (station_id, snapshot_date, channel_key, freq_tx_hz, status)
         VALUES ($1, $2::date, $3, 100_000_000, $4::station_status)",
    )
    .bind(station_id)
    .bind(snapshot_date)
    .bind(format!("{snapshot_date}-{channel_key}"))
    .bind(status)
    .execute(pool)
    .await
    .expect("channel history");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);

    let response = get(&app, COVERAGE, &CookieJar::default(), IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_dataset_returns_zero_totals_and_all_seventeen_regions(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_EMPTY,
        "analytics-empty-admin",
        "analytics empty password",
    )
    .await;

    let body = get_json(&app, &jar, IP_EMPTY).await;
    assert_no_raw(&body);

    assert_eq!(body["totals"]["stations"], 0);
    assert_eq!(body["totals"]["geolocated"], 0);
    assert_eq!(body["totals"]["channels"], 0);
    assert_eq!(body["totals"]["operators"], 0);
    assert_eq!(body["totals"]["sources"], 0);
    assert_eq!(body["by_source"].as_array().expect("by_source").len(), 0);
    assert_eq!(
        body["by_operator"].as_array().expect("by_operator").len(),
        0
    );

    let bands = body["by_band"].as_array().expect("by_band");
    assert_eq!(bands.len(), 5);
    assert_eq!(
        bands
            .iter()
            .map(|row| row["band"].as_str().expect("band"))
            .collect::<Vec<_>>(),
        ["HF", "VHF", "UHF", "SHF", "EHF"]
    );
    for row in bands {
        assert_band(row, 0, 0);
    }

    let regions = body["by_region"].as_array().expect("by_region");
    assert_eq!(regions.len(), 17, "16 voivodeships plus unassigned");
    for (index, code) in REGION_CODES.iter().enumerate() {
        assert_eq!(regions[index]["teryt_code"], *code);
        assert_eq!(regions[index]["stations"], 0);
        assert_eq!(regions[index]["geolocated"], 0);
    }
    assert!(regions[16]["teryt_code"].is_null());
    assert_eq!(regions[16]["name"], "Nieprzypisane");

    // Seeded freshness rows have a NULL last_attempt_at: an actual worker
    // writer is required, so nothing is reported for an empty dataset.
    assert_eq!(body["freshness"].as_array().expect("freshness").len(), 0);
    assert_eq!(body["quality"]["stale_sources"], 0);
}

async fn insert_operator(pool: &PgPool, name: &str) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name) VALUES ($1, lower($1)) RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("operator")
}

#[allow(clippy::too_many_arguments)]
async fn insert_station(
    pool: &PgPool,
    id: Uuid,
    business_key: &str,
    source_type: &str,
    operator_id: Option<i32>,
    teryt_code: Option<&str>,
    location: Option<(f64, f64)>,
    status: &str,
    data_quality: &str,
) {
    sqlx::query(
        "INSERT INTO stations
             (id, business_key, source_type, operator_id, station_name, station_kind,
              teryt_code, location, status, data_quality, row_hash)
         VALUES ($1, $2, $3, $4, $5, 'FB', $6,
                 CASE WHEN $7::float8 IS NULL THEN NULL
                      ELSE ST_SetSRID(ST_MakePoint($8::float8, $7::float8), 4326)::geography
                 END,
                 $9::station_status, $10::data_quality, $11)",
    )
    .bind(id)
    .bind(business_key)
    .bind(source_type)
    .bind(operator_id)
    .bind(format!("Station {business_key}"))
    .bind(teryt_code)
    .bind(location.map(|(_, lat)| lat))
    .bind(location.map(|(lon, _)| lon))
    .bind(status)
    .bind(data_quality)
    .bind(format!("hash-{business_key}"))
    .execute(pool)
    .await
    .expect("station");
}

async fn insert_channel(
    pool: &PgPool,
    station_id: Uuid,
    channel_key: &str,
    freq_tx_hz: i64,
    status: &str,
) {
    sqlx::query(
        "INSERT INTO station_channels
             (station_id, channel_key, freq_tx_hz, status, row_hash)
         VALUES ($1, $2, $3, $4::station_status, $5)",
    )
    .bind(station_id)
    .bind(channel_key)
    .bind(freq_tx_hz)
    .bind(status)
    .bind(format!("hash-{channel_key}"))
    .execute(pool)
    .await
    .expect("channel");
}

async fn seed_mixed_coverage(pool: &PgPool) {
    let station_a = Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("uuid");
    let station_b = Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").expect("uuid");
    let station_c = Uuid::parse_str("cccccccc-cccc-4ccc-8ccc-cccccccccccc").expect("uuid");
    let station_d = Uuid::parse_str("dddddddd-dddd-4ddd-8ddd-dddddddddddd").expect("uuid");
    let expired = Uuid::parse_str("eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee").expect("uuid");

    let operator_a = insert_operator(pool, "Operator A").await;
    let operator_b = insert_operator(pool, "Operator B").await;
    let operator_c = insert_operator(pool, "Operator C").await;

    insert_station(
        pool,
        station_a,
        "a",
        "RRL",
        Some(operator_a),
        Some("146501"),
        Some((21.0, 52.2)),
        "ACTIVE",
        "HIGH",
    )
    .await;
    insert_station(
        pool,
        station_b,
        "b",
        "RRL",
        Some(operator_a),
        Some("146501"),
        None,
        "ACTIVE",
        "UNKNOWN",
    )
    .await;
    insert_station(
        pool,
        station_c,
        "c",
        "SIIS",
        Some(operator_b),
        Some("022101"),
        Some((17.0, 51.1)),
        "ACTIVE",
        "MEDIUM",
    )
    .await;
    insert_station(
        pool,
        station_d,
        "d",
        "RRL",
        None,
        None,
        Some((19.0, 50.0)),
        "ACTIVE",
        "HIGH",
    )
    .await;
    insert_station(
        pool,
        expired,
        "expired",
        "RRL",
        Some(operator_c),
        Some("146501"),
        Some((21.0, 52.0)),
        "EXPIRED",
        "HIGH",
    )
    .await;

    // Boundaries belong to the upper band: 30 MHz -> VHF, 300 MHz -> UHF,
    // 3 GHz -> SHF, 30 GHz -> EHF. 29.999999 MHz stays in HF.
    insert_channel(pool, station_a, "hf", 29_999_999, "ACTIVE").await;
    insert_channel(pool, station_a, "vhf", 30_000_000, "ACTIVE").await;
    insert_channel(pool, station_a, "uhf", 300_000_000, "ACTIVE").await;
    insert_channel(pool, station_a, "shf", 3_000_000_000, "ACTIVE").await;
    insert_channel(pool, station_a, "ehf", 30_000_000_000, "ACTIVE").await;
    insert_channel(pool, station_a, "expired-channel", 100_000_000, "EXPIRED").await;
    insert_channel(pool, station_b, "vhf-b", 100_000_000, "ACTIVE").await;
    insert_channel(pool, station_c, "vhf-c", 30_000_000, "ACTIVE").await;
    // Active channel under an EXPIRED station must be excluded everywhere.
    insert_channel(pool, expired, "expired-station", 100_000_000, "ACTIVE").await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn mixed_fixtures_produce_exact_band_operator_region_and_source_counts(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MIXED,
        "analytics-mixed-admin",
        "analytics mixed password",
    )
    .await;
    seed_mixed_coverage(&state.db).await;

    let body = get_json(&app, &jar, IP_MIXED).await;
    assert_no_raw(&body);

    assert_eq!(body["totals"]["stations"], 4);
    assert_eq!(body["totals"]["geolocated"], 3);
    assert_eq!(body["totals"]["channels"], 7);
    assert_eq!(body["totals"]["operators"], 2);
    assert_eq!(body["totals"]["sources"], 2);

    let sources = body["by_source"].as_array().expect("by_source");
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0]["source"], "RRL");
    assert_eq!(sources[0]["stations"], 3);
    assert_eq!(sources[0]["geolocated"], 2);
    assert_eq!(sources[0]["channels"], 6);
    assert_eq!(sources[1]["source"], "SIIS");
    assert_eq!(sources[1]["stations"], 1);
    assert_eq!(sources[1]["geolocated"], 1);
    assert_eq!(sources[1]["channels"], 1);

    assert_band(band(&body, "HF"), 1, 1);
    assert_band(band(&body, "VHF"), 3, 3);
    assert_band(band(&body, "UHF"), 1, 1);
    assert_band(band(&body, "SHF"), 1, 1);
    assert_band(band(&body, "EHF"), 1, 1);

    let operators = body["by_operator"].as_array().expect("by_operator");
    assert_eq!(operators.len(), 3);
    assert_eq!(operators[0]["operator"], "Operator A");
    assert_eq!(operators[0]["stations"], 2);
    assert_eq!(operators[0]["channels"], 6);
    assert_eq!(operators[1]["operator"], "Nieprzypisane");
    assert_eq!(operators[1]["stations"], 1);
    assert_eq!(operators[1]["channels"], 0);
    assert_eq!(operators[2]["operator"], "Operator B");
    assert_eq!(operators[2]["stations"], 1);
    assert_eq!(operators[2]["channels"], 1);
    assert_eq!(operator(&body, "Nieprzypisane")["stations"], 1);
    assert_eq!(operator(&body, "Nieprzypisane")["channels"], 0);
    assert!(
        operators.iter().all(|row| row["operator"] != "Operator C"),
        "an operator with no active station is not counted: {body}"
    );

    let regions = body["by_region"].as_array().expect("by_region");
    assert_eq!(regions.len(), 17);
    assert_eq!(regions[0]["teryt_code"], "02");
    let mazowieckie = region(&body, Some("14"));
    assert_eq!(mazowieckie["name"], "mazowieckie");
    assert_eq!(mazowieckie["stations"], 2);
    assert_eq!(mazowieckie["geolocated"], 1);
    let dolnoslaskie = region(&body, Some("02"));
    assert_eq!(dolnoslaskie["name"], "dolnośląskie");
    assert_eq!(dolnoslaskie["stations"], 1);
    assert_eq!(dolnoslaskie["geolocated"], 1);
    for code in REGION_CODES {
        if code == "02" || code == "14" {
            continue;
        }
        assert_eq!(region(&body, Some(code))["stations"], 0, "{code}");
    }
    let unassigned = region(&body, None);
    assert_eq!(unassigned["name"], "Nieprzypisane");
    assert_eq!(unassigned["stations"], 1);
    assert_eq!(unassigned["geolocated"], 1);
    assert!(regions.last().expect("last")["teryt_code"].is_null());

    assert_eq!(body["quality"]["missing_location"], 1);
    assert_eq!(body["quality"]["missing_operator"], 1);
    assert_eq!(body["quality"]["unknown_quality"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn freshness_requires_an_approved_enabled_attempt_and_falls_back_to_thirty_days(
    pool: PgPool,
) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FRESHNESS,
        "analytics-freshness-admin",
        "analytics freshness password",
    )
    .await;

    // A core UKE source keeps its seeded freshness row but never attempts in
    // the test; it must stay out of the worker-freshness view.
    // OPENCELLID is an enabled/approved worker source with a fresh attempt.
    sqlx::query(
        "UPDATE source_freshness
         SET last_attempt_at = now(), last_success_at = now(), stale_after_secs = NULL
         WHERE source_key = 'OPENCELLID'",
    )
    .execute(&state.db)
    .await
    .expect("fresh OPENCELLID");

    // OSM has an attempt and an old success. Both thresholds are NULL, so the
    // 30-day fallback makes it stale.
    sqlx::query(
        "UPDATE source_freshness
         SET last_attempt_at = now(), last_success_at = now() - interval '31 days',
             stale_after_secs = NULL
         WHERE source_key = 'OSM'",
    )
    .execute(&state.db)
    .await
    .expect("old OSM");
    sqlx::query("UPDATE source_catalog SET stale_after_secs = NULL WHERE key = 'OSM'")
        .execute(&state.db)
        .await
        .expect("OSM fallback threshold");

    // OpenAIP is disabled/pending; an attempt must not make it visible.
    sqlx::query(
        "UPDATE source_freshness
         SET last_attempt_at = now(), last_success_at = now()
         WHERE source_key = 'OPENAIP'",
    )
    .execute(&state.db)
    .await
    .expect("pending OPENAIP attempt");

    let body = get_json(&app, &jar, IP_FRESHNESS).await;
    assert_no_raw(&body);

    let freshness_rows = body["freshness"].as_array().expect("freshness");
    assert_eq!(freshness_rows.len(), 2, "{body}");
    let cell = freshness(&body, "OPENCELLID").expect("OPENCELLID freshness");
    assert_eq!(cell["data_freshness"], "DAILY");
    assert_eq!(cell["stale"], false);
    let osm = freshness(&body, "OSM").expect("OSM freshness");
    assert_eq!(osm["stale"], true);
    assert!(
        freshness(&body, "UKE_DAB").is_none(),
        "a seeded core source without a worker attempt is excluded"
    );
    assert!(
        freshness(&body, "OPENAIP").is_none(),
        "a pending/disabled source is never exposed"
    );
    assert_eq!(body["quality"]["stale_sources"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_filters_narrow_every_aggregate_and_keep_freshness_global(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTERS,
        "analytics-filters-admin",
        "analytics filters password",
    )
    .await;
    seed_mixed_coverage(&state.db).await;

    sqlx::query(
        "UPDATE source_freshness
         SET last_attempt_at = now(), last_success_at = now(), stale_after_secs = NULL
         WHERE source_key = 'OPENCELLID'",
    )
    .execute(&state.db)
    .await
    .expect("fresh OPENCELLID");

    // Unfiltered response remains the legacy snapshot and blank parameters are
    // treated exactly like absent parameters (only generated_at differs).
    let baseline = get_json(&app, &jar, IP_FILTERS).await;
    assert_no_raw(&baseline);
    assert_totals(&baseline, 4, 3, 7, 2, 2);
    assert_eq!(freshness_len(&baseline), 1);
    assert_eq!(baseline["quality"]["stale_sources"], 0);
    assert_quality(&baseline, 1, 1, 1);
    assert_bands(&baseline, [(1, 1), (3, 3), (1, 1), (1, 1), (1, 1)]);
    assert_regions_empty_except(&baseline, &[("02", 1, 1), ("14", 2, 1), ("none", 1, 1)]);

    let blanks = get_json_uri(
        &app,
        &format!("{COVERAGE}?band=&region=&operator=&source="),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(
        without_generated_at(&blanks),
        without_generated_at(&baseline),
        "blank coverage parameters must not change the response"
    );

    let check_global_freshness = |body: &Value| {
        assert_eq!(freshness_len(body), 1, "{body}");
        let cell = freshness(body, "OPENCELLID").expect("freshness stays global");
        assert_eq!(cell["stale"], false);
        assert_eq!(body["quality"]["stale_sources"], 0, "{body}");
    };

    // band restricts channels to the band and stations to those with at least
    // one active channel in it (stations B/C/D have no HF channel).
    let hf = get_json_uri(&app, &format!("{COVERAGE}?band=HF"), &jar, IP_FILTERS).await;
    assert_no_raw(&hf);
    assert_totals(&hf, 1, 1, 1, 1, 1);
    assert_quality(&hf, 0, 0, 0);
    assert_bands(&hf, [(1, 1), (0, 0), (0, 0), (0, 0), (0, 0)]);
    assert_eq!(hf["by_source"].as_array().expect("by_source").len(), 1);
    assert_eq!(source_row(&hf, "RRL")["stations"], 1);
    assert_eq!(source_row(&hf, "RRL")["geolocated"], 1);
    assert_eq!(source_row(&hf, "RRL")["channels"], 1);
    assert_eq!(hf["by_operator"].as_array().expect("by_operator").len(), 1);
    assert_eq!(operator(&hf, "Operator A")["stations"], 1);
    assert_eq!(operator(&hf, "Operator A")["channels"], 1);
    assert_regions_empty_except(&hf, &[("14", 1, 1)]);
    check_global_freshness(&hf);

    let vhf = get_json_uri(&app, &format!("{COVERAGE}?band=VHF"), &jar, IP_FILTERS).await;
    assert_totals(&vhf, 3, 2, 3, 2, 2);
    assert_quality(&vhf, 1, 0, 1);
    assert_bands(&vhf, [(0, 0), (3, 3), (0, 0), (0, 0), (0, 0)]);
    assert_eq!(source_row(&vhf, "RRL")["stations"], 2);
    assert_eq!(source_row(&vhf, "RRL")["geolocated"], 1);
    assert_eq!(source_row(&vhf, "RRL")["channels"], 2);
    assert_eq!(source_row(&vhf, "SIIS")["stations"], 1);
    assert_eq!(source_row(&vhf, "SIIS")["geolocated"], 1);
    assert_eq!(source_row(&vhf, "SIIS")["channels"], 1);
    assert_eq!(vhf["by_operator"].as_array().expect("by_operator").len(), 2);
    assert_eq!(operator(&vhf, "Operator A")["stations"], 2);
    assert_eq!(operator(&vhf, "Operator A")["channels"], 2);
    assert_eq!(operator(&vhf, "Operator B")["stations"], 1);
    assert_eq!(operator(&vhf, "Operator B")["channels"], 1);
    assert_regions_empty_except(&vhf, &[("02", 1, 1), ("14", 2, 1)]);
    check_global_freshness(&vhf);

    // region restricts the station set and rebuckets every aggregate.
    let region14 = get_json_uri(&app, &format!("{COVERAGE}?region=14"), &jar, IP_FILTERS).await;
    assert_totals(&region14, 2, 1, 6, 1, 1);
    assert_quality(&region14, 1, 0, 1);
    assert_bands(&region14, [(1, 1), (2, 2), (1, 1), (1, 1), (1, 1)]);
    assert_eq!(
        region14["by_source"].as_array().expect("by_source").len(),
        1
    );
    assert_eq!(source_row(&region14, "RRL")["stations"], 2);
    assert_eq!(source_row(&region14, "RRL")["geolocated"], 1);
    assert_eq!(source_row(&region14, "RRL")["channels"], 6);
    assert_eq!(
        region14["by_operator"]
            .as_array()
            .expect("by_operator")
            .len(),
        1
    );
    assert_eq!(operator(&region14, "Operator A")["stations"], 2);
    assert_eq!(operator(&region14, "Operator A")["channels"], 6);
    assert_regions_empty_except(&region14, &[("14", 2, 1)]);
    check_global_freshness(&region14);

    // Four-digit TERYT filters match the county prefix of station teryt codes
    // and rebucket the static voivodeship rows from the same filtered set.
    let region1465 = get_json_uri(&app, &format!("{COVERAGE}?region=1465"), &jar, IP_FILTERS).await;
    assert_eq!(
        without_generated_at(&region1465),
        without_generated_at(&region14),
        "the fixture's Warszawa county rows equal the mazowieckie subset"
    );

    let region0221 = get_json_uri(&app, &format!("{COVERAGE}?region=0221"), &jar, IP_FILTERS).await;
    assert_totals(&region0221, 1, 1, 1, 1, 1);
    assert_quality(&region0221, 0, 0, 0);
    assert_bands(&region0221, [(0, 0), (1, 1), (0, 0), (0, 0), (0, 0)]);
    assert_eq!(source_row(&region0221, "SIIS")["stations"], 1);
    assert_eq!(operator(&region0221, "Operator B")["stations"], 1);
    assert_regions_empty_except(&region0221, &[("02", 1, 1)]);
    check_global_freshness(&region0221);

    let region_none =
        get_json_uri(&app, &format!("{COVERAGE}?region=none"), &jar, IP_FILTERS).await;
    assert_totals(&region_none, 1, 1, 0, 0, 1);
    assert_quality(&region_none, 0, 1, 0);
    assert_bands(&region_none, [(0, 0); 5]);
    assert_eq!(source_row(&region_none, "RRL")["stations"], 1);
    assert_eq!(source_row(&region_none, "RRL")["geolocated"], 1);
    assert_eq!(source_row(&region_none, "RRL")["channels"], 0);
    assert_eq!(
        region_none["by_operator"]
            .as_array()
            .expect("by_operator")
            .len(),
        1
    );
    assert_eq!(operator(&region_none, "Nieprzypisane")["stations"], 1);
    assert_eq!(operator(&region_none, "Nieprzypisane")["channels"], 0);
    assert_regions_empty_except(&region_none, &[("none", 1, 1)]);
    check_global_freshness(&region_none);

    let region02 = get_json_uri(&app, &format!("{COVERAGE}?region=02"), &jar, IP_FILTERS).await;
    assert_totals(&region02, 1, 1, 1, 1, 1);
    assert_quality(&region02, 0, 0, 0);
    assert_bands(&region02, [(0, 0), (1, 1), (0, 0), (0, 0), (0, 0)]);
    assert_eq!(source_row(&region02, "SIIS")["stations"], 1);
    assert_eq!(operator(&region02, "Operator B")["stations"], 1);
    assert_regions_empty_except(&region02, &[("02", 1, 1)]);

    // operator matches COALESCE(o.name, 'Nieprzypisane') and none maps to the
    // unassigned operator bucket.
    let operator_a = get_json_uri(
        &app,
        &format!("{COVERAGE}?operator=Operator%20A"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_totals(&operator_a, 2, 1, 6, 1, 1);
    assert_quality(&operator_a, 1, 0, 1);
    assert_bands(&operator_a, [(1, 1), (2, 2), (1, 1), (1, 1), (1, 1)]);
    assert_eq!(
        operator_a["by_operator"]
            .as_array()
            .expect("by_operator")
            .len(),
        1
    );
    assert_eq!(operator(&operator_a, "Operator A")["stations"], 2);
    assert_eq!(operator(&operator_a, "Operator A")["channels"], 6);
    assert_regions_empty_except(&operator_a, &[("14", 2, 1)]);

    let operator_none =
        get_json_uri(&app, &format!("{COVERAGE}?operator=none"), &jar, IP_FILTERS).await;
    assert_eq!(
        without_generated_at(&operator_none),
        without_generated_at(&region_none),
        "operator=none matches the unassigned station"
    );
    assert_eq!(operator(&operator_none, "Nieprzypisane")["stations"], 1);
    assert_eq!(operator(&operator_none, "Nieprzypisane")["channels"], 0);

    let operator_b = get_json_uri(
        &app,
        &format!("{COVERAGE}?operator=Operator%20B"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_totals(&operator_b, 1, 1, 1, 1, 1);
    assert_quality(&operator_b, 0, 0, 0);
    assert_eq!(source_row(&operator_b, "SIIS")["stations"], 1);
    assert_eq!(operator(&operator_b, "Operator B")["stations"], 1);
    assert_eq!(operator(&operator_b, "Operator B")["channels"], 1);
    assert_regions_empty_except(&operator_b, &[("02", 1, 1)]);

    // source restricts stations and returns empty aggregates for unknown but
    // well-formed source types while freshness remains global.
    let siis = get_json_uri(&app, &format!("{COVERAGE}?source=SIIS"), &jar, IP_FILTERS).await;
    assert_eq!(
        without_generated_at(&siis),
        without_generated_at(&operator_b),
        "source=SIIS selects the same SIIS station"
    );
    assert_eq!(siis["by_source"].as_array().expect("by_source").len(), 1);
    assert_eq!(source_row(&siis, "SIIS")["stations"], 1);
    assert_eq!(source_row(&siis, "SIIS")["geolocated"], 1);
    assert_eq!(source_row(&siis, "SIIS")["channels"], 1);

    let rrl = get_json_uri(&app, &format!("{COVERAGE}?source=RRL"), &jar, IP_FILTERS).await;
    assert_totals(&rrl, 3, 2, 6, 1, 1);
    assert_quality(&rrl, 1, 1, 1);
    assert_bands(&rrl, [(1, 1), (2, 2), (1, 1), (1, 1), (1, 1)]);
    assert_eq!(rrl["by_source"].as_array().expect("by_source").len(), 1);
    assert_eq!(source_row(&rrl, "RRL")["stations"], 3);
    assert_eq!(source_row(&rrl, "RRL")["geolocated"], 2);
    assert_eq!(source_row(&rrl, "RRL")["channels"], 6);
    assert_eq!(rrl["by_operator"].as_array().expect("by_operator").len(), 2);
    assert_eq!(operator(&rrl, "Operator A")["stations"], 2);
    assert_eq!(operator(&rrl, "Operator A")["channels"], 6);
    assert_eq!(operator(&rrl, "Nieprzypisane")["stations"], 1);
    assert_eq!(operator(&rrl, "Nieprzypisane")["channels"], 0);
    assert_regions_empty_except(&rrl, &[("14", 2, 1), ("none", 1, 1)]);
    check_global_freshness(&rrl);

    let empty = get_json_uri(&app, &format!("{COVERAGE}?source=UKEFM"), &jar, IP_FILTERS).await;
    assert_totals(&empty, 0, 0, 0, 0, 0);
    assert_quality(&empty, 0, 0, 0);
    assert_bands(&empty, [(0, 0); 5]);
    assert_eq!(empty["by_source"].as_array().expect("by_source").len(), 0);
    assert_eq!(
        empty["by_operator"].as_array().expect("by_operator").len(),
        0
    );
    assert_regions_empty_except(&empty, &[]);
    check_global_freshness(&empty);

    // Combined filters intersect across dimensions and bands.
    let combined = get_json_uri(
        &app,
        &format!("{COVERAGE}?band=VHF&region=14&operator=Operator%20A&source=RRL"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_totals(&combined, 2, 1, 2, 1, 1);
    assert_quality(&combined, 1, 0, 1);
    assert_bands(&combined, [(0, 0), (2, 2), (0, 0), (0, 0), (0, 0)]);
    assert_eq!(
        combined["by_source"].as_array().expect("by_source").len(),
        1
    );
    assert_eq!(source_row(&combined, "RRL")["stations"], 2);
    assert_eq!(source_row(&combined, "RRL")["channels"], 2);
    assert_eq!(operator(&combined, "Operator A")["stations"], 2);
    assert_eq!(operator(&combined, "Operator A")["channels"], 2);
    assert_regions_empty_except(&combined, &[("14", 2, 1)]);
    check_global_freshness(&combined);

    let cross_empty = get_json_uri(
        &app,
        &format!("{COVERAGE}?region=02&operator=Operator%20A"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_totals(&cross_empty, 0, 0, 0, 0, 0);
    assert_bands(&cross_empty, [(0, 0); 5]);
    assert_regions_empty_except(&cross_empty, &[]);
    check_global_freshness(&cross_empty);

    let uhf_operator_a = get_json_uri(
        &app,
        &format!("{COVERAGE}?band=UHF&operator=Operator%20A"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_totals(&uhf_operator_a, 1, 1, 1, 1, 1);
    assert_quality(&uhf_operator_a, 0, 0, 0);
    assert_bands(&uhf_operator_a, [(0, 0), (0, 0), (1, 1), (0, 0), (0, 0)]);
    assert_eq!(source_row(&uhf_operator_a, "RRL")["stations"], 1);
    assert_eq!(source_row(&uhf_operator_a, "RRL")["channels"], 1);
    assert_eq!(operator(&uhf_operator_a, "Operator A")["stations"], 1);
    assert_eq!(operator(&uhf_operator_a, "Operator A")["channels"], 1);
    assert_regions_empty_except(&uhf_operator_a, &[("14", 1, 1)]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn analytics_validation_rejects_malformed_filters_months_and_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "analytics-validation-admin",
        "analytics validation password",
    )
    .await;

    let valid_uri = format!("{COVERAGE}?source={}", "x".repeat(30));
    let response = get(&app, &valid_uri, &jar, IP_VALIDATION).await;
    assert_eq!(response.status(), StatusCode::OK, "{valid_uri}");
    assert_eq!(
        response
            .headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store"),
        "analytics JSON is never cacheable"
    );
    assert!(
        response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/json")),
        "analytics responses are JSON"
    );

    let too_long_source = format!("{COVERAGE}?source={}", "x".repeat(31));
    let invalid_coverage = [
        format!("{COVERAGE}?band=MF"),
        format!("{COVERAGE}?band=HFX"),
        format!("{COVERAGE}?band=HF&region=1"),
        format!("{COVERAGE}?region=1"),
        format!("{COVERAGE}?region=146"),
        format!("{COVERAGE}?region=12345"),
        format!("{COVERAGE}?region=146501"),
        format!("{COVERAGE}?region=NONE"),
        format!("{COVERAGE}?region=14a"),
        format!("{COVERAGE}?operator={}", "x".repeat(256)),
        too_long_source,
        format!("{COVERAGE}?as_of=2026-01-01"),
        format!("{COVERAGE}?as_of="),
    ];
    for uri in invalid_coverage {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    for uri in [
        format!("{COVERAGE}?band="),
        format!("{COVERAGE}?band=+"),
        format!("{COVERAGE}?region="),
        format!("{COVERAGE}?region=1465"),
        format!("{COVERAGE}?operator="),
        format!("{COVERAGE}?source="),
        format!("{COVERAGE}?source=%20%20%20"),
        format!("{COVERAGE}?band=vhf"),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
    }

    for uri in [
        format!("{TRENDS}?months=0"),
        format!("{TRENDS}?months=25"),
        format!("{TRENDS}?months=-1"),
        format!("{TRENDS}?months=abc"),
        format!("{TRENDS}?months=1.5"),
        format!("{TRENDS}?as_of=2026-01-01"),
        format!("{TRENDS}?as_of="),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    for uri in [
        TRENDS.to_string(),
        format!("{TRENDS}?months="),
        format!("{TRENDS}?months=1"),
        format!("{TRENDS}?months=24"),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "{uri}"
        );
        let body = body_json(response).await;
        assert_eq!(body["points"], serde_json::json!([]), "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn trends_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);

    let response = get(&app, TRENDS, &CookieJar::default(), IP_TRENDS_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_history_returns_empty_trend_points(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_TRENDS_EMPTY,
        "analytics-trends-empty-admin",
        "analytics trends empty password",
    )
    .await;

    let body = get_json_uri(&app, TRENDS, &jar, IP_TRENDS_EMPTY).await;
    assert_no_raw(&body);
    assert!(
        body["generated_at"].as_str().is_some(),
        "trends response carries generated_at: {body}"
    );
    assert_eq!(body["points"], serde_json::json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn trends_select_latest_snapshot_per_month_and_respect_month_limit(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_TRENDS_DATA,
        "analytics-trends-data-admin",
        "analytics trends data password",
    )
    .await;

    let s1 = Uuid::parse_str("11111111-1111-4111-8111-111111111111").expect("uuid");
    let s2 = Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("uuid");
    let s3 = Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("uuid");
    let s4 = Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("uuid");
    let old = Uuid::parse_str("55555555-5555-4555-8555-555555555555").expect("uuid");

    // January has two snapshot dates; only the latest (2026-01-20) counts.
    insert_history_station(&state.db, old, "2026-01-10", "ACTIVE", Some((21.0, 52.2))).await;
    insert_history_channel(&state.db, old, "2026-01-10", "old", "ACTIVE").await;

    insert_history_station(&state.db, s1, "2026-01-20", "ACTIVE", Some((21.0, 52.2))).await;
    insert_history_station(&state.db, s2, "2026-01-20", "ACTIVE", None).await;
    insert_history_station(&state.db, s3, "2026-01-20", "EXPIRED", Some((19.0, 50.0))).await;
    insert_history_channel(&state.db, s1, "2026-01-20", "c1", "ACTIVE").await;
    insert_history_channel(&state.db, s2, "2026-01-20", "c2", "ACTIVE").await;
    insert_history_channel(&state.db, s1, "2026-01-20", "c3", "EXPIRED").await;
    insert_history_channel(&state.db, s3, "2026-01-20", "c4", "ACTIVE").await;

    // February snapshot.
    insert_history_station(&state.db, s1, "2026-02-05", "ACTIVE", Some((21.0, 52.2))).await;
    insert_history_station(&state.db, s2, "2026-02-05", "ACTIVE", Some((17.0, 51.1))).await;
    insert_history_station(&state.db, s3, "2026-02-05", "ACTIVE", None).await;
    insert_history_station(&state.db, s4, "2026-02-05", "ACTIVE", Some((23.0, 54.0))).await;
    insert_history_channel(&state.db, s1, "2026-02-05", "c1", "ACTIVE").await;
    insert_history_channel(&state.db, s2, "2026-02-05", "c2", "ACTIVE").await;
    insert_history_channel(&state.db, s3, "2026-02-05", "c3", "ACTIVE").await;
    insert_history_channel(&state.db, s4, "2026-02-05", "c4", "ACTIVE").await;
    insert_history_channel(&state.db, s1, "2026-02-05", "c5", "EXPIRED").await;

    // March snapshot.
    insert_history_station(&state.db, s1, "2026-03-12", "ACTIVE", Some((21.0, 52.2))).await;
    insert_history_channel(&state.db, s1, "2026-03-12", "c1", "ACTIVE").await;
    insert_history_channel(&state.db, s3, "2026-03-12", "orphan", "ACTIVE").await;

    let all = get_json_uri(&app, TRENDS, &jar, IP_TRENDS_DATA).await;
    assert_no_raw(&all);
    let points = all["points"].as_array().expect("points");
    assert_eq!(points.len(), 3, "{all}");
    assert_eq!(points[0]["month"], "2026-01");
    assert_eq!(points[0]["snapshot_date"], "2026-01-20");
    assert_eq!(points[0]["stations"], 2);
    assert_eq!(points[0]["geolocated"], 1);
    assert_eq!(points[0]["channels"], 2);
    assert_eq!(points[1]["month"], "2026-02");
    assert_eq!(points[1]["snapshot_date"], "2026-02-05");
    assert_eq!(points[1]["stations"], 4);
    assert_eq!(points[1]["geolocated"], 3);
    assert_eq!(points[1]["channels"], 4);
    assert_eq!(points[2]["month"], "2026-03");
    assert_eq!(points[2]["snapshot_date"], "2026-03-12");
    assert_eq!(points[2]["stations"], 1);
    assert_eq!(points[2]["geolocated"], 1);
    assert_eq!(points[2]["channels"], 1);

    let two = get_json_uri(&app, &format!("{TRENDS}?months=2"), &jar, IP_TRENDS_DATA).await;
    let two_points = two["points"].as_array().expect("points");
    assert_eq!(two_points.len(), 2, "{two}");
    assert_eq!(two_points[0]["month"], "2026-02");
    assert_eq!(two_points[1]["month"], "2026-03");

    let one = get_json_uri(&app, &format!("{TRENDS}?months=1"), &jar, IP_TRENDS_DATA).await;
    let one_points = one["points"].as_array().expect("points");
    assert_eq!(one_points.len(), 1, "{one}");
    assert_eq!(one_points[0]["month"], "2026-03");
    assert_eq!(one_points[0]["stations"], 1);

    let max = get_json_uri(&app, &format!("{TRENDS}?months=24"), &jar, IP_TRENDS_DATA).await;
    assert_eq!(max["points"].as_array().expect("points").len(), 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn trends_omit_month_gaps_and_cap_the_latest_months_with_history(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_TRENDS_GAPS,
        "analytics-trends-gaps-admin",
        "analytics trends gaps password",
    )
    .await;

    let s1 = Uuid::parse_str("66666666-6666-4666-8666-666666666666").expect("uuid");
    let s2 = Uuid::parse_str("77777777-7777-4777-8777-777777777777").expect("uuid");

    // November 2025: one active geolocated station and one active channel.
    insert_history_station(&state.db, s1, "2025-11-03", "ACTIVE", Some((21.0, 52.2))).await;
    insert_history_channel(&state.db, s1, "2025-11-03", "c1", "ACTIVE").await;

    // Gap of several months; February 2026 has one active station, no channels.
    insert_history_station(&state.db, s1, "2026-02-17", "ACTIVE", Some((21.0, 52.2))).await;

    // May 2026 has only an EXPIRED station, so the month is present but its
    // counts are zero (it must still be returned as a point, not skipped).
    insert_history_station(&state.db, s2, "2026-05-09", "EXPIRED", None).await;

    let two = get_json_uri(&app, &format!("{TRENDS}?months=2"), &jar, IP_TRENDS_GAPS).await;
    assert_no_raw(&two);
    let two_points = two["points"].as_array().expect("points");
    assert_eq!(two_points.len(), 2, "{two}");
    assert_eq!(two_points[0]["month"], "2026-02");
    assert_eq!(two_points[0]["snapshot_date"], "2026-02-17");
    assert_eq!(two_points[0]["stations"], 1);
    assert_eq!(two_points[0]["geolocated"], 1);
    assert_eq!(two_points[0]["channels"], 0);
    assert_eq!(two_points[1]["month"], "2026-05");
    assert_eq!(two_points[1]["snapshot_date"], "2026-05-09");
    assert_eq!(two_points[1]["stations"], 0);
    assert_eq!(two_points[1]["geolocated"], 0);
    assert_eq!(two_points[1]["channels"], 0);

    let one = get_json_uri(&app, &format!("{TRENDS}?months=1"), &jar, IP_TRENDS_GAPS).await;
    let one_points = one["points"].as_array().expect("points");
    assert_eq!(one_points.len(), 1, "{one}");
    assert_eq!(one_points[0]["month"], "2026-05");
    assert_eq!(one_points[0]["stations"], 0);

    let three = get_json_uri(&app, &format!("{TRENDS}?months=3"), &jar, IP_TRENDS_GAPS).await;
    let three_points = three["points"].as_array().expect("points");
    assert_eq!(three_points.len(), 3, "{three}");
    assert_eq!(three_points[0]["month"], "2025-11");
    assert_eq!(three_points[0]["snapshot_date"], "2025-11-03");
    assert_eq!(three_points[0]["stations"], 1);
    assert_eq!(three_points[0]["geolocated"], 1);
    assert_eq!(three_points[0]["channels"], 1);
    assert_eq!(three_points[1]["month"], "2026-02");
    assert_eq!(three_points[2]["month"], "2026-05");

    let capped = get_json_uri(&app, &format!("{TRENDS}?months=24"), &jar, IP_TRENDS_GAPS).await;
    assert_eq!(capped["points"].as_array().expect("points").len(), 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn region_none_and_unknown_teryt_codes_stay_in_the_unassigned_bucket(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_UNKNOWN_TERYT,
        "analytics-unknown-teryt-admin",
        "analytics unknown teryt password",
    )
    .await;

    let unknown = Uuid::parse_str("99999999-9999-4999-8999-999999999999").expect("uuid");
    let missing = Uuid::parse_str("88888888-8888-4888-8888-888888888888").expect("uuid");
    let known = Uuid::parse_str("77777777-7777-4777-8777-777777777777").expect("uuid");
    insert_station(
        &state.db,
        unknown,
        "unknown-teryt",
        "RRL",
        None,
        Some("9999999"),
        Some((21.0, 52.0)),
        "ACTIVE",
        "HIGH",
    )
    .await;
    insert_station(
        &state.db,
        missing,
        "missing-teryt",
        "RRL",
        None,
        None,
        Some((21.0, 52.0)),
        "ACTIVE",
        "HIGH",
    )
    .await;
    insert_station(
        &state.db,
        known,
        "known-teryt",
        "RRL",
        None,
        Some("146501"),
        Some((21.0, 52.0)),
        "ACTIVE",
        "HIGH",
    )
    .await;

    let all = get_json(&app, &jar, IP_UNKNOWN_TERYT).await;
    assert_regions_empty_except(&all, &[("14", 1, 1), ("none", 2, 2)]);

    let none = get_json_uri(
        &app,
        &format!("{COVERAGE}?region=none"),
        &jar,
        IP_UNKNOWN_TERYT,
    )
    .await;
    assert_totals(&none, 2, 2, 0, 0, 1);
    assert_regions_empty_except(&none, &[("none", 2, 2)]);

    // An unknown two-digit TERYT prefix remains accepted as a literal prefix
    // filter and its region row still folds into "Nieprzypisane".
    let unknown_prefix = get_json_uri(
        &app,
        &format!("{COVERAGE}?region=99"),
        &jar,
        IP_UNKNOWN_TERYT,
    )
    .await;
    assert_totals(&unknown_prefix, 1, 1, 0, 0, 1);
    assert_regions_empty_except(&unknown_prefix, &[("none", 1, 1)]);
}
