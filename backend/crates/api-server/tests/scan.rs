//! Channel-centric scanner endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!  REDIS_URL=redis://127.0.0.1:6379 \
//!  cargo test -p api-server --test scan -- --ignored`

mod common;

use axum::http::{Method, StatusCode};
use core_models::coords::Coordinate;
use core_models::geo::{haversine_km, initial_bearing_deg};
use rf_engine::propagation::{erp_dbw_to_eirp_dbm, fspl_db};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "203.0.113.80";
const IP_LINK: &str = "203.0.113.81";
const IP_FILTERS: &str = "203.0.113.82";
const IP_HISTORY: &str = "203.0.113.83";
const IP_PAGINATION: &str = "203.0.113.84";
const IP_VALIDATION: &str = "203.0.113.85";
const IP_HISTORY_DELETED: &str = "203.0.113.86";

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const HASH_D: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

const WARSAW: (f64, f64) = (52.2297, 21.0122);
const KRAKOW: (f64, f64) = (50.0647, 19.9445);
const NEAR_FREQ: i64 = 145_500_000;
const SCAN_RANGE: &str = "freq_min_hz=145000000&freq_max_hz=146000000";

struct StationSeed<'a> {
    business_key: &'a str,
    station_name: &'a str,
    source_type: &'a str,
    lat: f64,
    lon: f64,
    status: &'a str,
    last_seen: &'a str,
    row_hash: &'a str,
}

struct ChannelSeed<'a> {
    channel_key: &'a str,
    freq_tx_hz: i64,
    modulation: &'a str,
    status: &'a str,
    erp_dbw: f64,
    erp_watts: f64,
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
             $1, $2, $3, 'FB', ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography, 'Warszawa', \
             'EXACT', $6::station_status, $7::date, 'HIGH', $8\
         ) RETURNING id",
    )
    .bind(seed.business_key)
    .bind(seed.source_type)
    .bind(seed.station_name)
    .bind(seed.lon)
    .bind(seed.lat)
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
) {
    sqlx::query(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, emission_code, \
             modulation, is_digital, modulation_source, erp_dbw, erp_watts, eirp_dbm, \
             antenna_height_agl, azimuth_deg, antenna_gain_db, polarization, channel_role, \
             status, valid_from, valid_to, last_seen_snapshot, row_hash\
         ) VALUES (\
             $1, $2, $3, $3, 12500, '11K0F3E', $4, false, 'SOURCE', $5, $6, NULL, 10.0, \
             90.0, 3.0, 'V', 'TX', $7::station_status, '2026-01-01', '2027-01-01', \
             $8::date, $9\
         )",
    )
    .bind(station_id)
    .bind(seed.channel_key)
    .bind(seed.freq_tx_hz)
    .bind(seed.modulation)
    .bind(seed.erp_dbw)
    .bind(seed.erp_watts)
    .bind(seed.status)
    .bind(seed.last_seen)
    .bind(seed.row_hash)
    .execute(&mut **tx)
    .await
    .expect("channel is inserted");
}

