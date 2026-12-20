//! Universal dataset export endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!  REDIS_URL=redis://127.0.0.1:6379 \
//!  cargo test -p api-server --test export_datasets -- --ignored`

mod common;

use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderName, Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, body_text, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "203.0.113.190";
const IP_MANIFEST: &str = "203.0.113.191";
const IP_VALIDATION: &str = "203.0.113.192";
const IP_STATIONS: &str = "203.0.113.193";
const IP_REPEATERS: &str = "203.0.113.194";
const IP_DAB: &str = "203.0.113.195";
const IP_OPERATORS: &str = "203.0.113.196";
const IP_SPACE: &str = "203.0.113.197";
const IP_LIVE_EXTRA: &str = "203.0.113.198";
const IP_OPEN_EXTRA: &str = "203.0.113.199";

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

const WARSAW: (f64, f64) = (52.2297, 21.0122);
const KRAKOW: (f64, f64) = (50.0647, 19.9445);

const RAW_STATION: &str = "station raw payload must not leak";
const RAW_REPEATER: &str = "repeater raw payload must not leak";
const RAW_OPERATOR: &str = "operator raw payload must not leak";
const RAW_SATELLITE: &str = "satellite raw payload must not leak";
const STATION_SOURCE_FILE: &str = "secret-station-source.xlsx";
const STATION_SOURCE_URL: &str = "https://secret-station.example/source.xlsx";
const OPERATOR_NAME: &str = "Secret Operator Sp. z o.o.";
const OPERATOR_NIP: &str = "1234567890";
const REPEATER_DESCRIPTION: &str = "repeater description secret";
const REPEATER_WEBSITE: &str = "https://secret-repeater.example/private";

async fn get(app: &axum::Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn admin(pool: &PgPool, ip: &str, username: &str) -> (CookieJar, axum::Router) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_admin(pool, &state, &app, ip, username, "test-password").await;
    (jar, app)
}

