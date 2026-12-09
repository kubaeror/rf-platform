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
const IP_AUTH: &str = "198.51.100.240";
const IP_EMPTY: &str = "198.51.100.241";
const IP_MIXED: &str = "198.51.100.242";
const IP_FRESHNESS: &str = "198.51.100.243";

const REGION_CODES: [&str; 16] = [
    "02", "04", "06", "08", "10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30", "32",
];

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, COVERAGE, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK);
    body_json(response).await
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

fn assert_band(row: &Value, stations: i64, channels: i64) {
    assert_eq!(row["stations"], stations, "{row}");
    assert_eq!(row["channels"], channels, "{row}");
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

    let station_a = Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("uuid");
    let station_b = Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").expect("uuid");
    let station_c = Uuid::parse_str("cccccccc-cccc-4ccc-8ccc-cccccccccccc").expect("uuid");
    let station_d = Uuid::parse_str("dddddddd-dddd-4ddd-8ddd-dddddddddddd").expect("uuid");
    let expired = Uuid::parse_str("eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee").expect("uuid");

    let operator_a = insert_operator(&state.db, "Operator A").await;
    let operator_b = insert_operator(&state.db, "Operator B").await;
    let operator_c = insert_operator(&state.db, "Operator C").await;

    insert_station(
        &state.db,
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
        &state.db,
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
        &state.db,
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
        &state.db,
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
        &state.db,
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
    insert_channel(&state.db, station_a, "hf", 29_999_999, "ACTIVE").await;
    insert_channel(&state.db, station_a, "vhf", 30_000_000, "ACTIVE").await;
    insert_channel(&state.db, station_a, "uhf", 300_000_000, "ACTIVE").await;
    insert_channel(&state.db, station_a, "shf", 3_000_000_000, "ACTIVE").await;
    insert_channel(&state.db, station_a, "ehf", 30_000_000_000, "ACTIVE").await;
    insert_channel(
        &state.db,
        station_a,
        "expired-channel",
        100_000_000,
        "EXPIRED",
    )
    .await;
    insert_channel(&state.db, station_b, "vhf-b", 100_000_000, "ACTIVE").await;
    insert_channel(&state.db, station_c, "vhf-c", 30_000_000, "ACTIVE").await;
    // Active channel under an EXPIRED station must be excluded everywhere.
    insert_channel(&state.db, expired, "expired-station", 100_000_000, "ACTIVE").await;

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
