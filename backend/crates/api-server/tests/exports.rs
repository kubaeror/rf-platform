//! Station and repeater export endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!  REDIS_URL=redis://127.0.0.1:6379 \
//!  cargo test -p api-server --test exports -- --ignored`

mod common;

use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderName, Method, StatusCode};
use axum::response::Response;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, body_text, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "203.0.113.150";
const IP_FORMATS: &str = "203.0.113.151";
const IP_STATION_CSV: &str = "203.0.113.152";
const IP_STATION_JSON: &str = "203.0.113.153";
const IP_STATION_XML: &str = "203.0.113.154";
const IP_REPEATERS: &str = "203.0.113.155";
const IP_REPEATER_GATE: &str = "203.0.113.156";
const IP_HISTORY: &str = "203.0.113.157";
const IP_FILTERS: &str = "203.0.113.158";
const IP_VALIDATION: &str = "203.0.113.159";
const IP_NAMES: &str = "203.0.113.160";

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const HASH_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const HASH_D: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

const WARSAW: (f64, f64) = (52.2297, 21.0122);
const KRAKOW: (f64, f64) = (50.0647, 19.9445);

const STATION_HEADER: &str = "id,station_name,callsign,station_kind,network_type,\
source_type,status,lat,lon,location_name,location_precision,teryt_code,valid_to,data_quality";

const REPEATER_HEADER: &str = "id,callsign,name,source_type,freq_tx_hz,freq_rx_hz,mode,\
status,lat,lon,location_name,last_seen_at";

const RAW_STATION_SECRET: &str = "station raw payload must not leak";
const RAW_REPEATER_SECRET: &str = "repeater raw payload must not leak";
const STATION_SOURCE_FILE: &str = "secret-station-source.xlsx";
const STATION_SOURCE_URL: &str = "https://secret-station.example/source.xlsx";
const OPERATOR_NAME: &str = "Secret Operator Sp. z o.o.";
const OPERATOR_NIP: &str = "1234567890";
const REPEATER_DESCRIPTION: &str = "repeater description secret";
const REPEATER_WEBSITE: &str = "https://secret-repeater.example/private";

const STATION_ALLOWED_PROPERTIES: &[&str] = &[
    "id",
    "station_name",
    "callsign",
    "station_kind",
    "network_type",
    "source_type",
    "status",
    "lat",
    "lon",
    "location_name",
    "location_precision",
    "teryt_code",
    "valid_to",
    "data_quality",
];

const REPEATER_ALLOWED_PROPERTIES: &[&str] = &[
    "id",
    "callsign",
    "name",
    "source_type",
    "freq_tx_hz",
    "freq_rx_hz",
    "mode",
    "status",
    "lat",
    "lon",
    "location_name",
    "last_seen_at",
];

struct StationSeed<'a> {
    business_key: &'a str,
    source_type: &'a str,
    station_name: Option<&'a str>,
    callsign: Option<&'a str>,
    station_kind: &'a str,
    network_type: Option<&'a str>,
    location: Option<(f64, f64)>,
    location_name: Option<&'a str>,
    location_precision: &'a str,
    teryt_code: Option<&'a str>,
    status: &'a str,
    valid_to: Option<&'a str>,
    data_quality: &'a str,
    row_hash: &'a str,
    source_file: Option<&'a str>,
    source_url: Option<&'a str>,
    operator_id: Option<i32>,
}

impl<'a> StationSeed<'a> {
    fn alpha(operator_id: Option<i32>) -> Self {
        Self {
            business_key: "export-alpha",
            source_type: "RRL",
            station_name: Some("Alpha, \"Quoted\" & <Name>"),
            callsign: Some("SP5ABC"),
            station_kind: "FB",
            network_type: Some("FM"),
            location: Some(WARSAW),
            location_name: Some("Warszawa, \"Centrum\""),
            location_precision: "EXACT",
            teryt_code: Some("146501"),
            status: "ACTIVE",
            valid_to: Some("2027-01-01"),
            data_quality: "HIGH",
            row_hash: HASH_A,
            source_file: Some(STATION_SOURCE_FILE),
            source_url: Some(STATION_SOURCE_URL),
            operator_id,
        }
    }

    fn beta() -> Self {
        Self {
            business_key: "export-beta",
            source_type: "BROADCAST_TV",
            station_name: Some("Beta TV"),
            callsign: None,
            station_kind: "BROADCAST",
            network_type: Some("DVB-T"),
            location: Some(KRAKOW),
            location_name: Some("Kraków"),
            location_precision: "EXACT",
            teryt_code: Some("126101"),
            status: "ACTIVE",
            valid_to: Some("2026-12-31"),
            data_quality: "MEDIUM",
            row_hash: HASH_B,
            source_file: Some(STATION_SOURCE_FILE),
            source_url: Some(STATION_SOURCE_URL),
            operator_id: None,
        }
    }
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
             business_key, source_type, station_name, callsign, station_kind, network_type, \
             location, location_name, location_precision, teryt_code, status, valid_from, \
             valid_to, first_seen_snapshot, last_seen_snapshot, data_quality, \
             occurrence_count, source_dataset, source_file, source_url, source_license, \
             retrieved_at, operator_id, row_hash\
         ) VALUES (\
             $1, $2, $3, $4, $5, $6, \
             CASE WHEN $7::float8 IS NULL OR $8::float8 IS NULL THEN NULL \
                  ELSE ST_SetSRID(ST_MakePoint($8::float8, $7::float8), 4326)::geography \
             END, \
             $9, $10::location_precision, $11, $12::station_status, '2026-01-01', \
             $13::date, '2026-09-01', '2026-09-30', $14::data_quality, 1, '1070', \
             $15, $16, 'CC BY 4.0', now(), $17, $18\
         ) RETURNING id",
    )
    .bind(seed.business_key)
    .bind(seed.source_type)
    .bind(seed.station_name)
    .bind(seed.callsign)
    .bind(seed.station_kind)
    .bind(seed.network_type)
    .bind(seed.location.map(|point| point.0))
    .bind(seed.location.map(|point| point.1))
    .bind(seed.location_name)
    .bind(seed.location_precision)
    .bind(seed.teryt_code)
    .bind(seed.status)
    .bind(seed.valid_to)
    .bind(seed.data_quality)
    .bind(seed.source_file)
    .bind(seed.source_url)
    .bind(seed.operator_id)
    .bind(seed.row_hash)
    .fetch_one(&mut **tx)
    .await
    .expect("station is inserted")
}