async fn get_json(app: &axum::Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn assert_download_headers(
    response: &Response,
    content_type: &str,
    filename_prefix: &str,
    ext: &str,
) {
    let headers = response.headers();
    assert_eq!(
        headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(content_type),
        "content type"
    );
    let disposition = headers
        .get(CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .expect("content disposition");
    assert!(
        disposition.starts_with(&format!("attachment; filename=\"{filename_prefix}")),
        "{disposition}"
    );
    assert!(disposition.ends_with(&format!(".{ext}\"")), "{disposition}");
    assert_eq!(
        headers
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        headers
            .get(HeaderName::from_static("x-content-type-options"))
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
}

fn assert_absent(body: &str, needles: &[&str]) {
    for needle in needles {
        assert!(
            !body.contains(needle),
            "response must not contain {needle}: {body}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn export_dataset_endpoints_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for uri in [
        "/api/v1/export/manifest",
        "/api/v1/export/dataset?resource=stations&format=json",
    ] {
        let response = get(&app, uri, &jar, IP_UNAUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn manifest_lists_allowlisted_resources_formats_and_bts_unavailable(pool: PgPool) {
    let (jar, app) = admin(&pool, IP_MANIFEST, "manifest-admin").await;
    let response = get(&app, "/api/v1/export/manifest", &jar, IP_MANIFEST).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = body_json(response).await;
    let resources = body["resources"].as_array().expect("resources");
    let keys: Vec<&str> = resources
        .iter()
        .map(|resource| resource["key"].as_str().expect("key"))
        .collect();

    for required in [
        "stations",
        "live-repeaters",
        "live-sondes",
        "live-aprs",
        "live-mesh",
        "web-sdrs",
        "open-data/operators",
        "open-data/equipment",
        "open-data/numbering",
        "open-data/dab",
        "open-data/dvb",
        "open-data/air-quality",
        "open-data/amateur",
        "open-data/maritime",
        "open-data/atlas",
        "satellites",
        "analytics/coverage",
        "bts",
    ] {
        assert!(keys.contains(&required), "missing resource {required}");
    }

    for resource in resources {
        let key = resource["key"].as_str().expect("key");
        let label = resource["label"].as_str().expect("label");
        assert!(!label.trim().is_empty(), "{key} label");
        assert_eq!(resource["max_rows"], 5000, "{key}");
        assert_eq!(resource["default_rows"], 1000, "{key}");
        assert!(resource["params"].is_array(), "{key} params");
        assert!(resource["geometry"].is_boolean(), "{key} geometry");
        if key == "bts" {
            assert_eq!(resource["available"], false);
            assert_eq!(resource["formats"], serde_json::json!([]));
            assert!(
                resource["unavailable_reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains("BTS-D08")),
                "{resource}"
            );
            continue;
        }
        assert_eq!(resource["available"], true, "{key}");
        let formats: Vec<&str> = resource["formats"]
            .as_array()
            .expect("formats")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(formats.contains(&"json"), "{key} json");
        assert!(formats.contains(&"csv"), "{key} csv");
        let has_geo =
            formats.contains(&"geojson") || formats.contains(&"kml") || formats.contains(&"gpx");
        if resource["geometry"] == true {
            assert!(has_geo, "{key} geometry formats");
        } else {
            assert!(!has_geo, "{key} non-geometry formats");
        }
        assert!(resource["license"].is_string(), "{key} license");
        assert!(resource["attribution"].is_string(), "{key} attribution");
    }

    let by_key = |key: &str| {
        resources
            .iter()
            .find(|resource| resource["key"] == key)
            .unwrap_or_else(|| panic!("missing {key}"))
    };
    assert_eq!(
        by_key("satellites")["formats"],
        serde_json::json!(["json", "csv"])
    );
    assert_eq!(
        by_key("analytics/coverage")["formats"],
        serde_json::json!(["json", "csv"])
    );
    let station_params: Vec<&str> = by_key("stations")["params"]
        .as_array()
        .expect("params")
        .iter()
        .map(|param| param["name"].as_str().expect("param name"))
        .collect();
    for name in [
        "bbox",
        "q",
        "kind",
        "status",
        "source_type",
        "freq_min_hz",
        "freq_max_hz",
        "as_of",
        "limit",
    ] {
        assert!(station_params.contains(&name), "stations param {name}");
    }
    let coverage_params: Vec<&str> = by_key("analytics/coverage")["params"]
        .as_array()
        .expect("params")
        .iter()
        .map(|param| param["name"].as_str().expect("param name"))
        .collect();
    for name in ["band", "region", "operator", "source"] {
        assert!(coverage_params.contains(&name), "coverage param {name}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dataset_validates_resource_format_params_limit_and_as_of(pool: PgPool) {
    let (jar, app) = admin(&pool, IP_VALIDATION, "validation-admin").await;

    let cases: &[(&str, StatusCode, &str)] = &[
        (
            "/api/v1/export/dataset?resource=unknown&format=json",
            StatusCode::BAD_REQUEST,
            "unknown_export_resource",
        ),
        (
            "/api/v1/export/dataset?resource=bts&format=json",
            StatusCode::CONFLICT,
            "export_unavailable",
        ),
        (
            "/api/v1/export/dataset?resource=stations&format=xml",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=satellites&format=geojson",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=analytics/coverage&format=kml",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=stations&format=json&limit=0",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=stations&format=json&limit=5001",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=stations&format=json&limit=abc",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=stations&format=json&unknown=1",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=stations&format=json&bbox=1,2,3",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=live-repeaters&format=json&as_of=2026-09-30",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=analytics/coverage&format=json&as_of=2026-09-30",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=open-data/operators&format=json&status=bad",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=open-data/air-quality&format=json&aqi=6",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=live-aprs&format=json&since=abc",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=stations&format=json&as_of=2026-99-99",
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            "/api/v1/export/dataset?resource=stations&format=json&as_of=2025-12-31",
            StatusCode::UNPROCESSABLE_ENTITY,
            "unprocessable",
        ),
    ];

    for (uri, status, code) in cases {
        let response = get(&app, uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), *status, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], *code, "{uri}: {body}");
        assert!(
            !body.to_string().contains("secret"),
            "error must not leak data: {body}"
        );
    }

    // Missing resource is also an unknown resource rather than a raw 422.
    let missing = get(
        &app,
        "/api/v1/export/dataset?format=json",
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        body_json(missing).await["error"]["code"],
        "unknown_export_resource"
    );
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

async fn insert_station(
    tx: &mut Transaction<'_, Postgres>,
    business_key: &str,
    source_type: &str,
    name: &str,
    location: (f64, f64),
    row_hash: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, station_name, callsign, station_kind, network_type, \
             location, location_name, location_precision, status, valid_from, valid_to, \
             first_seen_snapshot, last_seen_snapshot, data_quality, occurrence_count, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, $2, $3, 'SP5ABC', 'FB', 'FM', \
             ST_SetSRID(ST_MakePoint($5::float8, $4::float8), 4326)::geography, \
             'Warszawa', 'EXACT', 'ACTIVE', '2026-01-01', '2027-01-01', \
             '2026-09-01', '2026-09-30', 'HIGH', 1, '1070', $6, $7, 'CC BY 4.0', \
             now(), $8\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(source_type)
    .bind(name)
    .bind(location.0)
    .bind(location.1)
    .bind(STATION_SOURCE_FILE)
    .bind(STATION_SOURCE_URL)
    .bind(row_hash)
    .fetch_one(&mut **tx)
    .await
    .expect("station inserts")
}

async fn seed_stations(pool: &PgPool) {
    let operator_id: i32 = sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name, nip) \
         VALUES ($1, 'secret operator', $2) RETURNING id",
    )
    .bind(OPERATOR_NAME)
    .bind(OPERATOR_NIP)
    .fetch_one(pool)
    .await
    .expect("operator");
    let mut tx = begin_snapshot(pool, "2026-09-30").await;
    let alpha = insert_station(
        &mut tx,
        "export-dataset-alpha",
        "RRL",
        "Alpha, \"Quoted\" & <Name>",
        WARSAW,
        HASH_A,
    )
    .await;
    sqlx::query("UPDATE stations SET operator_id = $1 WHERE id = $2")
        .bind(operator_id)
        .bind(alpha)
        .execute(&mut *tx)
        .await
        .expect("station operator");
    sqlx::query(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, channel_role, status, last_seen_snapshot, row_hash\
         ) VALUES ($1, 'chan-tx', 145500000, 'TX', 'ACTIVE', '2026-09-30', $2)",
    )
    .bind(alpha)
    .bind(HASH_A)
    .execute(&mut *tx)
    .await
    .expect("channel");
    sqlx::query(
        "INSERT INTO station_sources (\
             station_id, source_type, source_record_id, source_file, source_url, \
             source_license, retrieved_at, raw, row_hash, occurrence_count\
         ) VALUES ($1, 'RRL', 'RRL/1', $2, $3, 'CC BY 4.0', now(), \
                   jsonb_build_object('secret', $4), $5, 1)",
    )
    .bind(alpha)
    .bind(STATION_SOURCE_FILE)
    .bind(STATION_SOURCE_URL)
    .bind(RAW_STATION)
    .bind(HASH_A)
    .execute(&mut *tx)
    .await
    .expect("station source");
    insert_station(
        &mut tx,
        "export-dataset-beta",
        "BROADCAST_TV",
        "Beta TV",
        KRAKOW,
        HASH_B,
    )
    .await;
    tx.commit().await.expect("commit snapshot");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stations_dataset_formats_filters_history_and_allowlist(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_STATIONS,
        "stations-dataset-admin",
        "test-password",
    )
    .await;
    seed_stations(&state.db).await;

    let body = get_json(
        &app,
        "/api/v1/export/dataset?resource=stations&format=json&limit=1",
        &jar,
        IP_STATIONS,
    )
    .await;
    assert_eq!(body["resource"], "stations");
    assert!(body["generated_at"].is_string());
    assert_eq!(body["row_count"], 1);
    assert_eq!(body["limit"], 1);
    assert_eq!(body["truncated"], true);
    assert!(body["license"].is_string());
    assert!(body["attribution"].is_string());
    let item = &body["items"][0];
    assert_eq!(item["station_name"], "Alpha, \"Quoted\" & <Name>");
    assert_eq!(item["station_kind"], "FB");
    let serialized = body.to_string();
    assert_absent(
        &serialized,
        &[
            "\"raw\"",
            RAW_STATION,
            STATION_SOURCE_FILE,
            STATION_SOURCE_URL,
            OPERATOR_NAME,
            OPERATOR_NIP,
        ],
    );

    let filtered = get_json(
        &app,
        "/api/v1/export/dataset?resource=stations&format=json&q=Beta",
        &jar,
        IP_STATIONS,
    )
    .await;
    assert_eq!(filtered["row_count"], 1);
    assert_eq!(filtered["items"][0]["station_name"], "Beta TV");

    let bbox = get_json(
        &app,
        "/api/v1/export/dataset?resource=stations&format=json&bbox=19.5,50.0,20.5,50.5",
        &jar,
        IP_STATIONS,
    )
    .await;
    assert_eq!(bbox["row_count"], 1);
    assert_eq!(bbox["items"][0]["station_name"], "Beta TV");

    let history = get_json(
        &app,
        "/api/v1/export/dataset?resource=stations&format=json&as_of=2026-09-30",
        &jar,
        IP_STATIONS,
    )
    .await;
    assert_eq!(history["row_count"], 2);
    assert_eq!(history["resource"], "stations");

    let csv_response = get(
        &app,
        "/api/v1/export/dataset?resource=stations&format=csv&as_of=2026-09-30",
        &jar,
        IP_STATIONS,
    )
    .await;
    assert_eq!(csv_response.status(), StatusCode::OK);
    assert_download_headers(
        &csv_response,
        "text/csv; charset=utf-8",
        "rf-stations-20260930",
        "csv",
    );
    let csv = body_text(csv_response).await;
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0],
        "id,station_name,callsign,station_kind,network_type,source_type,status,lat,lon,location_name,location_precision,teryt_code,valid_to,data_quality,license,attribution"
    );
    assert!(csv.contains("\"Alpha, \"\"Quoted\"\" & <Name>\""), "{csv}");
    assert_absent(
        &csv,
        &[
            RAW_STATION,
            STATION_SOURCE_FILE,
            STATION_SOURCE_URL,
            OPERATOR_NAME,
        ],
    );

    let geojson_response = get(
        &app,
        "/api/v1/export/dataset?resource=stations&format=geojson",
        &jar,
        IP_STATIONS,
    )
    .await;
    assert_eq!(geojson_response.status(), StatusCode::OK);
    assert_download_headers(
        &geojson_response,
        "application/geo+json",
        "rf-stations-",
        "geojson",
    );
    let geojson = body_json(geojson_response).await;
    assert_eq!(geojson["type"], "FeatureCollection");
    assert_eq!(geojson["features"][0]["geometry"]["type"], "Point");
    assert_eq!(
        geojson["features"][0]["geometry"]["coordinates"][0],
        21.0122
    );
    assert_eq!(
        geojson["features"][0]["properties"]["station_name"],
        "Alpha, \"Quoted\" & <Name>"
    );
    assert!(!geojson.to_string().contains(RAW_STATION));

    let kml_response = get(
        &app,
        "/api/v1/export/dataset?resource=stations&format=kml",
        &jar,
        IP_STATIONS,
    )
    .await;
    assert_eq!(kml_response.status(), StatusCode::OK);
    assert_download_headers(
        &kml_response,
        "application/vnd.google-earth.kml+xml",
        "rf-stations-",
        "kml",
    );
    let kml = body_text(kml_response).await;
    assert!(kml.contains("&lt;Name&gt;"), "{kml}");
    assert_absent(&kml, &[RAW_STATION]);

    let gpx_response = get(
        &app,
        "/api/v1/export/dataset?resource=stations&format=gpx",
        &jar,
        IP_STATIONS,
    )
    .await;
    assert_eq!(gpx_response.status(), StatusCode::OK);
    assert_download_headers(&gpx_response, "application/gpx+xml", "rf-stations-", "gpx");
    let gpx = body_text(gpx_response).await;
    assert!(gpx.contains("<wpt"), "{gpx}");
    assert_absent(&gpx, &[RAW_STATION]);
}

async fn insert_repeater(pool: &PgPool, source_id: &str, name: &str, row_hash: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO live_repeaters (\
             source_type, source_id, callsign, name, repeater_kind, location, location_name, \
             freq_tx_hz, freq_rx_hz, mode, status, description, website, last_seen_at, \
             last_changed_at, raw, row_hash\
         ) VALUES (\
             'BRANDMEISTER', $1, 'SP5ABC', $2, 'REPEATER', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', 439000000, 431000000, 'DMR', 'ONLINE', $3, $4, \
             now() - interval '5 minutes', now() - interval '1 hour', \
             jsonb_build_object('secret', $5), $6\
         ) RETURNING id",
    )
    .bind(source_id)
    .bind(name)
    .bind(REPEATER_DESCRIPTION)
    .bind(REPEATER_WEBSITE)
    .bind(RAW_REPEATER)
    .bind(row_hash)
    .fetch_one(pool)
    .await
    .expect("repeater inserts")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_repeaters_dataset_formats_gates_limit_and_allowlist(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_REPEATERS,
        "repeaters-dataset-admin",
        "test-password",
    )
    .await;
    insert_repeater(&state.db, "BM-1", "Warsaw, \"DMR\" & <Net>", HASH_A).await;
    insert_repeater(&state.db, "BM-2", "Krakow DMR", HASH_B).await;

    let body = get_json(
        &app,
        "/api/v1/export/dataset?resource=live-repeaters&format=json&limit=1",
        &jar,
        IP_REPEATERS,
    )
    .await;
    assert_eq!(body["resource"], "live-repeaters");
    assert_eq!(body["row_count"], 1);
    assert_eq!(body["truncated"], true);
    assert_eq!(body["items"][0]["name"], "Krakow DMR");
    assert!(body["items"][0]["license"].is_string());
    assert!(body["items"][0]["attribution"].is_string());
    let serialized = body.to_string();
    assert_absent(
        &serialized,
        &[
            "\"raw\"",
            RAW_REPEATER,
            REPEATER_DESCRIPTION,
            REPEATER_WEBSITE,
        ],
    );

    let csv_response = get(
        &app,
        "/api/v1/export/dataset?resource=live-repeaters&format=csv",
        &jar,
        IP_REPEATERS,
    )
    .await;
    assert_eq!(csv_response.status(), StatusCode::OK);
    assert_download_headers(
        &csv_response,
        "text/csv; charset=utf-8",
        "rf-live-repeaters-",
        "csv",
    );
    let csv = body_text(csv_response).await;
    assert!(
        csv.lines()
            .next()
            .is_some_and(|line| line.ends_with(",license,attribution")),
        "{csv}"
    );
    assert!(csv.contains("Krakow DMR"), "{csv}");
    assert_absent(
        &csv,
        &[RAW_REPEATER, REPEATER_DESCRIPTION, REPEATER_WEBSITE],
    );

    let geojson_response = get(
        &app,
        "/api/v1/export/dataset?resource=live-repeaters&format=geojson&q=Warsaw",
        &jar,
        IP_REPEATERS,
    )
    .await;
    assert_eq!(geojson_response.status(), StatusCode::OK);
    assert_download_headers(
        &geojson_response,
        "application/geo+json",
        "rf-live-repeaters-",
        "geojson",
    );
    let geojson = body_json(geojson_response).await;
    assert_eq!(geojson["features"].as_array().expect("features").len(), 1);

    let as_of = get(
        &app,
        "/api/v1/export/dataset?resource=live-repeaters&format=json&as_of=2026-09-30",
        &jar,
        IP_REPEATERS,
    )
    .await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'BRANDMEISTER'")
        .execute(&state.db)
        .await
        .expect("close gate");
    let gated = get_json(
        &app,
        "/api/v1/export/dataset?resource=live-repeaters&format=json",
        &jar,
        IP_REPEATERS,
    )
    .await;
    assert_eq!(gated["row_count"], 0);
    assert_eq!(gated["gated"], true);
    assert_eq!(gated["items"], serde_json::json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dab_dataset_formats_filters_and_source_gate(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DAB,
        "dab-dataset-admin",
        "test-password",
    )
    .await;
    common::broadcast::seed(&state.db).await;

    let body = get_json(
        &app,
        "/api/v1/export/dataset?resource=open-data/dab&format=json&q=Warszawa",
        &jar,
        IP_DAB,
    )
    .await;
    assert_eq!(body["row_count"], 1);
    assert_eq!(body["items"][0]["external_id"], "1001");
    assert_eq!(body["items"][0]["license"], "CC BY 4.0");
    assert!(body["items"][0]["attribution"].is_string());
    let serialized = body.to_string();
    assert_absent(&serialized, &["\"raw\"", common::broadcast::RAW_SENTINEL]);

    let csv_response = get(
        &app,
        "/api/v1/export/dataset?resource=open-data/dab&format=csv",
        &jar,
        IP_DAB,
    )
    .await;
    assert_eq!(csv_response.status(), StatusCode::OK);
    assert_download_headers(
        &csv_response,
        "text/csv; charset=utf-8",
        "rf-open-data-dab-",
        "csv",
    );
    let csv = body_text(csv_response).await;
    assert!(
        csv.lines()
            .next()
            .unwrap_or("")
            .contains("license,attribution"),
        "{csv}"
    );
    assert_absent(&csv, &[common::broadcast::RAW_SENTINEL]);

    let kml_response = get(
        &app,
        "/api/v1/export/dataset?resource=open-data/dab&format=kml",
        &jar,
        IP_DAB,
    )
    .await;
    assert_eq!(kml_response.status(), StatusCode::OK);
    assert_download_headers(
        &kml_response,
        "application/vnd.google-earth.kml+xml",
        "rf-open-data-dab-",
        "kml",
    );

    let as_of = get(
        &app,
        "/api/v1/export/dataset?resource=open-data/dab&format=json&as_of=2026-09-30",
        &jar,
        IP_DAB,
    )
    .await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    common::broadcast::set_gate(&state.db, false, "pending").await;
    let gated = get_json(
        &app,
        "/api/v1/export/dataset?resource=open-data/dab&format=json",
        &jar,
        IP_DAB,
    )
    .await;
    assert_eq!(gated["row_count"], 0);
    assert_eq!(gated["gated"], true);
    assert_eq!(gated["items"], serde_json::json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn operators_dataset_filters_provenance_and_source_gate(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_OPERATORS,
        "operators-dataset-admin",
        "test-password",
    )
    .await;
    sqlx::query(
        "INSERT INTO external_operators
             (source, external_id, name, nip, status, license, attribution,
              confidence, fetched_at, raw)
         VALUES
             ('UKE_TELECOM_OPERATORS', 'OP-1', 'Orange Polska S.A.', '5261040828',
              'active', 'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              now(), jsonb_build_object('secret', $1)),
             ('UKE_TELECOM_OPERATORS', 'OP-2', 'Removed Operator', NULL,
              'removed', 'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              now(), jsonb_build_object('secret', $1))",
    )
    .bind(RAW_OPERATOR)
    .execute(&state.db)
    .await
    .expect("operators insert");

    let body = get_json(
        &app,
        "/api/v1/export/dataset?resource=open-data/operators&format=json",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(body["row_count"], 2);
    let orange = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["name"] == "Orange Polska S.A.")
        .expect("orange item");
    assert_eq!(orange["license"], "CC0 1.0");
    let serialized = body.to_string();
    assert_absent(&serialized, &["\"raw\"", RAW_OPERATOR]);

    let filtered = get_json(
        &app,
        "/api/v1/export/dataset?resource=open-data/operators&format=json&status=active",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(filtered["row_count"], 1);
    assert_eq!(filtered["items"][0]["name"], "Orange Polska S.A.");

    let csv_response = get(
        &app,
        "/api/v1/export/dataset?resource=open-data/operators&format=csv",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(csv_response.status(), StatusCode::OK);
    assert_download_headers(
        &csv_response,
        "text/csv; charset=utf-8",
        "rf-open-data-operators-",
        "csv",
    );
    let csv = body_text(csv_response).await;
    assert!(
        csv.lines()
            .next()
            .unwrap_or("")
            .contains("license,attribution"),
        "{csv}"
    );
    assert_absent(&csv, &[RAW_OPERATOR]);

    let geojson = get(
        &app,
        "/api/v1/export/dataset?resource=open-data/operators&format=geojson",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(geojson.status(), StatusCode::BAD_REQUEST);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'UKE_TELECOM_OPERATORS'")
        .execute(&state.db)
        .await
        .expect("close operator gate");
    let gated = get_json(
        &app,
        "/api/v1/export/dataset?resource=open-data/operators&format=json",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(gated["row_count"], 0);
    assert_eq!(gated["gated"], true);
    assert_eq!(gated["items"], serde_json::json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellites_and_coverage_datasets_are_tabular_without_geometry(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SPACE,
        "space-dataset-admin",
        "test-password",
    )
    .await;
    sqlx::query(
        "INSERT INTO satellites
             (norad_cat_id, satnogs_sat_id, name, alt_names, status, categories,
              tle_epoch, tle_license, tle_attribution, metadata_license,
              metadata_attribution, raw)
         VALUES
             (25544, 'SAT-1', 'ISS', 'ZARYA', 'IN_ORBIT', ARRAY['active','amateur'],
              '2026-12-03T14:29:06Z', 'USSF GP public data; CelesTrak usage policy',
              'CelesTrak / Dr. T.S. Kelso', 'CC BY-SA 4.0',
              'SatNOGS DB contributors / Libre Space Foundation',
              jsonb_build_object('secret', $1)),
             (7530, NULL, 'OSCAR 7', 'AO-7', 'IN_ORBIT', ARRAY['active'],
              NULL, NULL, NULL, NULL, NULL, '{}'::jsonb)",
    )
    .bind(RAW_SATELLITE)
    .execute(&state.db)
    .await
    .expect("satellites insert");

    let satellites = get_json(
        &app,
        "/api/v1/export/dataset?resource=satellites&format=json&limit=1",
        &jar,
        IP_SPACE,
    )
    .await;
    assert_eq!(satellites["row_count"], 1);
    assert_eq!(satellites["truncated"], true);
    assert_eq!(satellites["items"][0]["name"], "ISS");
    assert!(satellites["license"].is_string());
    let serialized = satellites.to_string();
    assert_absent(&serialized, &["\"raw\"", RAW_SATELLITE]);

    let filtered = get_json(
        &app,
        "/api/v1/export/dataset?resource=satellites&format=json&q=OSCAR",
        &jar,
        IP_SPACE,
    )
    .await;
    assert_eq!(filtered["row_count"], 1);
    assert_eq!(filtered["items"][0]["name"], "OSCAR 7");

    let csv_response = get(
        &app,
        "/api/v1/export/dataset?resource=satellites&format=csv",
        &jar,
        IP_SPACE,
    )
    .await;
    assert_eq!(csv_response.status(), StatusCode::OK);
    assert_download_headers(
        &csv_response,
        "text/csv; charset=utf-8",
        "rf-satellites-",
        "csv",
    );
    let csv = body_text(csv_response).await;
    assert!(
        csv.lines().next().unwrap_or("").contains("norad_cat_id"),
        "{csv}"
    );
    assert!(
        csv.lines()
            .next()
            .unwrap_or("")
            .contains("license,attribution"),
        "{csv}"
    );
    assert_absent(&csv, &[RAW_SATELLITE]);

    let unsupported = get(
        &app,
        "/api/v1/export/dataset?resource=satellites&format=geojson",
        &jar,
        IP_SPACE,
    )
    .await;
    assert_eq!(unsupported.status(), StatusCode::BAD_REQUEST);

    seed_stations(&state.db).await;
    let coverage = get_json(
        &app,
        "/api/v1/export/dataset?resource=analytics/coverage&format=json",
        &jar,
        IP_SPACE,
    )
    .await;
    let items = coverage["items"].as_array().expect("coverage items");
    let sections: Vec<&str> = items
        .iter()
        .filter_map(|item| item["section"].as_str())
        .collect();
    for section in [
        "totals",
        "by_source",
        "by_band",
        "by_region",
        "by_operator",
        "quality",
    ] {
        assert!(
            sections.contains(&section),
            "missing section {section}: {coverage}"
        );
    }
    let totals = items
        .iter()
        .find(|item| item["section"] == "totals")
        .expect("totals row");
    assert_eq!(totals["stations"], 2);
    assert_absent(&coverage.to_string(), &["\"raw\"", RAW_STATION]);

    let csv_response = get(
        &app,
        "/api/v1/export/dataset?resource=analytics/coverage&format=csv",
        &jar,
        IP_SPACE,
    )
    .await;
    assert_eq!(csv_response.status(), StatusCode::OK);
    assert_download_headers(
        &csv_response,
        "text/csv; charset=utf-8",
        "rf-analytics-coverage-",
        "csv",
    );
    let csv = body_text(csv_response).await;
    assert!(
        csv.lines().next().unwrap_or("").starts_with("section,"),
        "{csv}"
    );
    assert!(csv.contains("totals"), "{csv}");
    assert_absent(&csv, &[RAW_STATION]);

    let limited = get_json(
        &app,
        "/api/v1/export/dataset?resource=analytics/coverage&format=json&limit=1",
        &jar,
        IP_SPACE,
    )
    .await;
    assert_eq!(limited["row_count"], 1);
    assert_eq!(limited["truncated"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn remaining_live_resources_use_safe_projections_and_source_gates(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIVE_EXTRA,
        "live-extra-admin",
        "test-password",
    )
    .await;
    let raw = "LIVE_EXTRA_RAW_SECRET";
    sqlx::query(
        "INSERT INTO live_sondes
             (serial, sonde_type, manufacturer, frequency_hz, status, last_seen_at,
              latest_position, latest_alt_m, raw)
         VALUES ('S123', 'RS41', 'Vaisala', 404500000, 'ACTIVE', now(),
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography, 12000, $1::jsonb)",
    )
    .bind(format!("{{\"secret\":\"{raw}\"}}"))
    .execute(&state.db)
    .await
    .expect("sonde");
    sqlx::query(
        "INSERT INTO live_aprs
             (source, callsign, base_callsign, packet_type, lat, lon, location,
              comment, last_seen_at, raw, license, attribution)
         VALUES ('APRS_IS', 'SQ9IAB-13', 'SQ9IAB', 'POSITION', 52.2, 21.0,
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 'secret comment email@example.test', now(), $1::jsonb,
                 'AMATEUR_RADIO_PUBLIC', 'APRS-IS / T2POLAND')",
    )
    .bind(format!("{{\"secret\":\"{raw}\"}}"))
    .execute(&state.db)
    .await
    .expect("aprs");
    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'approved'
         WHERE key IN ('APRS_IS', 'MESHTASTIC', 'WEBSDR', 'SONDEHUB')",
    )
    .execute(&state.db)
    .await
    .expect("open live gates");
    sqlx::query(
        "INSERT INTO live_mesh_nodes
             (source, node_id, long_name, role, location, last_seen_at, raw,
              license, attribution, row_hash)
         VALUES ('MESHTASTIC', '!010b5c24', 'Mesh Node', 'CLIENT',
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography, now(),
                 $1::jsonb, 'Public MQTT', 'MeshMap', $2)",
    )
    .bind(format!("{{\"secret\":\"{raw}\"}}"))
    .bind(HASH_A)
    .execute(&state.db)
    .await
    .expect("mesh node");
    sqlx::query(
        "INSERT INTO web_sdr_receivers
             (name, url, location, location_name, bands, status, source,
              is_active, attribution)
         VALUES ('Warsaw WebSDR', 'https://sdr.example.test/',
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 'Warszawa', '80m', 'ONLINE', 'MANUAL', true,
                 'WebSDR.org / PA3FWM / KiwiSDR / receiver operator')",
    )
    .execute(&state.db)
    .await
    .expect("web sdr");

    for (resource, expected_field) in [
        ("live-sondes", "serial"),
        ("live-aprs", "callsign"),
        ("live-mesh", "node_id"),
        ("web-sdrs", "name"),
    ] {
        let body = get_json(
            &app,
            &format!("/api/v1/export/dataset?resource={resource}&format=json"),
            &jar,
            IP_LIVE_EXTRA,
        )
        .await;
        assert_eq!(body["row_count"], 1, "{resource}: {body}");
        assert!(body["items"][0].get(expected_field).is_some(), "{resource}");
        if resource == "live-aprs" {
            assert_eq!(body["items"][0]["license"], "Amateur radio / APRS-IS");
            assert_eq!(body["items"][0]["attribution"], "APRS-IS / T2POLAND");
        }
        let serialized = body.to_string();
        assert_absent(
            &serialized,
            &["\"raw\"", raw, "secret comment", "email@example.test"],
        );
        let geojson = get(
            &app,
            &format!("/api/v1/export/dataset?resource={resource}&format=geojson"),
            &jar,
            IP_LIVE_EXTRA,
        )
        .await;
        assert_eq!(geojson.status(), StatusCode::OK, "{resource} geojson");
    }

    // APRS is gated off by default; closing its source yields empty data.
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'APRS_IS'")
        .execute(&state.db)
        .await
        .expect("close APRS gate");
    let gated = get_json(
        &app,
        "/api/v1/export/dataset?resource=live-aprs&format=json",
        &jar,
        IP_LIVE_EXTRA,
    )
    .await;
    assert_eq!(gated["row_count"], 0);
    assert_eq!(gated["gated"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn remaining_open_data_resources_export_safely(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_OPEN_EXTRA,
        "open-extra-admin",
        "test-password",
    )
    .await;

    // Air quality station.
    sqlx::query(
        "INSERT INTO env_stations
             (source_key, external_id, name, city, voivodeship, location,
              location_precision, station_kind, license, attribution, raw)
         VALUES ('GIOS', 'AQ-1', 'Warszawa AQ', 'Warszawa', 'mazowieckie',
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 'EXACT', 'AIR_QUALITY', 'CC BY 4.0', 'Źródło danych: GIOŚ - EKOINFONET',
                 '{\"secret\":\"OPEN_RAW_SECRET\"}'::jsonb)",
    )
    .execute(&state.db)
    .await
    .expect("air quality station");

    // Equipment and numbering rows.
    sqlx::query(
        "INSERT INTO external_equipment
             (source, external_id, entity_name, status, station_count, license,
              attribution, confidence, raw)
         VALUES ('UKE_UNLICENSED_EQUIPMENT', 'EQ-1', 'Equipment Entity', 'Wpis',
                 1, 'CC BY 4.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
                 '{\"secret\":\"OPEN_RAW_SECRET\"}'::jsonb)",
    )
    .execute(&state.db)
    .await
    .expect("equipment");
    sqlx::query(
        "INSERT INTO numbering_plans
             (source, external_id, category, number_raw, license, attribution,
              confidence, raw)
         VALUES ('UKE_NUMBERING', 'NP-1', 'PSTN', '12(5,7)', 'CC0 1.0',
                 'Urząd Komunikacji Elektronicznej', 'HIGH',
                 '{\"secret\":\"OPEN_RAW_SECRET\"}'::jsonb)",
    )
    .execute(&state.db)
    .await
    .expect("numbering");

    common::amateur::seed(&state.db).await;
    common::maritime::seed(&state.db).await;
    common::infra::seed(&state.db).await;

    for resource in [
        "open-data/equipment",
        "open-data/numbering",
        "open-data/air-quality",
        "open-data/amateur",
        "open-data/maritime",
        "open-data/atlas",
    ] {
        let body = get_json(
            &app,
            &format!("/api/v1/export/dataset?resource={resource}&format=json"),
            &jar,
            IP_OPEN_EXTRA,
        )
        .await;
        assert!(
            body["row_count"].as_u64().unwrap_or(0) > 0,
            "{resource}: {body}"
        );
        let serialized = body.to_string();
        assert_absent(
            &serialized,
            &[
                "\"raw\"",
                "OPEN_RAW_SECRET",
                common::amateur::RAW_SENTINEL,
                common::maritime::NC_SA_SENTINEL,
                common::maritime::RAW_SENTINEL,
                common::infra::DESCRIPTION_SENTINEL,
            ],
        );
        let csv = get(
            &app,
            &format!("/api/v1/export/dataset?resource={resource}&format=csv&limit=1"),
            &jar,
            IP_OPEN_EXTRA,
        )
        .await;
        assert_eq!(csv.status(), StatusCode::OK, "{resource} csv");
    }
}
