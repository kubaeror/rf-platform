//! CHIRP export endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!  REDIS_URL=redis://127.0.0.1:6379 \
//!  cargo test -p api-server --test chirp -- --ignored`

mod common;

use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, body_text, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "203.0.113.100";
const IP_EXPORT: &str = "203.0.113.101";
const IP_FILTERS: &str = "203.0.113.102";
const IP_HISTORY: &str = "203.0.113.103";
const IP_VALIDATION: &str = "203.0.113.104";
const IP_NAMES: &str = "203.0.113.105";
const IP_RADIUS: &str = "203.0.113.106";
const IP_CHANNEL_FILTERS: &str = "203.0.113.107";
const IP_RADIUS_VALIDATION: &str = "203.0.113.108";

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const HASH_D: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

const WARSAW: (f64, f64) = (52.2297, 21.0122);
const KRAKOW: (f64, f64) = (50.0647, 19.9445);

const HEADER: &str = "Location,Name,Frequency,Duplex,Offset,Tone,rToneFreq,cToneFreq,\
DtcsCode,DtcsPolarity,Mode,TStep,Skip,Comment,URCALL,RPT1CALL,RPT2CALL,DVCODE";

struct StationSeed<'a> {
    business_key: &'a str,
    station_name: Option<&'a str>,
    callsign: Option<&'a str>,
    source_type: &'a str,
    lat: f64,
    lon: f64,
    location_name: Option<&'a str>,
    row_hash: &'a str,
}

struct ChannelSeed<'a> {
    channel_key: &'a str,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    modulation: &'a str,
    channel_role: &'a str,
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
             business_key, source_type, station_name, callsign, station_kind, location, \
             location_name, location_precision, status, last_seen_snapshot, data_quality, \
             row_hash\
         ) VALUES (\
             $1, $2, $3, $4, 'FB', \
             ST_SetSRID(ST_MakePoint($5, $6), 4326)::geography, $7, 'EXACT', 'ACTIVE', \
             '2026-09-30', 'HIGH', $8\
         ) RETURNING id",
    )
    .bind(seed.business_key)
    .bind(seed.source_type)
    .bind(seed.station_name)
    .bind(seed.callsign)
    .bind(seed.lon)
    .bind(seed.lat)
    .bind(seed.location_name)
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
             $1, $2, $3, $4, 12500, '11K0F3E', $5, false, 'SOURCE', 20.0, 100.0, NULL, 10.0, \
             90.0, 3.0, 'V', $6, 'ACTIVE', '2026-01-01', '2027-01-01', '2026-09-30', $7\
         )",
    )
    .bind(station_id)
    .bind(seed.channel_key)
    .bind(seed.freq_tx_hz)
    .bind(seed.freq_rx_hz)
    .bind(seed.modulation)
    .bind(seed.channel_role)
    .bind(seed.row_hash)
    .execute(&mut **tx)
    .await
    .expect("channel is inserted");
}

