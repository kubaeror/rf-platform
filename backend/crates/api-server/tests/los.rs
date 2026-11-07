//! Station-to-point line-of-sight endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!  REDIS_URL=redis://127.0.0.1:6379 \
//!  cargo test -p api-server --test los -- --ignored`

mod common;

use axum::http::{Method, StatusCode};
use core_models::coords::Coordinate;
use core_models::geo::{haversine_km, initial_bearing_deg};
use rf_engine::propagation::{
    earth_curvature_drop_m, erp_dbw_to_eirp_dbm, fresnel_radius_m, fspl_db,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "203.0.113.90";
const IP_LINK: &str = "203.0.113.91";
const IP_HEIGHT: &str = "203.0.113.92";
const IP_MISSING: &str = "203.0.113.93";
const IP_INVALID: &str = "203.0.113.94";
const IP_HISTORY: &str = "203.0.113.95";
const IP_VALIDATION: &str = "203.0.113.96";
const IP_KEY_CURRENT: &str = "203.0.113.97";
const IP_KEY_HISTORY: &str = "203.0.113.98";
const IP_KEY_BOTH: &str = "203.0.113.99";
const IP_KEY_NEITHER: &str = "203.0.113.100";
const IP_KEY_UNKNOWN: &str = "203.0.113.101";
const IP_KEY_HISTORY_ONLY: &str = "203.0.113.102";
const IP_KEY_HISTORY_ONLY_BY_ID: &str = "203.0.113.103";

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

const WARSAW: (f64, f64) = (52.2297, 21.0122);
const KRAKOW: (f64, f64) = (50.0647, 19.9445);
/// Roughly 10 km due north of the Warsaw fixture.
const TARGET: (f64, f64) = (52.3196, 21.0122);
const FREQ_HZ: i64 = 145_500_000;
const ANTENNA_HEIGHT_M: f64 = 30.0;

struct StationSeed<'a> {
    business_key: &'a str,
    station_name: &'a str,
    source_type: &'a str,
    lat: Option<f64>,
    lon: Option<f64>,
    status: &'a str,
    last_seen: &'a str,
    row_hash: &'a str,
}

struct ChannelSeed<'a> {
    channel_key: &'a str,
    freq_tx_hz: i64,
    modulation: &'a str,
    status: &'a str,
    erp_dbw: Option<f64>,
    erp_watts: Option<f64>,
    eirp_dbm: Option<f64>,
    antenna_height_agl: Option<f64>,
    last_seen: &'a str,
    row_hash: &'a str,
}

async fn begin_snapshot<'a>(pool: &'a PgPool, snapshot_date: &'a str) -> Transaction<'a, Postgres> {
    let mut transaction = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', $1, true)")
        .bind(snapshot_date)
        .execute(&mut *transaction)
        .await
        .expect("snapshot GUC is set");
    transaction
}

async fn insert_station(tx: &mut Transaction<'_, Postgres>, seed: StationSeed<'_>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, station_name, station_kind, location, location_name, \
             location_precision, status, last_seen_snapshot, data_quality, row_hash\
         ) VALUES (\
             $1, $2, $3, 'FB', \
             CASE WHEN $4::float8 IS NULL THEN NULL \
                  ELSE ST_SetSRID(ST_MakePoint($5::float8, $4::float8), 4326)::geography END, \
             'Warszawa', \
             CASE WHEN $4::float8 IS NULL THEN 'UNKNOWN'::location_precision \
                  ELSE 'EXACT'::location_precision END, \
             $6::station_status, $7::date, 'HIGH', $8\
         ) RETURNING id",
    )
    .bind(seed.business_key)
    .bind(seed.source_type)
    .bind(seed.station_name)
    .bind(seed.lat)
    .bind(seed.lon)
    .bind(seed.status)
    .bind(seed.last_seen)
    .bind(seed.row_hash)
    .fetch_one(&mut **tx)
    .await
    .expect("station is inserted")
}