async fn insert_channel(
    tx: &mut Transaction<'_, Postgres>,
    station_id: Uuid,
    channel_key: &str,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    channel_role: &str,
    row_hash: &str,
) {
    sqlx::query(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, freq_rx_hz, modulation, channel_role, \
             status, last_seen_snapshot, row_hash\
         ) VALUES ($1, $2, $3, $4, 'FM', $5, 'ACTIVE', '2026-09-30', $6)",
    )
    .bind(station_id)
    .bind(channel_key)
    .bind(freq_tx_hz)
    .bind(freq_rx_hz)
    .bind(channel_role)
    .bind(row_hash)
    .execute(&mut **tx)
    .await
    .expect("channel is inserted");
}

/// Seeds two stations with a TX and an RX channel and a raw provenance secret.
async fn seed_station_fixture(pool: &PgPool) -> (Uuid, Uuid) {
    let operator_id: i32 = sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name, nip) \
         VALUES ($1, 'secret operator', $2) RETURNING id",
    )
    .bind(OPERATOR_NAME)
    .bind(OPERATOR_NIP)
    .fetch_one(pool)
    .await
    .expect("operator is inserted");

    let mut tx = begin_snapshot(pool, "2026-09-30").await;
    let alpha = insert_station(&mut tx, StationSeed::alpha(Some(operator_id))).await;
    let beta = insert_station(&mut tx, StationSeed::beta()).await;

    insert_channel(
        &mut tx,
        alpha,
        "chan-alpha-tx",
        145_500_000,
        Some(145_600_000),
        "TX",
        HASH_A,
    )
    .await;
    insert_channel(
        &mut tx,
        alpha,
        "chan-alpha-rx",
        145_700_000,
        None,
        "RX",
        HASH_C,
    )
    .await;
    insert_channel(
        &mut tx,
        beta,
        "chan-beta-tx",
        146_100_000,
        None,
        "BROADCAST",
        HASH_B,
    )
    .await;

    sqlx::query(
        "INSERT INTO station_sources (\
             station_id, source_type, source_record_id, source_dataset, source_file, \
             source_url, source_license, retrieved_at, raw, row_hash, occurrence_count\
         ) VALUES (\
             $1, 'RRL', 'RRL/1', '1070', $2, $3, 'CC BY 4.0', now(), \
             jsonb_build_object('secret', $4), $5, 1\
         )",
    )
    .bind(alpha)
    .bind(STATION_SOURCE_FILE)
    .bind(STATION_SOURCE_URL)
    .bind(RAW_STATION_SECRET)
    .bind(HASH_D)
    .execute(&mut *tx)
    .await
    .expect("station source is inserted");

    tx.commit().await.expect("transaction commits");
    (alpha, beta)
}

struct RepeaterSeed<'a> {
    source_type: &'a str,
    source_id: &'a str,
    callsign: Option<&'a str>,
    name: &'a str,
    location: (f64, f64),
    location_name: &'a str,
    freq_tx_hz: i64,
    freq_rx_hz: i64,
    mode: &'a str,
    row_hash: &'a str,
}

async fn insert_repeater(pool: &PgPool, seed: RepeaterSeed<'_>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO live_repeaters (\
             source_type, source_id, callsign, name, repeater_kind, location, location_name, \
             freq_tx_hz, freq_rx_hz, color_code, ctcss_tenths_hz, mode, status, description, \
             website, last_seen_at, last_changed_at, raw, row_hash\
         ) VALUES (\
             $1, $2, $3, $4, 'REPEATER', \
             ST_SetSRID(ST_MakePoint($5::float8, $6::float8), 4326)::geography, $7, \
             $8, $9, 1, 885, $10, 'ONLINE', $11, $12, \
             now() - interval '5 minutes', now() - interval '1 hour', \
             jsonb_build_object('secret', $13), $14\
         ) RETURNING id",
    )
    .bind(seed.source_type)
    .bind(seed.source_id)
    .bind(seed.callsign)
    .bind(seed.name)
    .bind(seed.location.1)
    .bind(seed.location.0)
    .bind(seed.location_name)
    .bind(seed.freq_tx_hz)
    .bind(seed.freq_rx_hz)
    .bind(seed.mode)
    .bind(REPEATER_DESCRIPTION)
    .bind(REPEATER_WEBSITE)
    .bind(RAW_REPEATER_SECRET)
    .bind(seed.row_hash)
    .fetch_one(pool)
    .await
    .expect("live repeater is inserted")
}