/// Two stations. Alpha has a repeater channel (`rx` above `tx`) and an RX-only
/// channel; Bravo has a link channel (`rx` below `tx`), a simplex broadcast
/// channel, and an RX-only channel.
async fn seed_export_fixture(pool: &PgPool) -> (Uuid, Uuid) {
    let mut tx = begin_snapshot(pool, "2026-09-30").await;
    let alpha = insert_station(
        &mut tx,
        StationSeed {
            business_key: "chirp-alpha",
            station_name: Some("Alpha, Repeater"),
            callsign: None,
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            location_name: Some("Warszawa"),
            row_hash: HASH_A,
        },
    )
    .await;
    let bravo = insert_station(
        &mut tx,
        StationSeed {
            business_key: "chirp-bravo",
            station_name: Some("Bravo"),
            callsign: None,
            source_type: "BROADCAST_TV",
            lat: KRAKOW.0,
            lon: KRAKOW.1,
            location_name: None,
            row_hash: HASH_B,
        },
    )
    .await;

    insert_channel(
        &mut tx,
        alpha,
        ChannelSeed {
            channel_key: "chan-alpha-tx",
            freq_tx_hz: 145_500_000,
            freq_rx_hz: Some(145_600_000),
            modulation: "FM",
            channel_role: "TX",
            row_hash: HASH_A,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        alpha,
        ChannelSeed {
            channel_key: "chan-alpha-rx",
            freq_tx_hz: 145_700_000,
            freq_rx_hz: None,
            modulation: "FM",
            channel_role: "RX",
            row_hash: HASH_C,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        bravo,
        ChannelSeed {
            channel_key: "chan-bravo-link",
            freq_tx_hz: 145_900_000,
            freq_rx_hz: Some(145_300_000),
            modulation: "ssb",
            channel_role: "LINK",
            row_hash: HASH_B,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        bravo,
        ChannelSeed {
            channel_key: "chan-bravo-broadcast",
            freq_tx_hz: 146_100_000,
            freq_rx_hz: None,
            modulation: "am",
            channel_role: "BROADCAST",
            row_hash: HASH_D,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        bravo,
        ChannelSeed {
            channel_key: "chan-bravo-rx",
            freq_tx_hz: 146_300_000,
            freq_rx_hz: None,
            modulation: "FM",
            channel_role: "RX",
            row_hash: HASH_A,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    (alpha, bravo)
}

async fn get(app: &axum::Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

/// Parse the CSV body into records, header included.
fn parse_csv(body: &str) -> Vec<Vec<String>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(body.as_bytes());
    reader
        .records()
        .map(|record| {
            record
                .expect("csv record")
                .iter()
                .map(str::to_string)
                .collect()
        })
        .collect()
}

fn rows(body: &str) -> Vec<Vec<String>> {
    let mut records = parse_csv(body);
    assert!(!records.is_empty(), "CSV must contain a header: {body:?}");
    records.remove(0);
    records
}

fn header_value<'a>(response: &'a Response, name: &axum::http::HeaderName) -> &'a str {
    response
        .headers()
        .get(name)
        .unwrap_or_else(|| panic!("missing header {name}"))
        .to_str()
        .expect("header is ASCII")
}

fn expected_filename(date: &str) -> String {
    format!("attachment; filename=\"rf-chirp-{date}.csv\"")
}

fn today() -> String {
    chrono::Utc::now().format("%Y%m%d").to_string()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    let response = get(
        &app,
        &format!("/api/v1/export/chirp?station_ids={}", Uuid::nil()),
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
async fn chirp_export_writes_one_row_per_tx_channel(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_EXPORT,
        "chirp-export-admin",
        "chirp export password",
    )
    .await;
    let (alpha, _) = seed_export_fixture(&state.db).await;

    let response = get(
        &app,
        &format!("/api/v1/export/chirp?station_ids={alpha}"),
        &jar,
        IP_EXPORT,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );

    assert_eq!(
        header_value(&response, &CONTENT_TYPE),
        "text/csv; charset=utf-8"
    );
    assert_eq!(
        header_value(&response, &CONTENT_DISPOSITION),
        expected_filename(&today())
    );

    let body = body_text(response).await;
    assert_eq!(
        body.lines().next().expect("header line"),
        HEADER,
        "exact CHIRP header"
    );

    // Only the single TX channel of the requested station is exported.
    let entries = rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    assert_eq!(
        entries[0],
        vec![
            "1".to_string(),
            "Alpha, Repeater".to_string(),
            "145.500000".to_string(),
            "+".to_string(),
            "0.100000".to_string(),
            String::new(),
            "88.5".to_string(),
            "88.5".to_string(),
            "023".to_string(),
            "NN".to_string(),
            "FM".to_string(),
            "5.00".to_string(),
            String::new(),
            "RRL; Warszawa".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ],
        "one row per TX channel with CHIRP defaults"
    );

    // A name with a comma and a comment with a semicolon are quoted.
    assert!(
        body.contains("\"Alpha, Repeater\""),
        "comma names must be quoted: {body:?}"
    );
    assert!(
        body.contains("\"RRL; Warszawa\""),
        "semicolon comments must be quoted: {body:?}"
    );
    assert!(
        !body.contains("145.700000"),
        "RX-only channels must be excluded: {body:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_orders_rows_and_maps_duplex_offset_and_mode(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_EXPORT,
        "chirp-order-admin",
        "chirp order password",
    )
    .await;
    let (alpha, bravo) = seed_export_fixture(&state.db).await;

    let response = get(
        &app,
        &format!("/api/v1/export/chirp?station_ids={alpha},{bravo}"),
        &jar,
        IP_EXPORT,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );

    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 3, "{body:?}");

    // Station name, then frequency ascending; locations are 1..N.
    assert_eq!(entries[0][0], "1");
    assert_eq!(entries[0][1], "Alpha, Repeater");
    assert_eq!(entries[0][2], "145.500000");
    assert_eq!(entries[0][3], "+");
    assert_eq!(entries[0][4], "0.100000");
    assert_eq!(entries[0][10], "FM");

    assert_eq!(entries[1][0], "2");
    assert_eq!(entries[1][1], "Bravo");
    assert_eq!(entries[1][2], "145.900000");
    assert_eq!(entries[1][3], "-");
    assert_eq!(entries[1][4], "0.600000");
    assert_eq!(entries[1][10], "USB", "SSB maps to USB");
    assert_eq!(
        entries[1][13], "BROADCAST_TV; ",
        "a null location name leaves an empty tail"
    );

    assert_eq!(entries[2][0], "3");
    assert_eq!(entries[2][2], "146.100000");
    assert_eq!(entries[2][3], "", "simplex has no duplex direction");
    assert_eq!(entries[2][4], "", "simplex has no offset");
    assert_eq!(entries[2][10], "AM");
    assert_eq!(entries[2][13], "BROADCAST_TV; ");

    // RX channels are excluded, even for the same stations.
    assert!(!body.contains("145.700000"), "{body:?}");
    assert!(!body.contains("146.300000"), "{body:?}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_falls_back_to_callsign_then_station_id(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_NAMES,
        "chirp-name-admin",
        "chirp name password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let callsign_station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "chirp-callsign",
            station_name: None,
            callsign: Some("SP5XYZ"),
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            location_name: None,
            row_hash: HASH_A,
        },
    )
    .await;
    let unnamed_station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "chirp-unnamed",
            station_name: None,
            callsign: None,
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            location_name: None,
            row_hash: HASH_B,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        callsign_station,
        ChannelSeed {
            channel_key: "chan-callsign",
            freq_tx_hz: 145_500_000,
            freq_rx_hz: None,
            modulation: "FM",
            channel_role: "TX",
            row_hash: HASH_A,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        unnamed_station,
        ChannelSeed {
            channel_key: "chan-unnamed",
            freq_tx_hz: 145_600_000,
            freq_rx_hz: None,
            modulation: "FM",
            channel_role: "TX",
            row_hash: HASH_B,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let response = get(&app, "/api/v1/export/chirp", &jar, IP_NAMES).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 2, "{body:?}");

    let names: Vec<&str> = entries.iter().map(|row| row[1].as_str()).collect();
    assert_eq!(
        names,
        vec![
            "SP5XYZ",
            &format!("station-{}", &unnamed_station.to_string()[..8]),
        ],
        "callsign then a short station id: {body:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_filters_by_bbox_frequency_and_limit(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTERS,
        "chirp-filter-admin",
        "chirp filter password",
    )
    .await;
    let (_alpha, bravo) = seed_export_fixture(&state.db).await;

    // A bbox around Warsaw keeps only Alpha's TX channel.
    let response = get(
        &app,
        "/api/v1/export/chirp?bbox=21.0,52.2,21.1,52.3",
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    assert_eq!(entries[0][1], "Alpha, Repeater");
    assert_eq!(entries[0][2], "145.500000");

    // A frequency window keeps only Bravo's 145.9 MHz link channel.
    let response = get(
        &app,
        "/api/v1/export/chirp?freq_min_hz=145850000&freq_max_hz=146000000",
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    assert_eq!(entries[0][1], "Bravo");
    assert_eq!(entries[0][2], "145.900000");

    // A bbox and a frequency window compose.
    let response = get(
        &app,
        &format!(
            "/api/v1/export/chirp?bbox=19.9,50.0,20.1,50.1&freq_min_hz=145850000&freq_max_hz=146000000&station_ids={bravo}"
        ),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    assert_eq!(entries[0][2], "145.900000");

    // limit applies after filtering and locations restart at 1.
    let response = get(&app, "/api/v1/export/chirp?limit=2", &jar, IP_FILTERS).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 2, "{body:?}");
    assert_eq!(entries[0][0], "1");
    assert_eq!(entries[0][1], "Alpha, Repeater");
    assert_eq!(entries[1][0], "2");
    assert_eq!(entries[1][1], "Bravo");

    // The maximum accepted limit is 5000.
    let response = get(&app, "/api/v1/export/chirp?limit=5000", &jar, IP_FILTERS).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(rows(&body_text(response).await).len(), 3);

    // An unknown station id produces a header-only document.
    let response = get(
        &app,
        &format!("/api/v1/export/chirp?station_ids={}", Uuid::new_v4()),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    assert_eq!(
        body.lines().next().expect("header line"),
        HEADER,
        "{body:?}"
    );
    assert!(rows(&body).is_empty(), "{body:?}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_as_of_uses_historical_channels(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "chirp-history-admin",
        "chirp history password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "chirp-history",
            station_name: Some("Chirp Old"),
            callsign: None,
            source_type: "RRL",
            lat: WARSAW.0,
            lon: WARSAW.1,
            location_name: Some("Stare"),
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
            freq_rx_hz: Some(145_600_000),
            modulation: "FM",
            channel_role: "TX",
            row_hash: HASH_A,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-10-05").await;
    sqlx::query(
        "UPDATE stations \
         SET station_name = 'Chirp New', location_name = 'Nowe', \
             last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(station)
    .execute(&mut *tx)
    .await
    .expect("station is updated");
    sqlx::query(
        "UPDATE station_channels \
         SET freq_tx_hz = 145700000, freq_rx_hz = 145800000, modulation = 'AM', \
             last_seen_snapshot = '2026-10-05' \
         WHERE station_id = $1 AND channel_key = 'chan-history'",
    )
    .bind(station)
    .execute(&mut *tx)
    .await
    .expect("channel is updated");
    tx.commit().await.expect("transaction commits");

    // Current state.
    let response = get(
        &app,
        &format!("/api/v1/export/chirp?station_ids={station}"),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    assert_eq!(entries[0][1], "Chirp New");
    assert_eq!(entries[0][2], "145.700000");
    assert_eq!(entries[0][3], "+");
    assert_eq!(entries[0][4], "0.100000");
    assert_eq!(entries[0][10], "AM");
    assert_eq!(entries[0][13], "RRL; Nowe");

    // Historical state on 2026-09-30.
    let response = get(
        &app,
        &format!("/api/v1/export/chirp?station_ids={station}&as_of=2026-09-30"),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, &CONTENT_DISPOSITION),
        expected_filename("20260930")
    );
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    assert_eq!(entries[0][1], "Chirp Old");
    assert_eq!(entries[0][2], "145.500000");
    assert_eq!(entries[0][3], "+");
    assert_eq!(entries[0][4], "0.100000");
    assert_eq!(entries[0][10], "FM");
    assert_eq!(entries[0][13], "RRL; Stare");

    // No state exists at or before this date.
    let response = get(
        &app,
        &format!("/api/v1/export/chirp?station_ids={station}&as_of=2026-09-29"),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    assert!(rows(&body).is_empty(), "{body:?}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_validates_parameters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "chirp-validation-admin",
        "chirp validation password",
    )
    .await;
    let (alpha, _) = seed_export_fixture(&state.db).await;

    for (label, uri, status, code) in [
        (
            "limit above the maximum",
            "/api/v1/export/chirp?limit=5001".to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("unprocessable"),
        ),
        (
            "zero limit",
            "/api/v1/export/chirp?limit=0".to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("unprocessable"),
        ),
        (
            "non-numeric limit",
            "/api/v1/export/chirp?limit=abc".to_string(),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            "invalid station id",
            "/api/v1/export/chirp?station_ids=not-a-uuid".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "as_of before the minimum",
            "/api/v1/export/chirp?as_of=2025-12-31".to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("unprocessable"),
        ),
        (
            "invalid as_of",
            "/api/v1/export/chirp?as_of=not-a-date".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "incomplete bbox",
            "/api/v1/export/chirp?bbox=1,2,3".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "inverted bbox",
            "/api/v1/export/chirp?bbox=21,52,20,53".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "negative frequency",
            "/api/v1/export/chirp?freq_min_hz=-1".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "inverted frequency range",
            "/api/v1/export/chirp?freq_min_hz=146000000&freq_max_hz=145000000".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), status, "{label}: {uri}");
        if let Some(code) = code {
            let body = body_json(response).await;
            assert_eq!(body["error"]["code"], code, "{label}: {body}");
        }
    }

    // The boundary limit and an explicit station selection are accepted.
    let response = get(
        &app,
        &format!("/api/v1/export/chirp?limit=1&station_ids={alpha}"),
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_filters_by_radius(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RADIUS,
        "chirp-radius-admin",
        "chirp radius password",
    )
    .await;
    seed_export_fixture(&state.db).await;

    // A 10 km radius around Warsaw keeps Alpha; Krakow is ~250 km away.
    let response = get(
        &app,
        &format!(
            "/api/v1/export/chirp?lat={}&lon={}&radius_km=10",
            WARSAW.0, WARSAW.1
        ),
        &jar,
        IP_RADIUS,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    assert_eq!(entries[0][1], "Alpha, Repeater");
    assert_eq!(entries[0][2], "145.500000");
    assert!(
        !body.contains("Bravo"),
        "the far station must be excluded: {body:?}"
    );

    // The maximum radius reaches Krakow and exports Bravo's two TX channels.
    let response = get(
        &app,
        &format!(
            "/api/v1/export/chirp?lat={}&lon={}&radius_km=500",
            WARSAW.0, WARSAW.1
        ),
        &jar,
        IP_RADIUS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let entries = rows(&body);
    let frequencies: Vec<&str> = entries.iter().map(|row| row[2].as_str()).collect();
    assert_eq!(
        frequencies,
        vec!["145.500000", "145.900000", "146.100000"],
        "{body:?}"
    );

    // Historical exports apply the same radius filter.
    let response = get(
        &app,
        &format!(
            "/api/v1/export/chirp?lat={}&lon={}&radius_km=10&as_of=2026-09-30",
            WARSAW.0, WARSAW.1
        ),
        &jar,
        IP_RADIUS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let entries = rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    assert_eq!(entries[0][1], "Alpha, Repeater");
    assert!(
        !body.contains("Bravo"),
        "the far station must be excluded: {body:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_filters_by_channel_and_station_fields(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CHANNEL_FILTERS,
        "chirp-channel-filter-admin",
        "chirp channel filter password",
    )
    .await;
    seed_export_fixture(&state.db).await;

    // Expire Bravo's broadcast channel in a later snapshot so the current and
    // historical reads disagree about its status.
    let mut tx = begin_snapshot(&state.db, "2026-10-01").await;
    sqlx::query(
        "UPDATE station_channels \
         SET status = 'EXPIRED', last_seen_snapshot = '2026-10-01' \
         WHERE channel_key = 'chan-bravo-broadcast'",
    )
    .execute(&mut *tx)
    .await
    .expect("channel status is updated");
    tx.commit().await.expect("transaction commits");

    for (query, expected) in [
        ("modulation=FM", vec!["145.500000"]),
        ("modulation=am", vec!["146.100000"]),
        ("modulation=ssb", vec!["145.900000"]),
        ("status=ACTIVE", vec!["145.500000", "145.900000"]),
        ("status=EXPIRED", vec!["146.100000"]),
        ("source_type=BROADCAST_TV", vec!["145.900000", "146.100000"]),
        ("source_type=RRL", vec!["145.500000"]),
        ("modulation=FM&source_type=RRL", vec!["145.500000"]),
        ("modulation=NFM", vec![]),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/export/chirp?{query}"),
            &jar,
            IP_CHANNEL_FILTERS,
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{query}: {}",
            body_text(response).await
        );
        let body = body_text(response).await;
        let entries = rows(&body);
        let frequencies: Vec<&str> = entries.iter().map(|row| row[2].as_str()).collect();
        assert_eq!(frequencies, expected, "{query}: {body:?}");
    }

    // Historical reads filter on the historical channel state.
    for (query, expected) in [
        ("as_of=2026-09-30&modulation=FM", vec!["145.500000"]),
        (
            "as_of=2026-09-30&source_type=BROADCAST_TV",
            vec!["145.900000", "146.100000"],
        ),
        (
            "as_of=2026-09-30&status=ACTIVE",
            vec!["145.500000", "145.900000", "146.100000"],
        ),
        ("as_of=2026-09-30&status=EXPIRED", vec![]),
        ("as_of=2026-10-01&status=EXPIRED", vec!["146.100000"]),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/export/chirp?{query}"),
            &jar,
            IP_CHANNEL_FILTERS,
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{query}: {}",
            body_text(response).await
        );
        let body = body_text(response).await;
        let entries = rows(&body);
        let frequencies: Vec<&str> = entries.iter().map(|row| row[2].as_str()).collect();
        assert_eq!(frequencies, expected, "{query}: {body:?}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn chirp_export_rejects_partial_radius(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RADIUS_VALIDATION,
        "chirp-radius-validation-admin",
        "chirp radius validation password",
    )
    .await;

    for (label, query) in [
        ("lat only", "lat=52.2297"),
        ("lon only", "lon=21.0122"),
        ("radius only", "radius_km=10"),
        ("lat and lon", "lat=52.2297&lon=21.0122"),
        ("lat and radius", "lat=52.2297&radius_km=10"),
        ("lon and radius", "lon=21.0122&radius_km=10"),
        ("zero radius", "lat=52.2297&lon=21.0122&radius_km=0"),
        ("negative radius", "lat=52.2297&lon=21.0122&radius_km=-5"),
        (
            "radius above the maximum",
            "lat=52.2297&lon=21.0122&radius_km=501",
        ),
        ("non-finite radius", "lat=52.2297&lon=21.0122&radius_km=NaN"),
        ("latitude out of range", "lat=91&lon=21.0122&radius_km=10"),
        ("longitude out of range", "lat=52.2297&lon=181&radius_km=10"),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/export/chirp?{query}"),
            &jar,
            IP_RADIUS_VALIDATION,
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{label}: {query}"
        );
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{label}: {body}");
    }

    // The complete group at the maximum radius is accepted.
    let response = get(
        &app,
        "/api/v1/export/chirp?lat=52.2297&lon=21.0122&radius_km=500",
        &jar,
        IP_RADIUS_VALIDATION,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
}