/// One near station in Warsaw and one far station in Kraków, both on the same
/// channel. The radius-limited query must return only the near one.
async fn seed_link_fixtures(pool: &PgPool) -> (Uuid, Uuid) {
    let mut tx = begin_snapshot(pool, "2026-09-30").await;
    let near = insert_station(
        &mut tx,
        StationSeed {
            business_key: "scan-near",
            station_name: "Scan Near",
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    let far = insert_station(
        &mut tx,
        StationSeed {
            business_key: "scan-far",
            station_name: "Scan Far",
            source_type: "RRL",
            lat: KRAKOW.0,
            lon: KRAKOW.1,
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_B,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        near,
        ChannelSeed {
            channel_key: "chan-near",
            freq_tx_hz: NEAR_FREQ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: 20.0,
            erp_watts: 100.0,
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        far,
        ChannelSeed {
            channel_key: "chan-far",
            freq_tx_hz: NEAR_FREQ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: 20.0,
            erp_watts: 100.0,
            last_seen: "2026-09-30",
            row_hash: HASH_B,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    (near, far)
}

async fn get(app: &axum::Router, uri: &str, jar: &CookieJar, ip: &str) -> axum::response::Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items array")
}

fn item_names(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| {
            item["station"]["station_name"]
                .as_str()
                .expect("station name")
                .to_string()
        })
        .collect()
}

fn approx(actual: f64, expected: f64, tolerance: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{label}: actual={actual}, expected={expected}, tolerance={tolerance}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn scan_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    let response = get(
        &app,
        &format!("/api/v1/scan?lat=52.2297&lon=21.0122&{SCAN_RANGE}"),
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
async fn scan_returns_near_channel_with_link_budget(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LINK,
        "scan-link-admin",
        "scan link password",
    )
    .await;
    let (near, far) = seed_link_fixtures(&state.db).await;

    // A receiver a few metres north-east of the Warsaw station.
    let receiver = (52.2298, 21.0123);
    let uri = format!(
        "/api/v1/scan?lat={}&lon={}&radius_km=10&{SCAN_RANGE}",
        receiver.0, receiver.1
    );
    let response = get(&app, &uri, &jar, IP_LINK).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_json(response).await
    );
    let body = body_json(response).await;

    assert_eq!(body["total"], 1);
    assert_eq!(body["limit"], 100);
    assert_eq!(body["offset"], 0);
    let entries = items(&body);
    assert_eq!(entries.len(), 1, "the Kraków station is outside the radius");
    let item = &entries[0];

    assert_eq!(item["station"]["id"], near.to_string());
    assert_ne!(item["station"]["id"], far.to_string());
    assert_eq!(item["station"]["station_name"], "Scan Near");
    assert_eq!(item["station"]["source_type"], "RRL");
    assert_eq!(item["channel"]["channel_key"], "chan-near");
    assert_eq!(item["channel"]["freq_tx_hz"], NEAR_FREQ);
    assert_eq!(item["channel"]["erp_dbw"], 20.0);
    assert_eq!(item["channel"]["antenna_height_agl"], 10.0);
    assert!(item["channel"]["eirp_dbm"].is_null());

    let station = Coordinate::new(WARSAW.0, WARSAW.1).expect("station coordinate");
    let receiver = Coordinate::new(receiver.0, receiver.1).expect("receiver coordinate");
    let distance_km = haversine_km(station, receiver);
    let expected_eirp = erp_dbw_to_eirp_dbm(20.0);
    let expected_path_loss = fspl_db(distance_km, NEAR_FREQ);
    let expected_received = expected_eirp - expected_path_loss;

    let actual_distance = item["distance_km"].as_f64().expect("distance_km");
    assert!(
        actual_distance > 0.0 && actual_distance < 0.1,
        "distance_km must be near zero: {actual_distance}"
    );
    approx(actual_distance, distance_km, 1e-6, "distance_km");
    approx(
        item["eirp_dbm"].as_f64().expect("eirp_dbm"),
        52.15,
        1e-6,
        "eirp_dbm",
    );
    approx(
        item["eirp_dbm"].as_f64().expect("eirp_dbm"),
        expected_eirp,
        1e-9,
        "eirp_dbm from ERP",
    );
    approx(
        item["path_loss_db"].as_f64().expect("path_loss_db"),
        expected_path_loss,
        1e-9,
        "path_loss_db",
    );
    approx(
        item["received_power_dbm"]
            .as_f64()
            .expect("received_power_dbm"),
        expected_received,
        0.1,
        "received_power_dbm",
    );
    approx(
        item["bearing_deg"].as_f64().expect("bearing_deg"),
        initial_bearing_deg(station, receiver),
        1e-6,
        "bearing_deg",
    );
    let bearing = item["bearing_deg"].as_f64().expect("bearing_deg");
    assert!(
        (0.0..90.0).contains(&bearing),
        "bearing is station-to-receiver (north-east): {bearing}"
    );
    assert_eq!(item["audibility"], "AUDIBLE");

    // A receiver exactly on the station must still produce finite numbers
    // instead of the log(0) singularity.
    let exact_uri = format!(
        "/api/v1/scan?lat={}&lon={}&radius_km=10&{SCAN_RANGE}",
        WARSAW.0, WARSAW.1
    );
    let response = get(&app, &exact_uri, &jar, IP_LINK).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let item = &items(&body)[0];
    assert_eq!(item["distance_km"], 0.0);
    assert!(
        item["path_loss_db"].as_f64().is_some_and(f64::is_finite),
        "zero distance must yield a finite path loss: {item}"
    );
    assert!(
        item["received_power_dbm"]
            .as_f64()
            .is_some_and(f64::is_finite),
        "zero distance must yield a finite received power: {item}"
    );
    assert_eq!(item["audibility"], "AUDIBLE");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn scan_audibility_tracks_distance_and_sensitivity(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LINK,
        "scan-audibility-admin",
        "scan audibility password",
    )
    .await;
    seed_link_fixtures(&state.db).await;

    // Roughly 100 km north of the Warsaw station; the station stays in range.
    let receiver = (53.1297, 21.0122);
    let base = format!(
        "/api/v1/scan?lat={}&lon={}&radius_km=200&{SCAN_RANGE}",
        receiver.0, receiver.1
    );

    let expected_received = {
        let station = Coordinate::new(WARSAW.0, WARSAW.1).expect("station coordinate");
        let receiver = Coordinate::new(receiver.0, receiver.1).expect("receiver coordinate");
        erp_dbw_to_eirp_dbm(20.0) - fspl_db(haversine_km(station, receiver), NEAR_FREQ)
    };
    assert!(
        expected_received < -60.0 && expected_received > -66.0,
        "fixture must sit inside the marginal window: {expected_received}"
    );

    for (sensitivity, expected) in [
        (-70.0, "AUDIBLE"),
        (-60.0, "MARGINAL"),
        (-50.0, "OUT_OF_RANGE"),
    ] {
        let uri = format!("{base}&sensitivity_dbm={sensitivity}");
        let response = get(&app, &uri, &jar, IP_LINK).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "sensitivity={sensitivity}"
        );
        let body = body_json(response).await;
        let item = &items(&body)[0];
        assert_eq!(
            item["audibility"], expected,
            "sensitivity={sensitivity}: {item}"
        );
        approx(
            item["received_power_dbm"]
                .as_f64()
                .expect("received_power_dbm"),
            expected_received,
            0.1,
            "received_power_dbm",
        );
    }

    // Receiver gain and feedline loss shift the received power by +2 dB.
    let uri = format!("{base}&sensitivity_dbm=-70&gain_dbi=3&loss_db=1");
    let response = get(&app, &uri, &jar, IP_LINK).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let item = &items(&body)[0];
    approx(
        item["received_power_dbm"]
            .as_f64()
            .expect("received_power_dbm"),
        expected_received + 2.0,
        0.1,
        "received_power_dbm with gain and loss",
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn scan_supports_modulation_status_and_source_type_filters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTERS,
        "scan-filter-admin",
        "scan filter password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let rrl = insert_station(
        &mut tx,
        StationSeed {
            business_key: "filter-rrl",
            station_name: "Filter RRL",
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    let broadcast = insert_station(
        &mut tx,
        StationSeed {
            business_key: "filter-broadcast",
            station_name: "Filter Broadcast",
            source_type: "BROADCAST_TV",
            lat: WARSAW.0,
            lon: WARSAW.1,
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_B,
        },
    )
    .await;
    for (station, seed) in [
        (
            rrl,
            ChannelSeed {
                channel_key: "chan-fm",
                freq_tx_hz: 145_500_000,
                modulation: "FM",
                status: "ACTIVE",
                erp_dbw: 20.0,
                erp_watts: 100.0,
                last_seen: "2026-09-30",
                row_hash: HASH_A,
            },
        ),
        (
            rrl,
            ChannelSeed {
                channel_key: "chan-dmr",
                freq_tx_hz: 145_600_000,
                modulation: "DMR",
                status: "EXPIRED",
                erp_dbw: 10.0,
                erp_watts: 10.0,
                last_seen: "2026-09-30",
                row_hash: HASH_C,
            },
        ),
        (
            broadcast,
            ChannelSeed {
                channel_key: "chan-ofdm",
                freq_tx_hz: 145_700_000,
                modulation: "OFDM",
                status: "ACTIVE",
                erp_dbw: 15.0,
                erp_watts: 31.62,
                last_seen: "2026-09-30",
                row_hash: HASH_D,
            },
        ),
    ] {
        insert_channel(&mut tx, station, seed).await;
    }
    tx.commit().await.expect("transaction commits");

    let base = format!(
        "/api/v1/scan?lat={}&lon={}&radius_km=10&{SCAN_RANGE}",
        WARSAW.0, WARSAW.1
    );

    let response = get(&app, &base, &jar, IP_FILTERS).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert_eq!(item_names(&body).len(), 3);

    for (query, expected_channels) in [
        ("modulation=FM", vec!["chan-fm"]),
        ("modulation=DMR", vec!["chan-dmr"]),
        ("status=EXPIRED", vec!["chan-dmr"]),
        ("status=ACTIVE", vec!["chan-fm", "chan-ofdm"]),
        ("source_type=BROADCAST_TV", vec!["chan-ofdm"]),
        (
            "modulation=FM&status=ACTIVE&source_type=RRL",
            vec!["chan-fm"],
        ),
        ("modulation=NFM", vec![]),
    ] {
        let response = get(&app, &format!("{base}&{query}"), &jar, IP_FILTERS).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        let channels: Vec<&str> = items(&body)
            .iter()
            .map(|item| item["channel"]["channel_key"].as_str().expect("channel"))
            .collect();
        assert_eq!(channels, expected_channels, "{query}: {body}");
        assert_eq!(body["total"], expected_channels.len() as i64, "{query}");

        for item in items(&body) {
            if query.contains("status=EXPIRED") {
                assert_eq!(item["channel"]["status"], "EXPIRED");
            }
            if query.contains("source_type=BROADCAST_TV") {
                assert_eq!(item["station"]["source_type"], "BROADCAST_TV");
            }
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn scan_as_of_uses_historical_station_and_channel_state(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "scan-history-admin",
        "scan history password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "scan-history",
            station_name: "Scan Old",
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        station,
        ChannelSeed {
            channel_key: "chan-history",
            freq_tx_hz: 145_500_000,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: 20.0,
            erp_watts: 100.0,
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-10-05").await;
    sqlx::query(
        "UPDATE stations \
         SET station_name = 'Scan New', status = 'EXPIRED', last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(station)
    .execute(&mut *tx)
    .await
    .expect("station is updated");
    sqlx::query(
        "UPDATE station_channels \
         SET freq_tx_hz = 145700000, erp_dbw = 10.0, erp_watts = 10.0, status = 'EXPIRED', \
             last_seen_snapshot = '2026-10-05' \
         WHERE station_id = $1 AND channel_key = 'chan-history'",
    )
    .bind(station)
    .execute(&mut *tx)
    .await
    .expect("channel is updated");
    tx.commit().await.expect("transaction commits");

    let base = format!(
        "/api/v1/scan?lat={}&lon={}&radius_km=10",
        WARSAW.0, WARSAW.1
    );

    // Current state: the updated frequency and a lower ERP.
    let response = get(&app, &format!("{base}&{SCAN_RANGE}"), &jar, IP_HISTORY).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    let item = &items(&body)[0];
    assert_eq!(item["station"]["station_name"], "Scan New");
    assert_eq!(item["station"]["status"], "EXPIRED");
    assert_eq!(item["channel"]["freq_tx_hz"], 145_700_000);
    assert_eq!(item["channel"]["status"], "EXPIRED");
    approx(
        item["eirp_dbm"].as_f64().expect("eirp_dbm"),
        erp_dbw_to_eirp_dbm(10.0),
        1e-9,
        "current eirp_dbm",
    );

    // Historical state on 2026-09-30: the original name, frequency and ERP.
    let response = get(
        &app,
        &format!("{base}&{SCAN_RANGE}&as_of=2026-09-30"),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    let item = &items(&body)[0];
    assert_eq!(item["station"]["station_name"], "Scan Old");
    assert_eq!(item["station"]["status"], "ACTIVE");
    assert_eq!(item["channel"]["freq_tx_hz"], 145_500_000);
    assert_eq!(item["channel"]["status"], "ACTIVE");
    approx(
        item["eirp_dbm"].as_f64().expect("eirp_dbm"),
        erp_dbw_to_eirp_dbm(20.0),
        1e-9,
        "historical eirp_dbm",
    );

    // The historical filter applies to the historical state, not the live row.
    let response = get(
        &app,
        &format!("{base}&{SCAN_RANGE}&as_of=2026-09-30&status=EXPIRED"),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(
        body["total"], 0,
        "live EXPIRED status must not leak into as_of"
    );

    // No state exists at or before this date.
    let response = get(
        &app,
        &format!("{base}&{SCAN_RANGE}&as_of=2026-09-29"),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 0);
    assert!(items(&body).is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn historical_scan_survives_live_station_deletion(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY_DELETED,
        "scan-deleted-admin",
        "scan deleted password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "scan-deleted",
            station_name: "Scan Deleted",
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        station,
        ChannelSeed {
            channel_key: "chan-deleted",
            freq_tx_hz: NEAR_FREQ,
            modulation: "FM",
            status: "ACTIVE",
            erp_dbw: 20.0,
            erp_watts: 100.0,
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    sqlx::query("DELETE FROM stations WHERE id = $1")
        .bind(station)
        .execute(&state.db)
        .await
        .expect("live station is deleted");

    let base = format!(
        "/api/v1/scan?lat={}&lon={}&radius_km=10&{SCAN_RANGE}",
        WARSAW.0, WARSAW.1
    );

    // The live scan no longer sees the deleted station.
    let response = get(&app, &base, &jar, IP_HISTORY_DELETED).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 0);
    assert!(items(&body).is_empty());

    // The historical scan reconstructs it from state history alone.
    let response = get(
        &app,
        &format!("{base}&as_of=2026-09-30"),
        &jar,
        IP_HISTORY_DELETED,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(item_names(&body), vec!["Scan Deleted"]);
    assert_eq!(items(&body)[0]["station"]["id"], station.to_string());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn scan_prefers_eirp_and_excludes_channels_without_transmit_power(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LINK,
        "scan-power-admin",
        "scan power password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "scan-power",
            station_name: "Scan Power",
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            status: "ACTIVE",
            last_seen: "2026-09-30",
            row_hash: HASH_A,
        },
    )
    .await;
    // Explicit EIRP must win over the ERP conversion.
    sqlx::query(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, modulation, modulation_source, erp_dbw, \
             erp_watts, eirp_dbm, channel_role, status, last_seen_snapshot, row_hash\
         ) VALUES (\
             $1, 'chan-eirp', 145500000, 'FM', 'SOURCE', 10.0, 10.0, 40.0, 'TX', \
             'ACTIVE', '2026-09-30', $2\
         )",
    )
    .bind(station)
    .bind(HASH_B)
    .execute(&mut *tx)
    .await
    .expect("EIRP channel is inserted");
    // Neither power column: the channel cannot be link-budgeted.
    sqlx::query(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, modulation, modulation_source, erp_dbw, \
             erp_watts, eirp_dbm, channel_role, status, last_seen_snapshot, row_hash\
         ) VALUES (\
             $1, 'chan-nolink', 145600000, 'FM', 'SOURCE', NULL, NULL, NULL, 'TX', \
             'ACTIVE', '2026-09-30', $2\
         )",
    )
    .bind(station)
    .bind(HASH_C)
    .execute(&mut *tx)
    .await
    .expect("powerless channel is inserted");
    tx.commit().await.expect("transaction commits");

    let uri = format!(
        "/api/v1/scan?lat={}&lon={}&radius_km=10&{SCAN_RANGE}",
        WARSAW.0, WARSAW.1
    );
    let response = get(&app, &uri, &jar, IP_LINK).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(
        body["total"], 1,
        "a channel with neither EIRP nor ERP is not a candidate: {body}"
    );
    let item = &items(&body)[0];
    assert_eq!(item["channel"]["channel_key"], "chan-eirp");
    assert_eq!(item["channel"]["eirp_dbm"], 40.0);
    approx(
        item["eirp_dbm"].as_f64().expect("eirp_dbm"),
        40.0,
        1e-9,
        "explicit EIRP wins over ERP",
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn scan_sorts_by_received_power_and_paginates(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PAGINATION,
        "scan-page-admin",
        "scan page password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    // Same location, so the EIRP alone decides the order.
    for (index, (name, erp_dbw)) in [("Bravo", 30.0), ("Alpha", 20.0), ("Charlie", 10.0)]
        .into_iter()
        .enumerate()
    {
        let station = insert_station(
            &mut tx,
            StationSeed {
                business_key: ["page-a", "page-b", "page-c"][index],
                station_name: name,
                source_type: "RRL",
                lat: WARSAW.0,
                lon: WARSAW.1,
                status: "ACTIVE",
                last_seen: "2026-09-30",
                row_hash: HASH_A,
            },
        )
        .await;
        insert_channel(
            &mut tx,
            station,
            ChannelSeed {
                channel_key: "chan-page",
                freq_tx_hz: NEAR_FREQ,
                modulation: "FM",
                status: "ACTIVE",
                erp_dbw,
                erp_watts: 10.0_f64.powf(erp_dbw / 10.0),
                last_seen: "2026-09-30",
                row_hash: HASH_A,
            },
        )
        .await;
    }
    tx.commit().await.expect("transaction commits");

    let base = format!(
        "/api/v1/scan?lat={}&lon={}&radius_km=10&{SCAN_RANGE}",
        WARSAW.0, WARSAW.1
    );

    let response = get(&app, &base, &jar, IP_PAGINATION).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 100);
    assert_eq!(body["offset"], 0);
    assert_eq!(item_names(&body), vec!["Bravo", "Alpha", "Charlie"]);
    let powers: Vec<f64> = items(&body)
        .iter()
        .map(|item| item["received_power_dbm"].as_f64().expect("power"))
        .collect();
    assert!(
        powers.windows(2).all(|pair| pair[0] > pair[1]),
        "received power must sort descending: {powers:?}"
    );

    let response = get(
        &app,
        &format!("{base}&limit=2&offset=1"),
        &jar,
        IP_PAGINATION,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 2);
    assert_eq!(body["offset"], 1);
    assert_eq!(item_names(&body), vec!["Alpha", "Charlie"]);

    let response = get(
        &app,
        &format!("{base}&limit=1&offset=5"),
        &jar,
        IP_PAGINATION,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert_eq!(body["offset"], 5);
    assert!(items(&body).is_empty());

    let response = get(&app, &format!("{base}&limit=5000"), &jar, IP_PAGINATION).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["limit"], 1000);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn scan_validates_parameters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "scan-validation-admin",
        "scan validation password",
    )
    .await;

    for (query, status, code) in [
        (
            SCAN_RANGE.to_string(),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            format!("lat=91&lon=21.0122&{SCAN_RANGE}"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            format!("lat=52.2297&lon=181&{SCAN_RANGE}"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            format!("lat=52.2297&lon=21.0122&radius_km=0&{SCAN_RANGE}"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            format!("lat=52.2297&lon=21.0122&radius_km=-5&{SCAN_RANGE}"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "lat=52.2297&lon=21.0122&freq_min_hz=146000000&freq_max_hz=145000000".to_string(),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "lat=52.2297&lon=21.0122&freq_min_hz=-1".to_string(),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            format!("lat=52.2297&lon=21.0122&{SCAN_RANGE}&sensitivity_dbm=NaN"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            format!("lat=52.2297&lon=21.0122&{SCAN_RANGE}&as_of=2025-12-31"),
            StatusCode::UNPROCESSABLE_ENTITY,
            "unprocessable",
        ),
        (
            format!("lat=52.2297&lon=21.0122&{SCAN_RANGE}&as_of=not-a-date"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
    ] {
        let response = get(&app, &format!("/api/v1/scan?{query}"), &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), status, "{query}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], code, "{query}: {body}");
    }
}