async fn insert_channel(
    tx: &mut Transaction<'_, Postgres>,
    station_id: Uuid,
    seed: ChannelSeed<'_>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, emission_code, \
             modulation, is_digital, modulation_source, erp_dbw, erp_watts, eirp_dbm, \
             antenna_height_agl, azimuth_deg, antenna_gain_db, polarization, channel_role, \
             status, valid_from, valid_to, last_seen_snapshot, row_hash\
         ) VALUES (\
             $1, $2, $3, $3, 12500, '11K0F3E', $4, false, 'SOURCE', $5, $6, $7, $8, \
             90.0, 3.0, 'V', 'TX', $9::station_status, '2026-01-01', '2027-01-01', \
             $10::date, $11\
         ) RETURNING id",
    )
    .bind(station_id)
    .bind(seed.channel_key)
    .bind(seed.freq_tx_hz)
    .bind(seed.modulation)
    .bind(seed.erp_dbw)
    .bind(seed.erp_watts)
    .bind(seed.eirp_dbm)
    .bind(seed.antenna_height_agl)
    .bind(seed.status)
    .bind(seed.last_seen)
    .bind(seed.row_hash)
    .fetch_one(&mut **tx)
    .await
    .expect("channel is inserted")
}

/// A Warsaw station on 145.5 MHz with `erp_dbw = 20` and a 30 m antenna.
async fn seed_link_fixture(pool: &PgPool) -> (Uuid, i64) {
    let mut tx = begin_snapshot(pool, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "los-link",
            station_name: "LOS Link",
            source_type: "RRL",
            lat: Some(WARSAW.0),
            lon: Some(WARSAW.1),
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    let channel = insert_channel(
        &mut tx,
        station,
        ChannelSeed {
            channel_key: "chan-los",
            freq_tx_hz: FREQ_HZ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: Some(20.0),
            erp_watts: Some(100.0),
            eirp_dbm: None,
            antenna_height_agl: Some(ANTENNA_HEIGHT_M),
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    (station, channel)
}

/// Seed a station and channel at `2026-09-30`, then delete the live channel so
/// only the state-history rows remain.
async fn seed_history_only_fixture(
    pool: &PgPool,
    business_key: &str,
    station_name: &str,
    channel_key: &str,
) -> (Uuid, i64) {
    let mut tx = begin_snapshot(pool, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key,
            station_name,
            source_type: "RRL",
            lat: Some(WARSAW.0),
            lon: Some(WARSAW.1),
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    let channel = insert_channel(
        &mut tx,
        station,
        ChannelSeed {
            channel_key,
            freq_tx_hz: FREQ_HZ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: Some(20.0),
            erp_watts: Some(100.0),
            eirp_dbm: None,
            antenna_height_agl: Some(ANTENNA_HEIGHT_M),
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    sqlx::query("DELETE FROM station_channels WHERE id = $1")
        .bind(channel)
        .execute(pool)
        .await
        .expect("live channel is deleted");

    (station, channel)
}

async fn get(app: &axum::Router, uri: &str, jar: &CookieJar, ip: &str) -> axum::response::Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

fn los_uri(station: Uuid, channel: i64, target: (f64, f64), height_m: f64) -> String {
    format!(
        "/api/v1/los?station_id={station}&channel_id={channel}&lat={}&lon={}&target_height_m={height_m}",
        target.0, target.1
    )
}

fn los_uri_by_key(station: Uuid, channel_key: &str, target: (f64, f64), height_m: f64) -> String {
    format!(
        "/api/v1/los?station_id={station}&channel_key={channel_key}&lat={}&lon={}&target_height_m={height_m}",
        target.0, target.1
    )
}

fn approx(actual: f64, expected: f64, tolerance: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{label}: actual={actual}, expected={expected}, tolerance={tolerance}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    let response = get(
        &app,
        &format!(
            "/api/v1/los?station_id={}&channel_id=1&lat={}&lon={}&target_height_m=10",
            Uuid::nil(),
            TARGET.0,
            TARGET.1
        ),
        &jar,
        IP_UNAUTH,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "unauthorized");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_computes_link_budget_and_geometry(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LINK,
        "los-link-admin",
        "los link password",
    )
    .await;
    let (station, channel) = seed_link_fixture(&state.db).await;

    let response = get(
        &app,
        &los_uri(station, channel, TARGET, 100.0),
        &jar,
        IP_LINK,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_json(response).await
    );
    let body = body_json(response).await;

    assert_eq!(body["station_id"], station.to_string());
    assert_eq!(body["channel_id"], channel);

    let station_coord = Coordinate::new(WARSAW.0, WARSAW.1).expect("station coordinate");
    let target = Coordinate::new(TARGET.0, TARGET.1).expect("target coordinate");
    let distance_km = haversine_km(station_coord, target);
    let bearing_deg = initial_bearing_deg(station_coord, target);
    let eirp = erp_dbw_to_eirp_dbm(20.0);
    let path_loss = fspl_db(distance_km, FREQ_HZ);

    assert!(
        (9.5..10.5).contains(&distance_km),
        "fixture is roughly 10 km: {distance_km}"
    );
    approx(
        body["distance_km"].as_f64().expect("distance_km"),
        distance_km,
        1e-6,
        "distance_km",
    );
    approx(
        body["bearing_deg"].as_f64().expect("bearing_deg"),
        bearing_deg,
        1e-6,
        "bearing_deg",
    );
    assert!(
        body["bearing_deg"].as_f64().expect("bearing_deg") < 0.5,
        "the target is due north: {body}"
    );
    approx(
        body["eirp_dbm"].as_f64().expect("eirp_dbm"),
        52.15,
        1e-6,
        "eirp_dbm",
    );
    approx(
        body["path_loss_db"].as_f64().expect("path_loss_db"),
        path_loss,
        1e-9,
        "path_loss_db",
    );
    approx(path_loss, 95.70, 0.1, "10 km FSPL at 145.5 MHz");
    approx(
        body["received_power_dbm"]
            .as_f64()
            .expect("received_power_dbm"),
        eirp - path_loss,
        1e-9,
        "received_power_dbm",
    );
    approx(
        body["received_power_dbm"]
            .as_f64()
            .expect("received_power_dbm"),
        -43.55,
        0.1,
        "10 km received power",
    );
    assert_eq!(body["audibility"], "AUDIBLE");

    approx(
        body["curvature_drop_m"].as_f64().expect("curvature_drop_m"),
        earth_curvature_drop_m(distance_km),
        1e-9,
        "curvature_drop_m",
    );
    approx(
        body["curvature_drop_m"].as_f64().expect("curvature_drop_m"),
        1.96,
        0.05,
        "10 km curvature drop",
    );
    let midpoint_km = distance_km / 2.0;
    approx(
        body["fresnel_radius_m"].as_f64().expect("fresnel_radius_m"),
        fresnel_radius_m(midpoint_km, midpoint_km, FREQ_HZ),
        1e-9,
        "fresnel_radius_m",
    );
    approx(
        body["fresnel_radius_m"].as_f64().expect("fresnel_radius_m"),
        71.8,
        0.5,
        "10 km first Fresnel radius",
    );
    assert_eq!(body["los_clear"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_target_height_controls_clearance(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HEIGHT,
        "los-height-admin",
        "los height password",
    )
    .await;
    let (station, channel) = seed_link_fixture(&state.db).await;

    // With a 30 m antenna and a 1.96 m curvature drop, the first Fresnel zone
    // (71.8 m) needs a target roughly 44 m tall.
    let response = get(
        &app,
        &los_uri(station, channel, TARGET, 0.0),
        &jar,
        IP_HEIGHT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["los_clear"], false, "a ground-level target is blocked");
    assert_eq!(
        body["audibility"], "AUDIBLE",
        "geometry does not affect the budget"
    );

    let response = get(
        &app,
        &los_uri(station, channel, TARGET, 100.0),
        &jar,
        IP_HEIGHT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["los_clear"], true, "a tall target clears the zone");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_returns_404_for_missing_station_or_channel(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MISSING,
        "los-missing-admin",
        "los missing password",
    )
    .await;
    let (station, channel) = seed_link_fixture(&state.db).await;

    // A channel that belongs to another station must not be accepted.
    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let other = insert_station(
        &mut tx,
        StationSeed {
            business_key: "los-other",
            station_name: "LOS Other",
            source_type: "RRL",
            lat: Some(KRAKOW.0),
            lon: Some(KRAKOW.1),
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_B,
        },
    )
    .await;
    let other_channel = insert_channel(
        &mut tx,
        other,
        ChannelSeed {
            channel_key: "chan-other",
            freq_tx_hz: FREQ_HZ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: Some(20.0),
            erp_watts: Some(100.0),
            eirp_dbm: None,
            antenna_height_agl: Some(ANTENNA_HEIGHT_M),
            last_seen: "2026-09-30",
            row_hash: HASH_B,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    for (label, uri) in [
        (
            "unknown station",
            los_uri(Uuid::new_v4(), channel, TARGET, 100.0),
        ),
        (
            "unknown channel",
            los_uri(station, channel + 10_000, TARGET, 100.0),
        ),
        (
            "channel of another station",
            los_uri(station, other_channel, TARGET, 100.0),
        ),
    ] {
        let response = get(&app, &uri, &jar, IP_MISSING).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{label}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "not_found", "{label}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_requires_station_location_and_transmit_power(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_INVALID,
        "los-invalid-admin",
        "los invalid password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let placeless = insert_station(
        &mut tx,
        StationSeed {
            business_key: "los-noloc",
            station_name: "LOS No Location",
            source_type: "RRL",
            lat: None,
            lon: None,
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    let placeless_channel = insert_channel(
        &mut tx,
        placeless,
        ChannelSeed {
            channel_key: "chan-noloc",
            freq_tx_hz: FREQ_HZ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: Some(20.0),
            erp_watts: Some(100.0),
            eirp_dbm: None,
            antenna_height_agl: Some(ANTENNA_HEIGHT_M),
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;

    let powered = insert_station(
        &mut tx,
        StationSeed {
            business_key: "los-nopower",
            station_name: "LOS No Power",
            source_type: "RRL",
            lat: Some(WARSAW.0),
            lon: Some(WARSAW.1),
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_B,
        },
    )
    .await;
    let powerless_channel = insert_channel(
        &mut tx,
        powered,
        ChannelSeed {
            channel_key: "chan-nopower",
            freq_tx_hz: FREQ_HZ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: None,
            erp_watts: None,
            eirp_dbm: None,
            antenna_height_agl: Some(ANTENNA_HEIGHT_M),
            last_seen: "2026-09-30",
            row_hash: HASH_B,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    for (label, uri) in [
        (
            "station without a location",
            los_uri(placeless, placeless_channel, TARGET, 100.0),
        ),
        (
            "channel without transmit power",
            los_uri(powered, powerless_channel, TARGET, 100.0),
        ),
    ] {
        let response = get(&app, &uri, &jar, IP_INVALID).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{label}"
        );
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unprocessable", "{label}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_as_of_uses_historical_station_and_channel_state(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "los-history-admin",
        "los history password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "los-history",
            station_name: "LOS Old",
            source_type: "RRL",
            lat: Some(WARSAW.0),
            lon: Some(WARSAW.1),
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    let channel = insert_channel(
        &mut tx,
        station,
        ChannelSeed {
            channel_key: "chan-history",
            freq_tx_hz: FREQ_HZ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: Some(20.0),
            erp_watts: Some(100.0),
            eirp_dbm: None,
            antenna_height_agl: Some(ANTENNA_HEIGHT_M),
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-10-05").await;
    sqlx::query(
        "UPDATE stations \
         SET location = ST_SetSRID(ST_MakePoint($2, $3), 4326)::geography, \
             station_name = 'LOS New', last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(station)
    .bind(KRAKOW.1)
    .bind(KRAKOW.0)
    .execute(&mut *tx)
    .await
    .expect("station is updated");
    sqlx::query(
        "UPDATE station_channels \
         SET freq_tx_hz = 145700000, erp_dbw = 10.0, erp_watts = 10.0, \
             last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(channel)
    .execute(&mut *tx)
    .await
    .expect("channel is updated");
    tx.commit().await.expect("transaction commits");

    // Current state: the station moved to Kraków and the ERP dropped.
    let response = get(
        &app,
        &los_uri(station, channel, TARGET, 100.0),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let current_distance = haversine_km(
        Coordinate::new(KRAKOW.0, KRAKOW.1).expect("current station"),
        Coordinate::new(TARGET.0, TARGET.1).expect("target"),
    );
    approx(
        body["distance_km"].as_f64().expect("distance_km"),
        current_distance,
        1e-6,
        "current distance",
    );
    assert!(current_distance > 200.0);
    approx(
        body["eirp_dbm"].as_f64().expect("eirp_dbm"),
        erp_dbw_to_eirp_dbm(10.0),
        1e-9,
        "current eirp_dbm",
    );
    approx(
        body["path_loss_db"].as_f64().expect("path_loss_db"),
        fspl_db(current_distance, 145_700_000),
        1e-9,
        "current path_loss_db",
    );

    // Historical state on 2026-09-30: Warsaw, 20 dBW and 145.5 MHz.
    let response = get(
        &app,
        &format!(
            "{}&as_of=2026-09-30",
            los_uri(station, channel, TARGET, 100.0)
        ),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let historical_distance = haversine_km(
        Coordinate::new(WARSAW.0, WARSAW.1).expect("historical station"),
        Coordinate::new(TARGET.0, TARGET.1).expect("target"),
    );
    approx(
        body["distance_km"].as_f64().expect("distance_km"),
        historical_distance,
        1e-6,
        "historical distance",
    );
    approx(
        body["eirp_dbm"].as_f64().expect("eirp_dbm"),
        erp_dbw_to_eirp_dbm(20.0),
        1e-9,
        "historical eirp_dbm",
    );
    approx(
        body["path_loss_db"].as_f64().expect("path_loss_db"),
        fspl_db(historical_distance, FREQ_HZ),
        1e-9,
        "historical path_loss_db",
    );
    assert_eq!(body["los_clear"], true);

    // No station state exists at or before this date.
    let response = get(
        &app,
        &format!(
            "{}&as_of=2026-09-29",
            los_uri(station, channel, TARGET, 100.0)
        ),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_validates_parameters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "los-validation-admin",
        "los validation password",
    )
    .await;
    let (station, channel) = seed_link_fixture(&state.db).await;

    let base = format!(
        "/api/v1/los?station_id={station}&channel_id={channel}&lat={}&lon={}&target_height_m=100",
        TARGET.0, TARGET.1
    );
    let no_height = format!(
        "/api/v1/los?station_id={station}&channel_id={channel}&lat={}&lon={}",
        TARGET.0, TARGET.1
    );

    for (label, uri, status, code) in [
        (
            "missing station_id",
            format!(
                "/api/v1/los?channel_id={channel}&lat={}&lon={}&target_height_m=10",
                TARGET.0, TARGET.1
            ),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "invalid station_id",
            format!(
                "/api/v1/los?station_id=not-a-uuid&channel_id={channel}&lat={}&lon={}&target_height_m=10",
                TARGET.0, TARGET.1
            ),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "missing channel_id",
            format!(
                "/api/v1/los?station_id={station}&lat={}&lon={}&target_height_m=10",
                TARGET.0, TARGET.1
            ),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "missing target_height_m",
            no_height.clone(),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "negative target_height_m",
            format!("{no_height}&target_height_m=-1"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "non-finite target_height_m",
            format!("{no_height}&target_height_m=NaN"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "missing lat/lon",
            format!("/api/v1/los?station_id={station}&channel_id={channel}&target_height_m=10"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "out-of-range lat",
            format!(
                "/api/v1/los?station_id={station}&channel_id={channel}&lat=91&lon={}&target_height_m=10",
                TARGET.1
            ),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "non-finite sensitivity",
            format!("{base}&sensitivity_dbm=NaN"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "invalid as_of",
            format!("{base}&as_of=not-a-date"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "as_of before the minimum",
            format!("{base}&as_of=2025-12-31"),
            StatusCode::UNPROCESSABLE_ENTITY,
            "unprocessable",
        ),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), status, "{label}: {uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], code, "{label}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_accepts_channel_key_for_current_state(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_KEY_CURRENT,
        "los-key-current-admin",
        "los key current password",
    )
    .await;
    let (station, channel) = seed_link_fixture(&state.db).await;

    let response = get(
        &app,
        &los_uri_by_key(station, "chan-los", TARGET, 100.0),
        &jar,
        IP_KEY_CURRENT,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_json(response).await
    );
    let body = body_json(response).await;

    assert_eq!(body["station_id"], station.to_string());
    assert_eq!(
        body["channel_id"], channel,
        "the response must carry the live channel id: {body}"
    );
    assert_eq!(body["los_clear"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_accepts_channel_key_for_historical_state(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_KEY_HISTORY,
        "los-key-history-admin",
        "los key history password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "los-key-history",
            station_name: "LOS Key History",
            source_type: "RRL",
            lat: Some(WARSAW.0),
            lon: Some(WARSAW.1),
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    let channel = insert_channel(
        &mut tx,
        station,
        ChannelSeed {
            channel_key: "chan-key-history",
            freq_tx_hz: FREQ_HZ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: Some(20.0),
            erp_watts: Some(100.0),
            eirp_dbm: None,
            antenna_height_agl: Some(ANTENNA_HEIGHT_M),
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-10-05").await;
    sqlx::query(
        "UPDATE station_channels \
         SET freq_tx_hz = 145700000, erp_dbw = 10.0, erp_watts = 10.0, \
             last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(channel)
    .execute(&mut *tx)
    .await
    .expect("channel is updated");
    tx.commit().await.expect("transaction commits");

    let response = get(
        &app,
        &format!(
            "{}&as_of=2026-09-30",
            los_uri_by_key(station, "chan-key-history", TARGET, 100.0)
        ),
        &jar,
        IP_KEY_HISTORY,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_json(response).await
    );
    let body = body_json(response).await;

    assert_eq!(
        body["channel_id"], channel,
        "the response must carry the live channel id: {body}"
    );
    approx(
        body["eirp_dbm"].as_f64().expect("eirp_dbm"),
        erp_dbw_to_eirp_dbm(20.0),
        1e-9,
        "historical eirp_dbm",
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_as_of_uses_a_history_only_channel_by_key(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_KEY_HISTORY_ONLY,
        "los-key-history-only-admin",
        "los key history only password",
    )
    .await;
    let (station, _) = seed_history_only_fixture(
        &state.db,
        "los-key-history-only",
        "LOS Key History Only",
        "chan-key-history-only",
    )
    .await;

    let response = get(
        &app,
        &format!(
            "{}&as_of=2026-09-30",
            los_uri_by_key(station, "chan-key-history-only", TARGET, 100.0)
        ),
        &jar,
        IP_KEY_HISTORY_ONLY,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_json(response).await
    );
    let body = body_json(response).await;

    assert!(
        body["channel_id"].is_null(),
        "a history-only channel has no live id: {body}"
    );
    approx(
        body["eirp_dbm"].as_f64().expect("eirp_dbm"),
        erp_dbw_to_eirp_dbm(20.0),
        1e-9,
        "historical eirp_dbm",
    );
    let historical_distance = haversine_km(
        Coordinate::new(WARSAW.0, WARSAW.1).expect("historical station"),
        Coordinate::new(TARGET.0, TARGET.1).expect("target"),
    );
    approx(
        body["path_loss_db"].as_f64().expect("path_loss_db"),
        fspl_db(historical_distance, FREQ_HZ),
        1e-9,
        "historical path_loss_db",
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_as_of_rejects_a_history_only_channel_by_id(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_KEY_HISTORY_ONLY_BY_ID,
        "los-key-history-only-id-admin",
        "los key history only id password",
    )
    .await;
    let (station, channel) = seed_history_only_fixture(
        &state.db,
        "los-key-history-only-id",
        "LOS Key History Only Id",
        "chan-key-history-only-id",
    )
    .await;

    // A channel_id-only request needs a live row to map the id to a key.
    let response = get(
        &app,
        &format!(
            "{}&as_of=2026-09-30",
            los_uri(station, channel, TARGET, 100.0)
        ),
        &jar,
        IP_KEY_HISTORY_ONLY_BY_ID,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "not_found");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_rejects_both_channel_identifiers(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_KEY_BOTH,
        "los-key-both-admin",
        "los key both password",
    )
    .await;

    let response = get(
        &app,
        &format!(
            "/api/v1/los?station_id={}&channel_id=1&channel_key=chan-los&lat={}&lon={}&target_height_m=10",
            Uuid::new_v4(),
            TARGET.0,
            TARGET.1
        ),
        &jar,
        IP_KEY_BOTH,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "bad_request");
    assert_eq!(
        body["error"]["message"],
        "exactly one of channel_id or channel_key is required"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_rejects_neither_channel_identifier(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_KEY_NEITHER,
        "los-key-neither-admin",
        "los key neither password",
    )
    .await;

    let response = get(
        &app,
        &format!(
            "/api/v1/los?station_id={}&lat={}&lon={}&target_height_m=10",
            Uuid::new_v4(),
            TARGET.0,
            TARGET.1
        ),
        &jar,
        IP_KEY_NEITHER,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "bad_request");
    assert_eq!(
        body["error"]["message"],
        "exactly one of channel_id or channel_key is required"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn los_rejects_unknown_channel_key(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_KEY_UNKNOWN,
        "los-key-unknown-admin",
        "los key unknown password",
    )
    .await;
    let (station, _) = seed_link_fixture(&state.db).await;

    let response = get(
        &app,
        &los_uri_by_key(station, "chan-does-not-exist", TARGET, 100.0),
        &jar,
        IP_KEY_UNKNOWN,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "not_found");
}
