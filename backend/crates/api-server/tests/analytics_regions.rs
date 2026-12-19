//! Wave 2 Task 7 voivodeship choropleth API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test analytics_regions -- --ignored`
//!
//! The endpoint is authenticated, read-only, uses the same filtered coverage
//! CTE as `/api/v1/analytics/coverage`, and joins filtered region stats to the
//! level-1 `admin_boundaries` geometries (simplified to 5 decimals). Regions
//! without a boundary are omitted; an empty boundary table returns `[]`.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const REGIONS: &str = "/api/v1/analytics/coverage/regions";
const COVERAGE: &str = "/api/v1/analytics/coverage";
const TRENDS: &str = "/api/v1/analytics/coverage/trends";

const IP_AUTH: &str = "198.51.100.250";
const IP_EMPTY: &str = "198.51.100.251";
const IP_FEATURES: &str = "198.51.100.252";
const IP_FILTERS: &str = "198.51.100.253";
const IP_VALIDATION: &str = "198.51.100.254";
const IP_CAP: &str = "198.51.100.255";
const IP_GEOMETRY: &str = "198.51.100.189";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json_uri(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn assert_no_raw(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize regions");
    assert!(!serialized.contains("\"raw\""), "raw is not an API field");
    assert!(
        !serialized.contains("RAW_SECRET_REGIONS"),
        "raw provenance must never reach the choropleth response"
    );
}

fn feature<'a>(body: &'a Value, code: &str) -> &'a Value {
    body["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|row| row["teryt_code"] == code)
        .unwrap_or_else(|| panic!("missing feature {code}: {body}"))
}

fn feature_codes(body: &Value) -> Vec<&str> {
    body["features"]
        .as_array()
        .expect("features")
        .iter()
        .map(|row| row["teryt_code"].as_str().expect("teryt_code"))
        .collect()
}

fn assert_feature(row: &Value, name: &str, stations: i64, geolocated: i64, channels: i64) {
    assert_eq!(row["name"], name, "{row}");
    assert_eq!(row["stations"], stations, "{row}");
    assert_eq!(row["geolocated"], geolocated, "{row}");
    assert_eq!(row["channels"], channels, "{row}");
}