async fn seed_repeater_fixture(pool: &PgPool) -> (Uuid, Uuid) {
    let brandmeister = insert_repeater(
        pool,
        RepeaterSeed {
            source_type: "BRANDMEISTER",
            source_id: "BM-secret-id",
            callsign: Some("SP5ABC"),
            name: "Warsaw, \"DMR\" & <Net>",
            location: WARSAW,
            location_name: "Warszawa",
            freq_tx_hz: 439_000_000,
            freq_rx_hz: 431_000_000,
            mode: "DMR",
            row_hash: HASH_A,
        },
    )
    .await;
    let fm_poland = insert_repeater(
        pool,
        RepeaterSeed {
            source_type: "FM_POLAND",
            source_id: "FM-secret-id",
            callsign: Some("SR5XYZ"),
            name: "FM Poland Repeater",
            location: KRAKOW,
            location_name: "Kraków",
            freq_tx_hz: 145_600_000,
            freq_rx_hz: 145_000_000,
            mode: "FM",
            row_hash: HASH_B,
        },
    )
    .await;
    (brandmeister, fm_poland)
}

async fn get(app: &axum::Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn admin_jar(
    state: &api_server::AppState,
    app: &axum::Router,
    ip: &str,
    username: &str,
) -> CookieJar {
    let (jar, _) =
        login_as_admin(&state.db, state, app, ip, username, "export test password").await;
    jar
}

fn header_value<'a>(response: &'a Response, name: &HeaderName) -> &'a str {
    response
        .headers()
        .get(name)
        .unwrap_or_else(|| panic!("missing header {name}"))
        .to_str()
        .expect("header is ASCII")
}

fn today() -> String {
    chrono::Utc::now().format("%Y%m%d").to_string()
}

fn assert_export_headers(response: &Response, content_type: &str, filename: &str) {
    assert_eq!(header_value(response, &CONTENT_TYPE), content_type);
    assert_eq!(
        header_value(response, &CONTENT_DISPOSITION),
        format!("attachment; filename=\"{filename}\"")
    );
    assert_eq!(header_value(response, &CACHE_CONTROL), "no-store");
    assert_eq!(
        header_value(response, &HeaderName::from_static("x-content-type-options")),
        "nosniff"
    );
}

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

fn csv_rows(body: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut records = parse_csv(body);
    assert!(!records.is_empty(), "CSV must contain a header: {body:?}");
    let header = records.remove(0);
    (header, records)
}

fn row_map(header: &[String], row: &[String]) -> std::collections::BTreeMap<String, String> {
    header.iter().cloned().zip(row.iter().cloned()).collect()
}

fn assert_allowed_properties(
    properties: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
) {
    for key in properties.keys() {
        assert!(
            allowed.contains(&key.as_str()),
            "unexpected export property {key}: {properties:?}"
        );
    }
}

/// Minimal XML well-formedness check: valid entities, balanced tags, and a
/// declaration at the start. Enough for our flat KML/GPX documents.
fn assert_well_formed_xml(body: &str) {
    let trimmed = body.trim();
    assert!(
        trimmed.starts_with("<?xml"),
        "missing XML declaration: {trimmed}"
    );
    assert!(trimmed.ends_with('>'), "XML must end with a tag: {trimmed}");

    let mut index = 0;
    while let Some(offset) = trimmed[index..].find('&') {
        let start = index + offset + 1;
        let rest = &trimmed[start..];
        let semicolon = rest.find(';').unwrap_or_else(|| {
            panic!(
                "unterminated XML entity near: {}",
                &rest[..rest.len().min(40)]
            )
        });
        let entity = &rest[..semicolon];
        let valid = matches!(entity, "amp" | "lt" | "gt" | "quot" | "apos")
            || entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .is_some_and(|digits| {
                    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_hexdigit())
                })
            || entity.strip_prefix('#').is_some_and(|digits| {
                !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
            });
        assert!(valid, "invalid XML entity &{entity}; in: {trimmed}");
        index = start + semicolon + 1;
    }

    let mut stack: Vec<String> = Vec::new();
    let mut rest = trimmed;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let end = after.find('>').expect("XML tag is closed");
        let tag = &after[..end];
        let before = &rest[..start];
        assert!(
            !before.contains('>'),
            "unescaped tag delimiter before <{tag}>"
        );
        rest = &after[end + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim();
            assert_eq!(
                stack.pop().as_deref(),
                Some(name),
                "mismatched closing tag </{name}>"
            );
        } else if tag.ends_with('/') {
            continue;
        } else {
            let name = tag
                .split(|c: char| c.is_whitespace())
                .next()
                .unwrap_or("")
                .to_string();
            assert!(!name.is_empty(), "empty XML tag name");
            stack.push(name);
        }
    }
    assert!(stack.is_empty(), "unclosed XML tags: {stack:?}");
}

fn assert_station_secrets_absent(body: &str) {
    for forbidden in [
        RAW_STATION_SECRET,
        STATION_SOURCE_FILE,
        STATION_SOURCE_URL,
        OPERATOR_NAME,
        OPERATOR_NIP,
        "source_file",
        "source_url",
        "\"raw\"",
    ] {
        assert!(
            !body.contains(forbidden),
            "station export must not contain {forbidden}: {body}"
        );
    }
}