async fn insert_boundary(pool: &PgPool, teryt_code: &str, name: &str, level: i16, wkt: &str) {
    sqlx::query(
        "INSERT INTO admin_boundaries (teryt_code, name, level, geom)
         VALUES ($1, $2, $3, ST_SetSRID(ST_GeomFromText($4), 4326))",
    )
    .bind(teryt_code)
    .bind(name)
    .bind(level)
    .bind(wkt)
    .execute(pool)
    .await
    .expect("admin boundary");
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

async fn seed_boundaries(pool: &PgPool) {
    // One 2-digit code and one 7-digit code prove `left(teryt_code, 2)` is used
    // safely for level 1. Level-2 boundaries carry 4-digit TERYT codes and are
    // ignored by the default level-1 endpoint.
    insert_boundary(
        pool,
        "02",
        "dolnośląskie",
        1,
        "MULTIPOLYGON(((14.8 50.8, 17.8 50.8, 17.8 51.8, 14.8 51.8, 14.8 50.8)))",
    )
    .await;
    insert_boundary(
        pool,
        "1400000",
        "mazowieckie",
        1,
        "MULTIPOLYGON(((19.5 51.2, 22.8 51.2, 22.8 53.2, 19.5 53.2, 19.5 51.2), \
         (20.8 52.0, 21.2 52.0, 21.2 52.4, 20.8 52.4, 20.8 52.0)))",
    )
    .await;
    insert_boundary(
        pool,
        "1201",
        "krakowski",
        2,
        "MULTIPOLYGON(((19.0 49.2, 21.0 49.2, 21.0 50.2, 19.0 50.2, 19.0 49.2)))",
    )
    .await;
    insert_boundary(
        pool,
        "1465",
        "Warszawa",
        2,
        "MULTIPOLYGON(((20.85 52.0, 21.25 52.0, 21.25 52.35, 20.85 52.35, 20.85 52.0)))",
    )
    .await;
    insert_boundary(
        pool,
        "0201",
        "wrocławski",
        2,
        "MULTIPOLYGON(((15.9 50.9, 17.3 50.9, 17.3 51.3, 15.9 51.3, 15.9 50.9)))",
    )
    .await;
}

async fn seed_coverage(pool: &PgPool) {
    let station_02 = Uuid::parse_str("11111111-1111-4111-8111-111111111111").expect("uuid");
    let station_14a = Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("uuid");
    let station_14b = Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("uuid");
    let station_12 = Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("uuid");
    let station_none = Uuid::parse_str("55555555-5555-4555-8555-555555555555").expect("uuid");
    let station_expired = Uuid::parse_str("66666666-6666-4666-8666-666666666666").expect("uuid");

    let operator_a = insert_operator(pool, "Operator A").await;
    let operator_b = insert_operator(pool, "Operator B").await;

    insert_station(
        pool,
        station_02,
        "reg-02",
        "SIIS",
        Some(operator_b),
        Some("020101"),
        Some((16.0, 51.0)),
        "ACTIVE",
        "HIGH",
    )
    .await;
    insert_station(
        pool,
        station_14a,
        "reg-14a",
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
        station_14b,
        "reg-14b",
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
        station_12,
        "reg-12",
        "RRL",
        Some(operator_a),
        Some("120101"),
        Some((19.9, 50.0)),
        "ACTIVE",
        "HIGH",
    )
    .await;
    insert_station(
        pool,
        station_none,
        "reg-none",
        "RRL",
        None,
        None,
        Some((18.0, 50.0)),
        "ACTIVE",
        "HIGH",
    )
    .await;
    insert_station(
        pool,
        station_expired,
        "reg-expired",
        "RRL",
        Some(operator_a),
        Some("146501"),
        Some((21.5, 52.5)),
        "EXPIRED",
        "HIGH",
    )
    .await;

    sqlx::query(
        "INSERT INTO station_sources
             (station_id, source_type, raw, row_hash)
         VALUES ($1, 'SIIS', '{\"secret\":\"RAW_SECRET_REGIONS\"}'::jsonb, 'raw-hash')",
    )
    .bind(station_02)
    .execute(pool)
    .await
    .expect("raw provenance");

    insert_channel(pool, station_02, "hf-02", 29_000_000, "ACTIVE").await;
    insert_channel(pool, station_02, "vhf-02", 100_000_000, "ACTIVE").await;
    insert_channel(pool, station_02, "expired-02", 100_000_000, "EXPIRED").await;
    insert_channel(pool, station_14a, "vhf-14a", 100_000_000, "ACTIVE").await;
    insert_channel(pool, station_14b, "uhf-14b", 300_000_000, "ACTIVE").await;
    insert_channel(pool, station_12, "vhf-12", 100_000_000, "ACTIVE").await;
    insert_channel(pool, station_none, "vhf-none", 100_000_000, "ACTIVE").await;
    // Active channel under an EXPIRED station must be excluded everywhere.
    insert_channel(
        pool,
        station_expired,
        "expired-station",
        100_000_000,
        "ACTIVE",
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_regions_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);

    let response = get(&app, REGIONS, &CookieJar::default(), IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    for uri in [
        format!("{REGIONS}?level=2"),
        format!("{REGIONS}?level=2&region=1465"),
    ] {
        let response = get(&app, &uri, &CookieJar::default(), IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_boundaries_return_empty_features(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_EMPTY,
        "analytics-regions-empty-admin",
        "analytics regions empty password",
    )
    .await;
    seed_coverage(&state.db).await;

    let body = get_json_uri(&app, REGIONS, &jar, IP_EMPTY).await;
    assert_no_raw(&body);
    assert!(
        body["generated_at"].as_str().is_some(),
        "response carries generated_at: {body}"
    );
    assert_eq!(body["level"], 1, "{body}");
    assert_eq!(body["features"], serde_json::json!([]));

    let counties = get_json_uri(&app, &format!("{REGIONS}?level=2"), &jar, IP_EMPTY).await;
    assert_eq!(counties["level"], 2, "{counties}");
    assert_eq!(counties["features"], serde_json::json!([]));

    let response = get(&app, REGIONS, &jar, IP_EMPTY).await;
    assert_eq!(
        response
            .headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store"),
        "choropleth JSON is never cacheable"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn features_join_boundaries_to_filtered_region_stats_and_geometry(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FEATURES,
        "analytics-regions-features-admin",
        "analytics regions features password",
    )
    .await;
    seed_boundaries(&state.db).await;
    seed_coverage(&state.db).await;

    let body = get_json_uri(&app, REGIONS, &jar, IP_FEATURES).await;
    assert_no_raw(&body);
    assert_eq!(body["level"], 1, "{body}");
    assert_eq!(
        feature_codes(&body),
        ["02", "14"],
        "only level-1 boundaries with region codes are features"
    );
    let features = body["features"].as_array().expect("features");
    assert_eq!(features.len(), 2);

    let dolnoslaskie = feature(&body, "02");
    assert_feature(dolnoslaskie, "dolnośląskie", 1, 1, 2);
    let mazowieckie = feature(&body, "14");
    assert_feature(mazowieckie, "mazowieckie", 2, 1, 2);

    for row in features {
        let geometry = &row["geometry"];
        let kind = geometry["type"].as_str().expect("geometry type");
        assert!(
            kind == "MultiPolygon" || kind == "Polygon",
            "expected a GeoJSON polygon geometry, got {geometry}"
        );
        let coordinates = geometry["coordinates"].as_array().expect("coordinates");
        assert!(!coordinates.is_empty(), "geometry has coordinates");
        assert!(
            geometry.get("crs").is_none(),
            "geometry must stay plain GeoJSON: {geometry}"
        );
    }

    // Level 2 reads only level-2 boundaries, joins by the 4-digit TERYT prefix,
    // keeps zero rows, and orders ascending by TERYT code.
    let counties = get_json_uri(&app, &format!("{REGIONS}?level=2"), &jar, IP_FEATURES).await;
    assert_no_raw(&counties);
    assert_eq!(counties["level"], 2, "{counties}");
    assert_eq!(feature_codes(&counties), ["0201", "1201", "1465"]);
    assert_feature(feature(&counties, "0201"), "wrocławski", 1, 1, 2);
    assert_feature(feature(&counties, "1201"), "krakowski", 1, 1, 1);
    assert_feature(feature(&counties, "1465"), "Warszawa", 2, 1, 2);
    for row in counties["features"].as_array().expect("county features") {
        let geometry = &row["geometry"];
        let kind = geometry["type"].as_str().expect("geometry type");
        assert!(
            kind == "MultiPolygon" || kind == "Polygon",
            "expected a GeoJSON polygon geometry, got {geometry}"
        );
        let coordinates = geometry["coordinates"].as_array().expect("coordinates");
        assert!(!coordinates.is_empty(), "geometry has coordinates");
        assert!(geometry.get("crs").is_none(), "{geometry}");
    }

    // The filter parameterized routes exist side by side: /regions returns
    // features, /trends returns points, and /coverage keeps the aggregate shape.
    let trends = get_json_uri(&app, TRENDS, &jar, IP_FEATURES).await;
    assert!(trends.get("points").is_some(), "{trends}");
    assert!(trends.get("features").is_none(), "{trends}");
    let coverage = get_json_uri(&app, COVERAGE, &jar, IP_FEATURES).await;
    assert!(coverage.get("totals").is_some(), "{coverage}");
    assert!(coverage.get("features").is_none(), "{coverage}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn filters_restrict_region_stats_using_the_shared_coverage_set(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTERS,
        "analytics-regions-filters-admin",
        "analytics regions filters password",
    )
    .await;
    seed_boundaries(&state.db).await;
    seed_coverage(&state.db).await;

    let baseline = get_json_uri(&app, REGIONS, &jar, IP_FILTERS).await;
    assert_feature(feature(&baseline, "02"), "dolnośląskie", 1, 1, 2);
    assert_feature(feature(&baseline, "14"), "mazowieckie", 2, 1, 2);

    let blank = get_json_uri(
        &app,
        &format!("{REGIONS}?band=&region=&operator=&source="),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(
        blank["features"], baseline["features"],
        "blank filters are equivalent to absent filters"
    );

    // band restricts channels to the band and stations to those with at least
    // one active channel in it; all boundaries stay present with zero stats.
    let hf = get_json_uri(&app, &format!("{REGIONS}?band=HF"), &jar, IP_FILTERS).await;
    assert_eq!(feature_codes(&hf), ["02", "14"]);
    assert_feature(feature(&hf, "02"), "dolnośląskie", 1, 1, 1);
    assert_feature(feature(&hf, "14"), "mazowieckie", 0, 0, 0);

    let vhf = get_json_uri(&app, &format!("{REGIONS}?band=VHF"), &jar, IP_FILTERS).await;
    assert_feature(feature(&vhf, "02"), "dolnośląskie", 1, 1, 1);
    assert_feature(feature(&vhf, "14"), "mazowieckie", 1, 1, 1);

    let region_14 = get_json_uri(&app, &format!("{REGIONS}?region=14"), &jar, IP_FILTERS).await;
    assert_feature(feature(&region_14, "02"), "dolnośląskie", 0, 0, 0);
    assert_feature(feature(&region_14, "14"), "mazowieckie", 2, 1, 2);

    // A 4-digit TERYT code narrows stations to that county; region aggregates
    // still sum the filtered station set.
    let region_1465 = get_json_uri(&app, &format!("{REGIONS}?region=1465"), &jar, IP_FILTERS).await;
    assert_feature(feature(&region_1465, "02"), "dolnośląskie", 0, 0, 0);
    assert_feature(feature(&region_1465, "14"), "mazowieckie", 2, 1, 2);

    let region_0221 = get_json_uri(&app, &format!("{REGIONS}?region=0221"), &jar, IP_FILTERS).await;
    assert_feature(feature(&region_0221, "02"), "dolnośląskie", 0, 0, 0);
    assert_feature(feature(&region_0221, "14"), "mazowieckie", 0, 0, 0);

    let region_none = get_json_uri(&app, &format!("{REGIONS}?region=none"), &jar, IP_FILTERS).await;
    assert_feature(feature(&region_none, "02"), "dolnośląskie", 0, 0, 0);
    assert_feature(feature(&region_none, "14"), "mazowieckie", 0, 0, 0);

    // County level shares the same filters and TERYT prefix semantics.
    let counties = get_json_uri(&app, &format!("{REGIONS}?level=2"), &jar, IP_FILTERS).await;
    assert_eq!(counties["level"], 2);
    assert_eq!(feature_codes(&counties), ["0201", "1201", "1465"]);
    assert_feature(feature(&counties, "0201"), "wrocławski", 1, 1, 2);
    assert_feature(feature(&counties, "1201"), "krakowski", 1, 1, 1);
    assert_feature(feature(&counties, "1465"), "Warszawa", 2, 1, 2);

    let counties_region1465 = get_json_uri(
        &app,
        &format!("{REGIONS}?level=2&region=1465"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_feature(feature(&counties_region1465, "0201"), "wrocławski", 0, 0, 0);
    assert_feature(feature(&counties_region1465, "1201"), "krakowski", 0, 0, 0);
    assert_feature(feature(&counties_region1465, "1465"), "Warszawa", 2, 1, 2);

    let counties_region14 = get_json_uri(
        &app,
        &format!("{REGIONS}?level=2&region=14"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_feature(feature(&counties_region14, "0201"), "wrocławski", 0, 0, 0);
    assert_feature(feature(&counties_region14, "1201"), "krakowski", 0, 0, 0);
    assert_feature(feature(&counties_region14, "1465"), "Warszawa", 2, 1, 2);

    let counties_band_hf = get_json_uri(
        &app,
        &format!("{REGIONS}?level=2&band=HF"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_feature(feature(&counties_band_hf, "0201"), "wrocławski", 1, 1, 1);
    assert_feature(feature(&counties_band_hf, "1201"), "krakowski", 0, 0, 0);
    assert_feature(feature(&counties_band_hf, "1465"), "Warszawa", 0, 0, 0);

    let counties_operator_a = get_json_uri(
        &app,
        &format!("{REGIONS}?level=2&operator=Operator%20A"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_feature(feature(&counties_operator_a, "0201"), "wrocławski", 0, 0, 0);
    assert_feature(feature(&counties_operator_a, "1201"), "krakowski", 1, 1, 1);
    assert_feature(feature(&counties_operator_a, "1465"), "Warszawa", 2, 1, 2);

    let counties_region_none = get_json_uri(
        &app,
        &format!("{REGIONS}?level=2&region=none"),
        &jar,
        IP_FILTERS,
    )
    .await;
    for code in ["0201", "1201", "1465"] {
        let row = feature_codes(&counties_region_none);
        assert!(row.contains(&code), "{counties_region_none}");
    }
    assert_feature(
        feature(&counties_region_none, "0201"),
        "wrocławski",
        0,
        0,
        0,
    );
    assert_feature(feature(&counties_region_none, "1201"), "krakowski", 0, 0, 0);
    assert_feature(feature(&counties_region_none, "1465"), "Warszawa", 0, 0, 0);

    let operator_a = get_json_uri(
        &app,
        &format!("{REGIONS}?operator=Operator%20A"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_feature(feature(&operator_a, "02"), "dolnośląskie", 0, 0, 0);
    assert_feature(feature(&operator_a, "14"), "mazowieckie", 2, 1, 2);

    let source_siis = get_json_uri(&app, &format!("{REGIONS}?source=SIIS"), &jar, IP_FILTERS).await;
    assert_feature(feature(&source_siis, "02"), "dolnośląskie", 1, 1, 2);
    assert_feature(feature(&source_siis, "14"), "mazowieckie", 0, 0, 0);

    let combined = get_json_uri(
        &app,
        &format!("{REGIONS}?band=VHF&region=14&operator=Operator%20A&source=RRL"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_feature(feature(&combined, "02"), "dolnośląskie", 0, 0, 0);
    assert_feature(feature(&combined, "14"), "mazowieckie", 1, 1, 1);

    let empty = get_json_uri(&app, &format!("{REGIONS}?source=UKEFM"), &jar, IP_FILTERS).await;
    assert_feature(feature(&empty, "02"), "dolnośląskie", 0, 0, 0);
    assert_feature(feature(&empty, "14"), "mazowieckie", 0, 0, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn region_choropleth_validation_matches_coverage_filters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "analytics-regions-validation-admin",
        "analytics regions validation password",
    )
    .await;

    for uri in [
        format!("{REGIONS}?band=MF"),
        format!("{REGIONS}?band=HFX"),
        format!("{REGIONS}?region=1"),
        format!("{REGIONS}?region=146"),
        format!("{REGIONS}?region=12345"),
        format!("{REGIONS}?region=146501"),
        format!("{REGIONS}?region=NONE"),
        format!("{REGIONS}?region=14a"),
        format!("{REGIONS}?level=0"),
        format!("{REGIONS}?level=3"),
        format!("{REGIONS}?level=2.0"),
        format!("{REGIONS}?level=abc"),
        format!("{REGIONS}?level=1465"),
        format!("{REGIONS}?operator={}", "x".repeat(256)),
        format!("{REGIONS}?source={}", "x".repeat(31)),
        format!("{REGIONS}?as_of=2026-01-01"),
        format!("{REGIONS}?as_of="),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    for uri in [
        format!("{REGIONS}?band="),
        format!("{REGIONS}?band=vhf"),
        format!("{REGIONS}?region="),
        format!("{REGIONS}?region=none"),
        format!("{REGIONS}?region=1465"),
        format!("{REGIONS}?level="),
        format!("{REGIONS}?level=1"),
        format!("{REGIONS}?level=2"),
        format!("{REGIONS}?level=2&region=1465"),
        format!("{REGIONS}?operator="),
        format!("{REGIONS}?source="),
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
        assert!(
            response
                .headers()
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("application/json")),
            "{uri}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn features_are_capped_at_sixteen_boundaries(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CAP,
        "analytics-regions-cap-admin",
        "analytics regions cap password",
    )
    .await;

    sqlx::query(
        "INSERT INTO admin_boundaries (teryt_code, name, level, geom)
         SELECT lpad((n * 2)::text, 2, '0'),
                'region-' || n,
                1,
                ST_Multi(ST_MakeEnvelope(14.0 + n * 0.1, 50.0,
                                         14.5 + n * 0.1, 51.0, 4326))
                    ::geometry(MultiPolygon, 4326)
         FROM generate_series(1, 17) AS n",
    )
    .execute(&state.db)
    .await
    .expect("boundaries");

    let body = get_json_uri(&app, REGIONS, &jar, IP_CAP).await;
    assert_eq!(body["level"], 1);
    let features = body["features"].as_array().expect("features");
    assert_eq!(features.len(), 16);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn county_features_are_ordered_capped_at_four_hundred_and_bounded(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CAP,
        "analytics-counties-cap-admin",
        "analytics counties cap password",
    )
    .await;

    sqlx::query(
        "INSERT INTO admin_boundaries (teryt_code, name, level, geom)
         SELECT lpad((1000 + n)::text, 4, '0'),
                'county-' || n,
                2,
                ST_Multi(ST_MakeEnvelope(14.0 + (n % 20) * 0.1,
                                         50.0 + (n / 20) * 0.05,
                                         14.05 + (n % 20) * 0.1,
                                         50.04 + (n / 20) * 0.05, 4326))
                    ::geometry(MultiPolygon, 4326)
         FROM generate_series(1, 405) AS n",
    )
    .execute(&state.db)
    .await
    .expect("county boundaries");

    let body = get_json_uri(&app, &format!("{REGIONS}?level=2"), &jar, IP_CAP).await;
    assert_eq!(body["level"], 2);
    let features = body["features"].as_array().expect("features");
    assert_eq!(features.len(), 400);
    assert_eq!(features[0]["teryt_code"], "1001");
    assert_eq!(features[399]["teryt_code"], "1400");
    let serialized = serde_json::to_vec(&body).expect("serialize counties");
    assert!(
        serialized.len() < 2_000_000,
        "level-2 response must stay bounded by simplification and the 400-feature cap: {} bytes",
        serialized.len()
    );
}

fn rings(geometry: &Value) -> Vec<&Vec<Value>> {
    let coordinates = geometry["coordinates"]
        .as_array()
        .unwrap_or_else(|| panic!("missing coordinates: {geometry}"));
    match geometry["type"].as_str().expect("geometry type") {
        "Polygon" => coordinates
            .iter()
            .map(|ring| ring.as_array().expect("polygon ring"))
            .collect(),
        "MultiPolygon" => coordinates
            .iter()
            .flat_map(|polygon| {
                polygon
                    .as_array()
                    .expect("multipolygon polygon")
                    .iter()
                    .map(|ring| ring.as_array().expect("multipolygon ring"))
            })
            .collect(),
        other => panic!("unexpected geometry type {other}: {geometry}"),
    }
}

fn assert_five_decimal_coordinates(value: &Value) {
    match value {
        Value::Array(items) => {
            for item in items {
                assert_five_decimal_coordinates(item);
            }
        }
        Value::Number(number) => {
            let text = number.to_string();
            if let Some((_, fraction)) = text.split_once('.') {
                assert!(
                    fraction.trim_end_matches('0').len() <= 5,
                    "coordinate exceeds 5 decimals: {text}"
                );
            }
        }
        _ => {}
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn region_geometry_keeps_holes_rounds_to_five_decimals_and_bounds_dense_polygons(
    pool: PgPool,
) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GEOMETRY,
        "analytics-regions-geometry-admin",
        "analytics regions geometry password",
    )
    .await;

    // A level-1 polygon with a hole and >5 decimal coordinate precision; its
    // outer and inner rings must survive simplification and be rounded.
    insert_boundary(
        &state.db,
        "04",
        "kujawsko-pomorskie",
        1,
        "MULTIPOLYGON(((15.123456789 51.123456789, 16.987654321 51.123456789,          16.987654321 52.987654321, 15.123456789 52.987654321,          15.123456789 51.123456789), (15.823456789 51.823456789,          16.287654321 51.823456789, 16.287654321 52.287654321,          15.823456789 52.287654321, 15.823456789 51.823456789)))",
    )
    .await;

    // A dense level-2 circle (1024 buffer segments) must be simplified to a
    // bounded feature/byte size instead of echoing every vertex.
    sqlx::query(
        "INSERT INTO admin_boundaries (teryt_code, name, level, geom)
         SELECT '0401', 'gęsty powiat', 2,
                ST_Multi(ST_SetSRID(ST_Buffer(
                    ST_SetSRID(ST_MakePoint(20.0, 52.0), 4326),
                    1.0,
                    'quad_segs=256'
                ), 4326))",
    )
    .execute(&state.db)
    .await
    .expect("dense level-2 boundary");

    let level1 = get_json_uri(
        &app,
        &format!("{REGIONS}?level=1&region=04"),
        &jar,
        IP_GEOMETRY,
    )
    .await;
    let hole_feature = feature(&level1, "04");
    assert_feature(hole_feature, "kujawsko-pomorskie", 0, 0, 0);
    let hole_geometry = &hole_feature["geometry"];
    let hole_rings = rings(hole_geometry);
    assert_eq!(
        hole_rings.len(),
        2,
        "polygon with a hole must keep both rings: {hole_geometry}"
    );
    assert_eq!(
        hole_rings[0].first(),
        hole_rings[0].last(),
        "outer ring closed"
    );
    assert_eq!(
        hole_rings[1].first(),
        hole_rings[1].last(),
        "inner ring closed"
    );
    assert_ne!(hole_rings[0].first(), hole_rings[1].first());
    assert_five_decimal_coordinates(hole_geometry);
    let serialized = serde_json::to_string(hole_geometry).expect("serialize geometry");
    assert!(serialized.contains("15.12346"), "{serialized}");
    assert!(serialized.contains("52.98765"), "{serialized}");
    assert!(!serialized.contains("15.123456789"), "{serialized}");

    let level2 = get_json_uri(
        &app,
        &format!("{REGIONS}?level=2&region=0401"),
        &jar,
        IP_GEOMETRY,
    )
    .await;
    assert_eq!(feature_codes(&level2), ["0401"]);
    let dense = feature(&level2, "0401");
    assert_feature(dense, "gęsty powiat", 0, 0, 0);
    let dense_geometry = &dense["geometry"];
    assert_five_decimal_coordinates(dense_geometry);
    let dense_vertices: usize = rings(dense_geometry).iter().map(|ring| ring.len()).sum();
    assert!(
        (4..=200).contains(&dense_vertices),
        "dense polygon must be simplified, got {dense_vertices} vertices"
    );
    let dense_bytes = serde_json::to_vec(&level2).expect("serialize dense response");
    assert!(
        dense_bytes.len() < 200_000,
        "dense choropleth response must stay bounded, got {} bytes",
        dense_bytes.len()
    );
}