fn assert_repeater_secrets_absent(body: &str) {
    for forbidden in [
        RAW_REPEATER_SECRET,
        REPEATER_DESCRIPTION,
        REPEATER_WEBSITE,
        "BM-secret-id",
        "FM-secret-id",
        "\"source_id\"",
        "\"description\"",
        "\"website\"",
        "\"raw\"",
    ] {
        assert!(
            !body.contains(forbidden),
            "repeater export must not contain {forbidden}: {body}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn exports_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for uri in [
        "/api/v1/export/stations",
        "/api/v1/export/stations?format=csv",
        "/api/v1/export/repeaters",
        "/api/v1/export/repeaters?format=geojson",
    ] {
        let response = get(&app, uri, &jar, IP_UNAUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_export_validates_parameters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_VALIDATION, "export-validation-admin").await;
    seed_station_fixture(&state.db).await;

    for (label, uri, status, code) in [
        (
            "unknown format",
            "/api/v1/export/stations?format=xml".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "incomplete bbox",
            "/api/v1/export/stations?bbox=1,2,3".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "inverted bbox",
            "/api/v1/export/stations?bbox=21,52,20,53".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "zero limit",
            "/api/v1/export/stations?limit=0".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "limit above maximum",
            "/api/v1/export/stations?limit=5001".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "non-numeric limit",
            "/api/v1/export/stations?limit=abc".to_string(),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            "negative frequency",
            "/api/v1/export/stations?freq_min_hz=-1".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "inverted frequency range",
            "/api/v1/export/stations?freq_min_hz=146000000&freq_max_hz=145000000".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "invalid as_of",
            "/api/v1/export/stations?as_of=not-a-date".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "as_of before the minimum",
            "/api/v1/export/stations?as_of=2025-12-31".to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("unprocessable"),
        ),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), status, "{label}: {uri}");
        if let Some(code) = code {
            let body = body_json(response).await;
            assert_eq!(body["error"]["code"], code, "{label}: {body}");
        }
    }

    let response = get(&app, "/api/v1/export/stations?limit=1", &jar, IP_VALIDATION).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    let response = get(
        &app,
        "/api/v1/export/stations?limit=5000",
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeater_export_validates_parameters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(
        &state,
        &app,
        IP_VALIDATION,
        "export-repeater-validation-admin",
    )
    .await;
    seed_repeater_fixture(&state.db).await;

    for (label, uri, status, code) in [
        (
            "unknown format",
            "/api/v1/export/repeaters?format=json".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "incomplete bbox",
            "/api/v1/export/repeaters?bbox=1,2,3".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "inverted bbox",
            "/api/v1/export/repeaters?bbox=21,52,20,53".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "zero limit",
            "/api/v1/export/repeaters?limit=0".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "limit above maximum",
            "/api/v1/export/repeaters?limit=5001".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "non-numeric limit",
            "/api/v1/export/repeaters?limit=abc".to_string(),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            "as_of on repeaters",
            "/api/v1/export/repeaters?as_of=2026-09-30".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
        (
            "empty as_of on repeaters",
            "/api/v1/export/repeaters?as_of=".to_string(),
            StatusCode::BAD_REQUEST,
            Some("bad_request"),
        ),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), status, "{label}: {uri}");
        if let Some(code) = code {
            let body = body_json(response).await;
            assert_eq!(body["error"]["code"], code, "{label}: {body}");
            if label == "as_of on repeaters" {
                assert_eq!(
                    body["error"]["message"],
                    "as_of is not supported for live data"
                );
            }
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_export_supports_every_format_with_headers(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_FORMATS, "export-formats-admin").await;
    seed_station_fixture(&state.db).await;
    let date = today();

    for (query, content_type, extension) in [
        ("", "application/geo+json", "geojson"),
        ("?format=geojson", "application/geo+json", "geojson"),
        ("?format=csv", "text/csv; charset=utf-8", "csv"),
        ("?format=kml", "application/vnd.google-earth.kml+xml", "kml"),
        ("?format=gpx", "application/gpx+xml", "gpx"),
    ] {
        let uri = format!("/api/v1/export/stations{query}");
        let response = get(&app, &uri, &jar, IP_FORMATS).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{uri}: {}",
            body_text(response).await
        );
        assert_export_headers(
            &response,
            content_type,
            &format!("rf-stations-{date}.{extension}"),
        );
        let body = body_text(response).await;
        assert!(!body.is_empty(), "{uri} body must not be empty");
        assert_station_secrets_absent(&body);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_csv_escapes_fields_and_uses_allowlist(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_STATION_CSV, "export-station-csv-admin").await;
    let (alpha, beta) = seed_station_fixture(&state.db).await;

    let response = get(
        &app,
        "/api/v1/export/stations?format=csv",
        &jar,
        IP_STATION_CSV,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    let body = body_text(response).await;
    let (header, entries) = csv_rows(&body);
    assert_eq!(header.join(","), STATION_HEADER);
    assert_eq!(entries.len(), 2, "{body:?}");

    let alpha_row = entries
        .iter()
        .map(|row| row_map(&header, row))
        .find(|row| row["id"] == alpha.to_string())
        .expect("alpha row");
    assert_eq!(alpha_row["station_name"], "Alpha, \"Quoted\" & <Name>");
    assert_eq!(alpha_row["callsign"], "SP5ABC");
    assert_eq!(alpha_row["station_kind"], "FB");
    assert_eq!(alpha_row["network_type"], "FM");
    assert_eq!(alpha_row["source_type"], "RRL");
    assert_eq!(alpha_row["status"], "ACTIVE");
    let lat: f64 = alpha_row["lat"].parse().expect("lat number");
    let lon: f64 = alpha_row["lon"].parse().expect("lon number");
    assert!((lat - WARSAW.0).abs() < 1e-4, "lat={lat}");
    assert!((lon - WARSAW.1).abs() < 1e-4, "lon={lon}");
    assert_eq!(alpha_row["location_name"], "Warszawa, \"Centrum\"");
    assert_eq!(alpha_row["location_precision"], "EXACT");
    assert_eq!(alpha_row["teryt_code"], "146501");
    assert_eq!(alpha_row["valid_to"], "2027-01-01");
    assert_eq!(alpha_row["data_quality"], "HIGH");

    let beta_row = entries
        .iter()
        .map(|row| row_map(&header, row))
        .find(|row| row["id"] == beta.to_string())
        .expect("beta row");
    assert_eq!(beta_row["station_name"], "Beta TV");
    assert_eq!(beta_row["callsign"], "");
    assert_eq!(beta_row["source_type"], "BROADCAST_TV");
    assert_eq!(beta_row["teryt_code"], "126101");

    assert!(
        body.contains("\"Alpha, \"\"Quoted\"\" & <Name>\""),
        "comma and quote must be CSV-quoted with doubled quotes: {body:?}"
    );
    assert!(
        body.contains("\"Warszawa, \"\"Centrum\"\"\""),
        "location name escaping: {body:?}"
    );
    assert_station_secrets_absent(&body);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_geojson_is_feature_collection_with_safe_properties(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_STATION_JSON, "export-station-json-admin").await;
    let (alpha, _) = seed_station_fixture(&state.db).await;

    let response = get(&app, "/api/v1/export/stations", &jar, IP_STATION_JSON).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    assert_export_headers(
        &response,
        "application/geo+json",
        &format!("rf-stations-{}.geojson", today()),
    );
    let body = body_text(response).await;
    assert_station_secrets_absent(&body);

    let value: serde_json::Value = serde_json::from_str(&body).expect("valid GeoJSON");
    assert_eq!(value["type"], "FeatureCollection");
    let features = value["features"].as_array().expect("features array");
    assert_eq!(features.len(), 2, "{body}");
    let feature = features
        .iter()
        .find(|feature| feature["properties"]["id"] == alpha.to_string())
        .expect("alpha feature");
    assert_eq!(feature["type"], "Feature");
    assert_eq!(feature["geometry"]["type"], "Point");
    let coordinates = feature["geometry"]["coordinates"]
        .as_array()
        .expect("coordinates");
    assert_eq!(coordinates.len(), 2);
    let lon = coordinates[0].as_f64().expect("lon");
    let lat = coordinates[1].as_f64().expect("lat");
    assert!((lat - WARSAW.0).abs() < 1e-4, "lat={lat}");
    assert!((lon - WARSAW.1).abs() < 1e-4, "lon={lon}");

    let properties = feature["properties"]
        .as_object()
        .expect("properties object");
    assert_allowed_properties(properties, STATION_ALLOWED_PROPERTIES);
    assert_eq!(properties["station_name"], "Alpha, \"Quoted\" & <Name>");
    assert_eq!(properties["callsign"], "SP5ABC");
    assert_eq!(properties["station_kind"], "FB");
    assert_eq!(properties["network_type"], "FM");
    assert_eq!(properties["source_type"], "RRL");
    assert_eq!(properties["status"], "ACTIVE");
    assert_eq!(properties["location_name"], "Warszawa, \"Centrum\"");
    assert_eq!(properties["location_precision"], "EXACT");
    assert_eq!(properties["teryt_code"], "146501");
    assert_eq!(properties["valid_to"], "2027-01-01");
    assert_eq!(properties["data_quality"], "HIGH");
    assert!(properties.get("raw").is_none());
    assert!(properties.get("operator_name").is_none());
    assert!(properties.get("source_file").is_none());
    assert!(properties.get("source_url").is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_kml_and_gpx_escape_xml_and_use_names(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_STATION_XML, "export-station-xml-admin").await;
    seed_station_fixture(&state.db).await;
    let date = today();

    let response = get(
        &app,
        "/api/v1/export/stations?format=kml",
        &jar,
        IP_STATION_XML,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    assert_export_headers(
        &response,
        "application/vnd.google-earth.kml+xml",
        &format!("rf-stations-{date}.kml"),
    );
    let kml = body_text(response).await;
    assert_well_formed_xml(&kml);
    assert_station_secrets_absent(&kml);
    assert!(kml.contains("<kml"), "{kml}");
    assert!(kml.contains("<Document>"), "{kml}");
    assert_eq!(kml.matches("<Placemark>").count(), 2, "{kml}");
    assert!(
        kml.contains("Alpha, &quot;Quoted&quot; &amp; &lt;Name&gt;"),
        "{kml}"
    );
    assert!(
        kml.contains("<description>kind=FB; status=ACTIVE</description>"),
        "{kml}"
    );
    assert!(
        kml.contains("<coordinates>21.0122,52.2297,0</coordinates>"),
        "{kml}"
    );
    assert!(!kml.contains("Alpha, \"Quoted\""), "{kml}");

    let response = get(
        &app,
        "/api/v1/export/stations?format=gpx",
        &jar,
        IP_STATION_XML,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    assert_export_headers(
        &response,
        "application/gpx+xml",
        &format!("rf-stations-{date}.gpx"),
    );
    let gpx = body_text(response).await;
    assert_well_formed_xml(&gpx);
    assert_station_secrets_absent(&gpx);
    assert!(gpx.contains("<gpx"), "{gpx}");
    assert_eq!(gpx.matches("<wpt ").count(), 2, "{gpx}");
    assert!(gpx.contains("lat=\"52.2297\" lon=\"21.0122\""), "{gpx}");
    assert!(
        gpx.contains("Alpha, &quot;Quoted&quot; &amp; &lt;Name&gt;"),
        "{gpx}"
    );
    assert!(gpx.contains("<desc>kind=FB; status=ACTIVE</desc>"), "{gpx}");
    assert!(!gpx.contains("Alpha, \"Quoted\""), "{gpx}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_export_kml_gpx_names_fall_back_to_callsign_and_id(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_NAMES, "export-station-names-admin").await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let callsign_station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "export-callsign",
            source_type: "RRL",
            station_name: None,
            callsign: Some("SP5XYZ"),
            station_kind: "FB",
            network_type: None,
            location: Some(WARSAW),
            location_name: None,
            location_precision: "EXACT",
            teryt_code: None,
            status: "ACTIVE",
            valid_to: None,
            data_quality: "HIGH",
            row_hash: HASH_A,
            source_file: None,
            source_url: None,
            operator_id: None,
        },
    )
    .await;
    let unnamed_station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "export-unnamed",
            source_type: "RRL",
            station_name: None,
            callsign: None,
            station_kind: "FB",
            network_type: None,
            location: Some(WARSAW),
            location_name: None,
            location_precision: "EXACT",
            teryt_code: None,
            status: "ACTIVE",
            valid_to: None,
            data_quality: "HIGH",
            row_hash: HASH_B,
            source_file: None,
            source_url: None,
            operator_id: None,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let response = get(&app, "/api/v1/export/stations?format=kml", &jar, IP_NAMES).await;
    assert_eq!(response.status(), StatusCode::OK);
    let kml = body_text(response).await;
    assert_well_formed_xml(&kml);
    assert!(kml.contains("<name>SP5XYZ</name>"), "{kml}");
    assert!(
        kml.contains(&format!("<name>{unnamed_station}</name>")),
        "{kml}"
    );
    let _ = callsign_station;

    let response = get(&app, "/api/v1/export/stations?format=gpx", &jar, IP_NAMES).await;
    assert_eq!(response.status(), StatusCode::OK);
    let gpx = body_text(response).await;
    assert_well_formed_xml(&gpx);
    assert!(gpx.contains("<name>SP5XYZ</name>"), "{gpx}");
    assert!(
        gpx.contains(&format!("<name>{unnamed_station}</name>")),
        "{gpx}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeater_export_supports_every_format_and_allowlist(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_REPEATERS, "export-repeaters-admin").await;
    let (brandmeister, _) = seed_repeater_fixture(&state.db).await;
    let date = today();

    for (query, content_type, extension) in [
        ("", "application/geo+json", "geojson"),
        ("?format=geojson", "application/geo+json", "geojson"),
        ("?format=csv", "text/csv; charset=utf-8", "csv"),
        ("?format=kml", "application/vnd.google-earth.kml+xml", "kml"),
        ("?format=gpx", "application/gpx+xml", "gpx"),
    ] {
        let uri = format!("/api/v1/export/repeaters{query}");
        let response = get(&app, &uri, &jar, IP_REPEATERS).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{uri}: {}",
            body_text(response).await
        );
        assert_export_headers(
            &response,
            content_type,
            &format!("rf-repeaters-{date}.{extension}"),
        );
        let body = body_text(response).await;
        assert!(!body.is_empty(), "{uri} body must not be empty");
        assert_repeater_secrets_absent(&body);
    }

    let response = get(
        &app,
        "/api/v1/export/repeaters?format=csv",
        &jar,
        IP_REPEATERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let (header, entries) = csv_rows(&body);
    assert_eq!(header.join(","), REPEATER_HEADER);
    assert_eq!(entries.len(), 2, "{body:?}");
    let row = entries
        .iter()
        .map(|row| row_map(&header, row))
        .find(|row| row["id"] == brandmeister.to_string())
        .expect("brandmeister row");
    assert_eq!(row["callsign"], "SP5ABC");
    assert_eq!(row["name"], "Warsaw, \"DMR\" & <Net>");
    assert_eq!(row["source_type"], "BRANDMEISTER");
    assert_eq!(row["freq_tx_hz"], "439000000");
    assert_eq!(row["freq_rx_hz"], "431000000");
    assert_eq!(row["mode"], "DMR");
    assert_eq!(row["status"], "ONLINE");
    let lat: f64 = row["lat"].parse().expect("lat number");
    let lon: f64 = row["lon"].parse().expect("lon number");
    assert!((lat - WARSAW.0).abs() < 1e-4, "lat={lat}");
    assert!((lon - WARSAW.1).abs() < 1e-4, "lon={lon}");
    assert_eq!(row["location_name"], "Warszawa");
    assert!(!row["last_seen_at"].is_empty());
    assert!(
        body.contains("\"Warsaw, \"\"DMR\"\" & <Net>\""),
        "repeater CSV escaping: {body:?}"
    );

    let response = get(&app, "/api/v1/export/repeaters", &jar, IP_REPEATERS).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let value: serde_json::Value = serde_json::from_str(&body).expect("valid GeoJSON");
    assert_eq!(value["type"], "FeatureCollection");
    let features = value["features"].as_array().expect("features");
    assert_eq!(features.len(), 2, "{body}");
    let feature = features
        .iter()
        .find(|feature| feature["properties"]["id"] == brandmeister.to_string())
        .expect("brandmeister feature");
    assert_eq!(feature["geometry"]["type"], "Point");
    let properties = feature["properties"]
        .as_object()
        .expect("properties object");
    assert_allowed_properties(properties, REPEATER_ALLOWED_PROPERTIES);
    assert_eq!(properties["callsign"], "SP5ABC");
    assert_eq!(properties["name"], "Warsaw, \"DMR\" & <Net>");
    assert_eq!(properties["source_type"], "BRANDMEISTER");
    assert_eq!(properties["freq_tx_hz"], "439000000");
    assert_eq!(properties["freq_rx_hz"], "431000000");
    assert_eq!(properties["mode"], "DMR");
    assert_eq!(properties["status"], "ONLINE");
    assert_eq!(properties["location_name"], "Warszawa");
    assert!(properties.contains_key("last_seen_at"));
    assert!(properties.get("raw").is_none());
    assert!(properties.get("source_id").is_none());

    for (format, marker) in [("kml", "<Placemark>"), ("gpx", "<wpt ")] {
        let response = get(
            &app,
            &format!("/api/v1/export/repeaters?format={format}"),
            &jar,
            IP_REPEATERS,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_text(response).await;
        assert_well_formed_xml(&body);
        assert_repeater_secrets_absent(&body);
        assert_eq!(body.matches(marker).count(), 2, "{format}: {body}");
        assert!(
            body.contains("Warsaw, &quot;DMR&quot; &amp; &lt;Net&gt;"),
            "{format}: {body}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeaters_export_respects_source_gate(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_REPEATER_GATE, "export-repeater-gate-admin").await;
    seed_repeater_fixture(&state.db).await;

    let response = get(&app, "/api/v1/export/repeaters", &jar, IP_REPEATER_GATE).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["features"].as_array().expect("features").len(), 2);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'FM_POLAND'")
        .execute(&state.db)
        .await
        .expect("source disabled");
    let response = get(&app, "/api/v1/export/repeaters", &jar, IP_REPEATER_GATE).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let features = body["features"].as_array().expect("features");
    assert_eq!(features.len(), 1, "{body}");
    assert_eq!(features[0]["properties"]["source_type"], "BRANDMEISTER");
    assert!(!body.to_string().contains("FM Poland Repeater"));

    let response = get(
        &app,
        "/api/v1/export/repeaters?source_type=FM_POLAND&format=csv",
        &jar,
        IP_REPEATER_GATE,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let (_, entries) = csv_rows(&body);
    assert!(
        entries.is_empty(),
        "disabled source must be excluded: {body}"
    );

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending' \
         WHERE key = 'FM_POLAND'",
    )
    .execute(&state.db)
    .await
    .expect("source pending");
    let response = get(&app, "/api/v1/export/repeaters", &jar, IP_REPEATER_GATE).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["features"].as_array().expect("features").len(), 1);

    sqlx::query("UPDATE source_catalog SET license_status = 'approved' WHERE key = 'FM_POLAND'")
        .execute(&state.db)
        .await
        .expect("source approved");
    let response = get(&app, "/api/v1/export/repeaters", &jar, IP_REPEATER_GATE).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["features"].as_array().expect("features").len(), 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_export_respects_source_catalog_gate(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_REPEATER_GATE, "export-station-gate-admin").await;
    seed_station_fixture(&state.db).await;

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'BROADCAST_TV'")
        .execute(&state.db)
        .await
        .expect("source disabled");
    let response = get(
        &app,
        "/api/v1/export/stations?format=csv",
        &jar,
        IP_REPEATER_GATE,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let (_, entries) = csv_rows(&body);
    assert_eq!(entries.len(), 1, "{body}");
    assert!(!body.contains("Beta TV"), "{body}");

    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'BROADCAST_TV'")
        .execute(&state.db)
        .await
        .expect("source re-enabled");
    let response = get(
        &app,
        "/api/v1/export/stations?format=csv",
        &jar,
        IP_REPEATER_GATE,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let (_, entries) = csv_rows(&body);
    assert_eq!(entries.len(), 2, "{body}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_export_as_of_returns_historical_snapshot(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_HISTORY, "export-history-admin").await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        StationSeed {
            business_key: "export-history",
            source_type: "RRL",
            station_name: Some("History Old"),
            callsign: Some("SP5OLD"),
            station_kind: "FB",
            network_type: Some("FM"),
            location: Some(WARSAW),
            location_name: Some("Stare"),
            location_precision: "EXACT",
            teryt_code: Some("146501"),
            status: "ACTIVE",
            valid_to: Some("2027-01-01"),
            data_quality: "HIGH",
            row_hash: HASH_A,
            source_file: None,
            source_url: None,
            operator_id: None,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        station,
        "chan-history",
        145_500_000,
        None,
        "TX",
        HASH_A,
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-10-05").await;
    sqlx::query(
        "UPDATE stations \
         SET station_name = 'History New', callsign = 'SP5NEW', status = 'EXPIRED', \
             location_name = 'Nowe', teryt_code = '999999', last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(station)
    .execute(&mut *tx)
    .await
    .expect("station is updated");
    sqlx::query(
        "UPDATE station_channels \
         SET freq_tx_hz = 145900000, last_seen_snapshot = '2026-10-05' \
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
        "/api/v1/export/stations?format=csv&q=History",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let (header, entries) = csv_rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    let current = row_map(&header, &entries[0]);
    assert_eq!(current["station_name"], "History New");
    assert_eq!(current["callsign"], "SP5NEW");
    assert_eq!(current["status"], "EXPIRED");
    assert_eq!(current["location_name"], "Nowe");
    assert_eq!(current["teryt_code"], "999999");

    // Historical snapshot on 2026-09-30.
    let response = get(
        &app,
        "/api/v1/export/stations?format=csv&as_of=2026-09-30&q=History",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body_text(response).await
    );
    assert_export_headers(
        &response,
        "text/csv; charset=utf-8",
        "rf-stations-20260930.csv",
    );
    let body = body_text(response).await;
    let (header, entries) = csv_rows(&body);
    assert_eq!(entries.len(), 1, "{body:?}");
    let historical = row_map(&header, &entries[0]);
    assert_eq!(historical["station_name"], "History Old");
    assert_eq!(historical["callsign"], "SP5OLD");
    assert_eq!(historical["status"], "ACTIVE");
    assert_eq!(historical["location_name"], "Stare");
    assert_eq!(historical["teryt_code"], "146501");
    assert_eq!(historical["valid_to"], "2027-01-01");
    assert_eq!(historical["data_quality"], "HIGH");

    // Historical bbox filtering uses the history geometry snapshot.
    let response = get(
        &app,
        "/api/v1/export/stations?format=csv&as_of=2026-09-30&bbox=21.0,52.2,21.1,52.3",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (header, entries) = csv_rows(&body_text(response).await);
    assert_eq!(entries.len(), 1);
    assert_eq!(row_map(&header, &entries[0])["station_name"], "History Old");

    let response = get(
        &app,
        "/api/v1/export/stations?format=csv&as_of=2026-09-30&bbox=19.8,50.0,20.1,50.2",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (_, entries) = csv_rows(&body_text(response).await);
    assert!(entries.is_empty());

    // Historical frequency filtering uses the 2026-09-30 channel state.
    let response = get(
        &app,
        "/api/v1/export/stations?as_of=2026-09-30&freq_min_hz=145400000&freq_max_hz=145600000",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["features"].as_array().expect("features").len(), 1);
    assert_eq!(
        body["features"][0]["properties"]["station_name"],
        "History Old"
    );

    let response = get(
        &app,
        "/api/v1/export/stations?as_of=2026-09-30&freq_min_hz=145800000&freq_max_hz=146000000",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert!(
        body["features"].as_array().expect("features").is_empty(),
        "new frequency must not match the historical snapshot: {body}"
    );

    // No state exists at or before this date.
    let response = get(
        &app,
        "/api/v1/export/stations?format=csv&as_of=2026-09-29",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let (header, entries) = csv_rows(&body);
    assert_eq!(header.join(","), STATION_HEADER);
    assert!(entries.is_empty(), "{body:?}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_and_repeater_exports_filter_and_limit(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = admin_jar(&state, &app, IP_FILTERS, "export-filters-admin").await;
    seed_station_fixture(&state.db).await;
    seed_repeater_fixture(&state.db).await;

    for (query, expected_names) in [
        (
            "bbox=21.0,52.2,21.1,52.3",
            vec!["Alpha, \"Quoted\" & <Name>"],
        ),
        ("q=beta", vec!["Beta TV"]),
        ("kind=BROADCAST", vec!["Beta TV"]),
        ("source_type=BROADCAST_TV", vec!["Beta TV"]),
        (
            "status=ACTIVE",
            vec!["Alpha, \"Quoted\" & <Name>", "Beta TV"],
        ),
        (
            "freq_min_hz=145400000&freq_max_hz=145600000",
            vec!["Alpha, \"Quoted\" & <Name>"],
        ),
        ("freq_min_hz=145600000&freq_max_hz=145800000", vec![]),
        (
            "freq_min_hz=146000000&freq_max_hz=146200000",
            vec!["Beta TV"],
        ),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/export/stations?{query}"),
            &jar,
            IP_FILTERS,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        let names: Vec<String> = body["features"]
            .as_array()
            .expect("features")
            .iter()
            .map(|feature| {
                feature["properties"]["station_name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(names, expected_names, "{query}: {body}");
    }

    let response = get(
        &app,
        "/api/v1/export/stations?format=csv&limit=1",
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (_, entries) = csv_rows(&body_text(response).await);
    assert_eq!(entries.len(), 1);
    let response = get(&app, "/api/v1/export/stations?limit=5000", &jar, IP_FILTERS).await;
    assert_eq!(response.status(), StatusCode::OK);

    for (query, expected_names) in [
        ("q=warsaw", vec!["Warsaw, \"DMR\" & <Net>"]),
        ("q=SR5XYZ", vec!["FM Poland Repeater"]),
        ("source_type=FM_POLAND", vec!["FM Poland Repeater"]),
        ("source_type=BRANDMEISTER", vec!["Warsaw, \"DMR\" & <Net>"]),
        (
            "status=ONLINE",
            vec!["FM Poland Repeater", "Warsaw, \"DMR\" & <Net>"],
        ),
        ("bbox=20.9,52.1,21.2,52.4", vec!["Warsaw, \"DMR\" & <Net>"]),
        ("bbox=19.8,50.0,20.1,50.2", vec!["FM Poland Repeater"]),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/export/repeaters?{query}"),
            &jar,
            IP_FILTERS,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        let names: Vec<String> = body["features"]
            .as_array()
            .expect("features")
            .iter()
            .map(|feature| {
                feature["properties"]["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(names, expected_names, "{query}: {body}");
    }

    let response = get(
        &app,
        "/api/v1/export/repeaters?format=csv&limit=1",
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (_, entries) = csv_rows(&body_text(response).await);
    assert_eq!(entries.len(), 1);
    let response = get(
        &app,
        "/api/v1/export/repeaters?limit=5000",
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}
