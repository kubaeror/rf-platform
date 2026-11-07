//! Live JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test live -- --ignored`

mod common;

use axum::Router;
use axum::http::header::CACHE_CONTROL;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::{Role, app};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_UNAUTH: &str = "203.0.113.60";
const IP_FILTERS: &str = "203.0.113.61";
const IP_RAW: &str = "203.0.113.62";
const IP_DETAIL: &str = "203.0.113.63";
const IP_SUMMARY: &str = "203.0.113.64";
const IP_AS_OF: &str = "203.0.113.65";
const IP_SONDE: &str = "203.0.113.66";
const IP_WORKERS_ADMIN: &str = "203.0.113.67";
const IP_WORKERS_USER: &str = "203.0.113.68";
const IP_WORKERS_UNAUTH: &str = "203.0.113.69";
const IP_WEBSDR_ADMIN: &str = "203.0.113.70";
const IP_WEBSDR_USER: &str = "203.0.113.71";
const IP_WEBSDR_UNAUTH: &str = "203.0.113.72";
const IP_WEBSDR_PRIVATE: &str = "203.0.113.73";
const IP_WEBSDR_FIELDS: &str = "203.0.113.74";
const IP_WEBSDR_NORMALIZE: &str = "203.0.113.75";
const IP_WEBSDR_DUPLICATE: &str = "203.0.113.76";
const IP_WEBSDR_EMPTY_PATCH: &str = "203.0.113.77";
const IP_WEBSDR_CASCADE: &str = "203.0.113.78";
const IP_WEBSDR_MISSING: &str = "203.0.113.79";
const IP_WEBSDR_LOCALE: &str = "203.0.113.80";

const RAW_SECRET: &str = "raw payload must not leak";
const ROW_HASH: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const SERIAL: &str = "S1234567";

struct Fixtures {
    repeater_id: Uuid,
    web_sdr_id: Uuid,
}

/// Seeds one BrandMeister repeater in Warsaw, one active sonde with four
/// positions, and one online WebSDR receiver.
async fn seed_fixtures(pool: &PgPool) -> Fixtures {
    let repeater_id = sqlx::query_scalar(
        "INSERT INTO live_repeaters (\
             source_type, source_id, callsign, name, repeater_kind, location, \
             location_name, freq_tx_hz, freq_rx_hz, color_code, ctcss_tenths_hz, \
             mode, status, description, website, last_seen_at, last_changed_at, \
             raw, row_hash\
         ) VALUES (\
             'BRANDMEISTER', 'BM-1', 'SP5ABC', 'Warsaw DMR', 'REPEATER', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', 439000000, 431000000, 1, 885, 'DMR', 'ONLINE', \
             'BrandMeister repeater', 'https://example.test/repeater', \
             now() - interval '5 minutes', now() - interval '1 hour', \
             jsonb_build_object('secret', 'raw payload must not leak'), $1\
         ) RETURNING id",
    )
    .bind(ROW_HASH)
    .fetch_one(pool)
    .await
    .expect("live repeater is inserted");

    sqlx::query(
        "INSERT INTO live_sondes (\
             serial, sonde_type, manufacturer, frequency_hz, status, last_seen_at, \
             latest_position, latest_alt_m, latest_vel_v_mps, latest_vel_h_mps, \
             latest_heading_deg, raw\
         ) VALUES (\
             $1, 'RS41', 'Vaisala', 404500000, 'ACTIVE', now() - interval '10 minutes', \
             ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography, \
             12000.0, -3.5, 12.0, 90.0, \
             jsonb_build_object('secret', 'sonde raw payload must not leak')\
         )",
    )
    .bind(SERIAL)
    .execute(pool)
    .await
    .expect("live sonde is inserted");

    for (offset, lat, lon, alt, temp) in [
        ("30 minutes", 52.1900, 20.9900, 11_500.0, -8.5),
        ("10 minutes", 52.2000, 21.0000, 12_000.0, -10.5),
        ("90 minutes", 52.1800, 20.9800, 11_000.0, -6.5),
        ("3 hours", 52.1700, 20.9700, 10_500.0, -4.5),
    ] {
        sqlx::query(
            "INSERT INTO sonde_positions (\
                 serial, observed_at, location, alt_m, vel_v_mps, vel_h_mps, \
                 heading_deg, temperature_c, humidity_pct, pressure_hpa, snr_db, raw\
             ) VALUES (\
                 $1, now() - $2::interval, \
                 ST_SetSRID(ST_MakePoint($3, $4), 4326)::geography, \
                 $5, -3.5, 12.0, 90.0, $6, 30.0, 200.0, 12.5, \
                 jsonb_build_object('secret', 'position raw payload must not leak')\
             )",
        )
        .bind(SERIAL)
        .bind(offset)
        .bind(lon)
        .bind(lat)
        .bind(alt)
        .bind(temp)
        .execute(pool)
        .await
        .expect("sonde position is inserted");
    }

    let web_sdr_id = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (\
             name, url, location, location_name, bands, status, users, \
             last_checked_at, last_online_at, source, is_active\
         ) VALUES (\
             'Warsaw WebSDR', 'https://sdr.example.test/', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', '80m,40m', 'ONLINE', 5, \
             now() - interval '1 minute', now() - interval '1 hour', 'MANUAL', true\
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("web sdr receiver is inserted");

    // Inactive receivers stay visible to admins but must never leak into the
    // public list, summary count, or map tile.
    sqlx::query(
        "INSERT INTO web_sdr_receivers (\
             name, url, location, location_name, bands, status, users, \
             last_checked_at, last_online_at, source, is_active\
         ) VALUES (\
             'Hidden WebSDR', 'https://hidden.example.test/', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', '20m', 'ONLINE', 1, \
             now() - interval '1 minute', now() - interval '1 hour', 'MANUAL', false\
         )",
    )
    .execute(pool)
    .await
    .expect("inactive web sdr receiver is inserted");

    Fixtures {
        repeater_id,
        web_sdr_id,
    }
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    jar: &CookieJar,
    ip: &str,
    body: Value,
) -> Response {
    send(app, request(method, uri, ip, jar, true, Some(body))).await
}

fn receiver_keys(body: &Value) -> Vec<String> {
    body.as_object()
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default()
}

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items array")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_endpoints_require_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();
    let missing = Uuid::new_v4();

    for uri in [
        "/api/v1/live/repeaters".to_string(),
        format!("/api/v1/live/repeaters/{missing}"),
        "/api/v1/live/sondes".to_string(),
        format!("/api/v1/live/sondes/{SERIAL}"),
        "/api/v1/live/web-sdrs".to_string(),
        "/api/v1/live/summary".to_string(),
    ] {
        let response = get(&app, &uri, &jar, IP_UNAUTH).await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{uri} must require authentication"
        );
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn list_repeaters_filters_bbox_status_and_source(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTERS,
        "live-filters-admin",
        "live filters password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let response = get(&app, "/api/v1/live/repeaters", &jar, IP_FILTERS).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);

    let repeater = &items(&body)[0];
    assert_eq!(repeater["id"], fixtures.repeater_id.to_string());
    assert_eq!(repeater["source_type"], "BRANDMEISTER");
    assert_eq!(repeater["source_id"], "BM-1");
    assert_eq!(repeater["callsign"], "SP5ABC");
    assert_eq!(repeater["name"], "Warsaw DMR");
    assert_eq!(repeater["repeater_kind"], "REPEATER");
    assert_eq!(repeater["location_name"], "Warszawa");
    assert_eq!(repeater["freq_tx_hz"], 439_000_000);
    assert_eq!(repeater["freq_rx_hz"], 431_000_000);
    assert_eq!(repeater["color_code"], 1);
    assert_eq!(repeater["ctcss_tenths_hz"], 885);
    assert_eq!(repeater["mode"], "DMR");
    assert_eq!(repeater["status"], "ONLINE");
    let lat = repeater["location"]["lat"].as_f64().expect("latitude");
    let lon = repeater["location"]["lon"].as_f64().expect("longitude");
    assert!((lat - 52.2297).abs() < 1e-6, "lat={lat}");
    assert!((lon - 21.0122).abs() < 1e-6, "lon={lon}");
    assert!(repeater["last_seen_at"].is_string());
    assert!(repeater["updated_at"].is_string());

    for (query, expected) in [
        ("q=warsaw", vec!["Warsaw DMR"]),
        ("q=sp5abc", vec!["Warsaw DMR"]),
        ("q=Warszawa", vec!["Warsaw DMR"]),
        ("q=nomatch", vec![]),
        ("q=%25", vec![]),
        ("status=ONLINE", vec!["Warsaw DMR"]),
        ("status=OFFLINE", vec![]),
        ("source_type=BRANDMEISTER", vec!["Warsaw DMR"]),
        ("source_type=FM_POLAND", vec![]),
        ("bbox=20.9,52.1,21.2,52.4", vec!["Warsaw DMR"]),
        ("bbox=0,0,1,1", vec![]),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/live/repeaters?{query}"),
            &jar,
            IP_FILTERS,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        let names: Vec<&str> = items(&body)
            .iter()
            .map(|item| item["name"].as_str().expect("repeater name"))
            .collect();
        assert_eq!(names, expected, "{query}");
        assert_eq!(body["total"], expected.len(), "{query}");
    }

    let response = get(
        &app,
        "/api/v1/live/repeaters?limit=1&offset=1",
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["limit"], 1);
    assert_eq!(body["offset"], 1);
    assert!(items(&body).is_empty());

    let response = get(&app, "/api/v1/live/repeaters?limit=500", &jar, IP_FILTERS).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["limit"], 200);

    for query in [
        "bbox=1,2,3",
        "bbox=20,52,19,53",
        "bbox=0,100,1,101",
        "bbox=-181,0,0,1",
        "bbox=a,b,c,d",
    ] {
        let response = get(
            &app,
            &format!("/api/v1/live/repeaters?{query}"),
            &jar,
            IP_FILTERS,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{query}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_responses_omit_raw_payloads(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RAW,
        "live-raw-admin",
        "live raw password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    for uri in [
        "/api/v1/live/repeaters".to_string(),
        format!("/api/v1/live/repeaters/{}", fixtures.repeater_id),
        "/api/v1/live/sondes".to_string(),
        format!("/api/v1/live/sondes/{SERIAL}"),
        "/api/v1/live/web-sdrs".to_string(),
    ] {
        let response = get(&app, &uri, &jar, IP_RAW).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let body = body_json(response).await;
        let raw = body.to_string();
        assert!(
            !raw.contains(RAW_SECRET),
            "{uri} must not expose raw payloads: {raw}"
        );
        assert!(
            !raw.contains("sonde raw payload must not leak"),
            "{uri} must not expose sonde raw payloads: {raw}"
        );
        assert!(
            !raw.contains("position raw payload must not leak"),
            "{uri} must not expose position raw payloads: {raw}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeater_detail_omits_raw(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "live-detail-admin",
        "live detail password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let response = get(
        &app,
        &format!("/api/v1/live/repeaters/{}", fixtures.repeater_id),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["id"], fixtures.repeater_id.to_string());
    assert_eq!(body["callsign"], "SP5ABC");
    assert_eq!(body["description"], "BrandMeister repeater");
    assert_eq!(body["website"], "https://example.test/repeater");
    assert!(body["first_seen_at"].is_string());
    assert!(body["last_changed_at"].is_string());
    assert!(body.get("raw").is_none(), "detail must not include raw");
    assert!(
        !body.to_string().contains(RAW_SECRET),
        "detail must not expose the raw payload"
    );

    let response = get(
        &app,
        &format!("/api/v1/live/repeaters/{}", Uuid::new_v4()),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "not_found");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_summary_returns_counts(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SUMMARY,
        "live-summary-admin",
        "live summary password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let response = get(&app, "/api/v1/live/summary", &jar, IP_SUMMARY).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["repeaters"], 1);
    assert_eq!(body["sondes"], 1);
    assert_eq!(body["web_sdrs"], 1);
    assert!(body["last_repeater_update"].is_string());
    assert!(body["last_sonde_update"].is_string());
    assert!(body["last_web_sdr_check"].is_string());

    let response = get(&app, "/api/v1/live/web-sdrs", &jar, IP_SUMMARY).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1, "the inactive WebSDR must not be counted");
    let receiver = &items(&body)[0];
    assert_eq!(receiver["id"], fixtures.web_sdr_id.to_string());
    assert_eq!(receiver["name"], "Warsaw WebSDR");
    assert_eq!(
        items(&body)
            .iter()
            .map(|item| item["name"].as_str().expect("receiver name"))
            .collect::<Vec<_>>(),
        vec!["Warsaw WebSDR"],
        "inactive receivers must not appear in the public list"
    );
    assert_eq!(receiver["url"], "https://sdr.example.test/");
    assert_eq!(receiver["location_name"], "Warszawa");
    assert_eq!(receiver["bands"], "80m,40m");
    assert_eq!(receiver["status"], "ONLINE");
    assert_eq!(receiver["users"], 5);
    assert!(receiver["last_checked_at"].is_string());
    assert!(receiver["last_online_at"].is_string());
    let lat = receiver["location"]["lat"].as_f64().expect("latitude");
    let lon = receiver["location"]["lon"].as_f64().expect("longitude");
    assert!((lat - 52.2297).abs() < 1e-6, "lat={lat}");
    assert!((lon - 21.0122).abs() < 1e-6, "lon={lon}");

    for (query, expected) in [
        ("status=ONLINE", 1),
        ("status=OFFLINE", 0),
        ("bbox=20.9,52.1,21.2,52.4", 1),
        ("bbox=0,0,1,1", 0),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/live/web-sdrs?{query}"),
            &jar,
            IP_SUMMARY,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        assert_eq!(body_json(response).await["total"], expected, "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_endpoints_reject_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AS_OF,
        "live-as-of-admin",
        "live as of password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    for uri in [
        "/api/v1/live/repeaters?as_of=2026-09-30".to_string(),
        format!(
            "/api/v1/live/repeaters/{}?as_of=2026-09-30",
            fixtures.repeater_id
        ),
        "/api/v1/live/sondes?as_of=2026-09-30".to_string(),
        format!("/api/v1/live/sondes/{SERIAL}?as_of=2026-09-30"),
        "/api/v1/live/web-sdrs?as_of=2026-09-30".to_string(),
        "/api/v1/live/summary?as_of=2026-09-30".to_string(),
    ] {
        let response = get(&app, &uri, &jar, IP_AS_OF).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{uri}: {body}");
        assert_eq!(
            body["error"]["message"], "as_of is not supported for live data",
            "{uri}"
        );
    }

    // An explicitly empty as_of is still a live-endpoint rejection.
    let response = get(&app, "/api/v1/live/summary?as_of=", &jar, IP_AS_OF).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sonde_detail_returns_positions(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SONDE,
        "live-sonde-admin",
        "live sonde password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let response = get(&app, "/api/v1/live/sondes", &jar, IP_SONDE).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    let sonde = &items(&body)[0];
    assert_eq!(sonde["serial"], SERIAL);
    assert_eq!(sonde["sonde_type"], "RS41");
    assert_eq!(sonde["manufacturer"], "Vaisala");
    assert_eq!(sonde["frequency_hz"], 404_500_000);
    assert_eq!(sonde["status"], "ACTIVE");
    assert_eq!(sonde["latest_alt_m"], 12_000.0);
    assert_eq!(sonde["latest_vel_v_mps"], -3.5);
    assert_eq!(sonde["latest_vel_h_mps"], 12.0);
    assert_eq!(sonde["latest_heading_deg"], 90.0);
    assert!(sonde["last_seen_at"].is_string());
    let lat = sonde["latest_position"]["lat"].as_f64().expect("latitude");
    let lon = sonde["latest_position"]["lon"].as_f64().expect("longitude");
    assert!((lat - 52.2).abs() < 1e-6, "lat={lat}");
    assert!((lon - 21.0).abs() < 1e-6, "lon={lon}");

    for (query, expected) in [
        ("q=rs41", vec![SERIAL]),
        ("q=vaisala", vec![SERIAL]),
        ("q=nomatch", vec![]),
        ("status=ACTIVE", vec![SERIAL]),
        ("status=LANDED", vec![]),
        ("bbox=20.9,52.1,21.1,52.3", vec![SERIAL]),
        ("bbox=0,0,1,1", vec![]),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/live/sondes?{query}"),
            &jar,
            IP_SONDE,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        let serials: Vec<&str> = items(&body)
            .iter()
            .map(|item| item["serial"].as_str().expect("sonde serial"))
            .collect();
        assert_eq!(serials, expected, "{query}");
    }

    let response = get(
        &app,
        &format!("/api/v1/live/sondes/{SERIAL}"),
        &jar,
        IP_SONDE,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["serial"], SERIAL);
    let positions = body["positions"].as_array().expect("positions array");
    assert_eq!(positions.len(), 3, "default window is the last 2 hours");
    let observed: Vec<&str> = positions
        .iter()
        .map(|position| position["observed_at"].as_str().expect("observed_at"))
        .collect();
    let mut sorted = observed.clone();
    sorted.sort_unstable();
    assert_eq!(observed, sorted, "positions are ordered ascending");
    assert_eq!(positions[2]["alt_m"], 12_000.0);
    assert_eq!(positions[2]["vel_v_mps"], -3.5);
    assert_eq!(positions[2]["vel_h_mps"], 12.0);
    assert_eq!(positions[2]["heading_deg"], 90.0);
    assert_eq!(positions[2]["temperature_c"], -10.5);
    assert_eq!(positions[2]["humidity_pct"], 30.0);
    assert_eq!(positions[2]["pressure_hpa"], 200.0);
    assert_eq!(positions[2]["snr_db"], 12.5);
    let lat = positions[2]["location"]["lat"].as_f64().expect("latitude");
    let lon = positions[2]["location"]["lon"].as_f64().expect("longitude");
    assert!((lat - 52.2).abs() < 1e-6, "lat={lat}");
    assert!((lon - 21.0).abs() < 1e-6, "lon={lon}");

    for (query, expected) in [
        ("?hours=1", 2),
        ("?hours=6", 4),
        ("?hours=0", 2),
        ("?hours=-5", 2),
        ("?hours=99", 4),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/live/sondes/{SERIAL}{query}"),
            &jar,
            IP_SONDE,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        assert_eq!(
            body["positions"].as_array().expect("positions array").len(),
            expected,
            "{query}"
        );
    }

    // The track is capped at the newest 720 points; the altitude carries the
    // sequence number so the retained window can be verified exactly.
    sqlx::query(
        "INSERT INTO sonde_positions (serial, observed_at, location, alt_m) \
         SELECT $1, now() - (n || ' seconds')::interval, \
                ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography, n::float8 \
         FROM generate_series(1, 721) AS n",
    )
    .bind(SERIAL)
    .execute(&state.db)
    .await
    .expect("dense sonde track is inserted");

    let response = get(
        &app,
        &format!("/api/v1/live/sondes/{SERIAL}"),
        &jar,
        IP_SONDE,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let positions = body["positions"].as_array().expect("positions array");
    assert_eq!(positions.len(), 720, "track points are capped at 720");
    let observed: Vec<&str> = positions
        .iter()
        .map(|position| position["observed_at"].as_str().expect("observed_at"))
        .collect();
    let mut sorted = observed.clone();
    sorted.sort_unstable();
    assert_eq!(observed, sorted, "capped positions are ordered ascending");

    let altitudes: Vec<f64> = positions
        .iter()
        .map(|position| position["alt_m"].as_f64().expect("alt_m"))
        .collect();
    assert!(
        altitudes.contains(&719.0),
        "the newest generated point inside the 720-point window must be retained"
    );
    assert!(
        !altitudes.contains(&720.0),
        "older generated points beyond the newest 720 must be dropped"
    );

    let response = get(&app, "/api/v1/live/sondes/UNKNOWN", &jar, IP_SONDE).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "not_found");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_workers_requires_admin(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());

    seed_user(
        &state.db,
        "worker-viewer",
        "worker viewer password",
        Role::User,
        true,
    )
    .await;
    let mut user_jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut user_jar,
        IP_WORKERS_USER,
        "worker-viewer",
        "worker viewer password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = get(&app, "/api/v1/admin/workers", &user_jar, IP_WORKERS_USER).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = get(
        &app,
        "/api/v1/admin/workers",
        &CookieJar::default(),
        IP_WORKERS_UNAUTH,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_workers_returns_derived_health(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WORKERS_ADMIN,
        "workers-admin",
        "workers admin password",
    )
    .await;

    sqlx::query(
        "INSERT INTO worker_heartbeats (\
             worker, status, expected_interval_secs, last_started_at, \
             last_finished_at, last_success_at, last_error, items_seen, items_changed\
         ) VALUES \
             ('brandmeister', 'OK', 60, now() - interval '1 minute', \
              now() - interval '30 seconds', now() - interval '30 seconds', NULL, 120, 4), \
             ('degraded-fresh', 'DEGRADED', 60, now() - interval '1 minute', \
              now() - interval '45 seconds', now() - interval '30 seconds', NULL, 8, 2), \
             ('failed-first', 'FAILED', NULL, now() - interval '2 minutes', \
              now() - interval '1 minute', NULL, 'invalid token', 0, 0), \
             ('no-interval', 'OK', NULL, now() - interval '2 minutes', \
              now() - interval '1 minute', now() - interval '30 seconds', NULL, 3, 1), \
             ('running-first', 'RUNNING', 60, now() - interval '1 minute', \
              NULL, NULL, NULL, 0, 0), \
             ('sondehub', 'FAILED', 60, now() - interval '10 minutes', \
              now() - interval '9 minutes', now() - interval '10 minutes', \
              'connection refused', 7, 0), \
             ('unknown-first', 'UNKNOWN', 120, now() - interval '1 minute', \
              NULL, NULL, NULL, 0, 0), \
             ('unknown-worker', 'UNKNOWN', NULL, NULL, NULL, NULL, NULL, 0, 0), \
             ('web-sdr', 'OK', 60, now() - interval '30 minutes', \
              now() - interval '29 minutes', now() - interval '20 minutes', NULL, 10, 1), \
             ('zero-interval', 'OK', 0, now() - interval '2 minutes', \
              now() - interval '1 minute', now() - interval '30 seconds', NULL, 5, 1)",
    )
    .execute(&state.db)
    .await
    .expect("worker heartbeats are inserted");

    let response = get(&app, "/api/v1/admin/workers", &jar, IP_WORKERS_ADMIN).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );

    let body = body_json(response).await;
    let workers = body["workers"].as_array().expect("workers array");
    let names: Vec<&str> = workers
        .iter()
        .map(|worker| worker["worker"].as_str().expect("worker name"))
        .collect();
    assert_eq!(
        names,
        vec![
            "brandmeister",
            "degraded-fresh",
            "failed-first",
            "no-interval",
            "running-first",
            "sondehub",
            "unknown-first",
            "unknown-worker",
            "web-sdr",
            "zero-interval"
        ],
        "workers must be ordered by worker name"
    );

    let healthy = &workers[0];
    assert_eq!(healthy["status"], "OK");
    assert_eq!(healthy["expected_interval_secs"], 60);
    assert!(healthy["last_started_at"].is_string());
    assert!(healthy["last_finished_at"].is_string());
    assert!(healthy["last_success_at"].is_string());
    assert!(healthy["last_error"].is_null());
    assert_eq!(healthy["items_seen"], 120);
    assert_eq!(healthy["items_changed"], 4);
    let age = healthy["age_seconds"].as_i64().expect("age_seconds");
    assert!((20..=120).contains(&age), "unexpected age_seconds: {age}");
    assert_eq!(healthy["healthy"], true);

    // A recent success is fresh regardless of status, matching the health loop;
    // a DEGRADED row with a recent success must not be reported unhealthy.
    let degraded_fresh = &workers[1];
    assert_eq!(degraded_fresh["status"], "DEGRADED");
    assert_eq!(degraded_fresh["expected_interval_secs"], 60);
    assert!(degraded_fresh["last_success_at"].is_string());
    assert_eq!(
        degraded_fresh["healthy"], true,
        "a DEGRADED worker with a recent success is fresh"
    );

    // A failed first run is unhealthy even without a declared cadence, matching
    // the health loop's permanent-failure exception.
    let failed_first = &workers[2];
    assert_eq!(failed_first["status"], "FAILED");
    assert_eq!(failed_first["expected_interval_secs"], 0);
    assert!(failed_first["last_success_at"].is_null());
    assert!(failed_first["age_seconds"].is_null());
    assert_eq!(failed_first["healthy"], false);
    assert_eq!(failed_first["last_error"], "invalid token");

    // A recent success with no declared cadence has unknown health, matching
    // the health loop.
    let no_interval = &workers[3];
    assert_eq!(no_interval["status"], "OK");
    assert_eq!(no_interval["expected_interval_secs"], 0);
    assert!(no_interval["age_seconds"].as_i64().is_some());
    assert_eq!(no_interval["healthy"], Value::Null);

    // A first run that has not succeeded and has a declared cadence is unknown,
    // not unhealthy, matching the health loop.
    let running_first = &workers[4];
    assert_eq!(running_first["status"], "RUNNING");
    assert_eq!(running_first["expected_interval_secs"], 60);
    assert!(running_first["last_success_at"].is_null());
    assert!(running_first["age_seconds"].is_null());
    assert_eq!(running_first["healthy"], Value::Null);

    let failed = &workers[5];
    assert_eq!(failed["status"], "FAILED");
    assert_eq!(failed["last_error"], "connection refused");
    assert!(failed["age_seconds"].as_i64().is_some());
    assert_eq!(failed["healthy"], false);

    // An UNKNOWN first run with a declared cadence is still unknown.
    let unknown_first = &workers[6];
    assert_eq!(unknown_first["status"], "UNKNOWN");
    assert_eq!(unknown_first["expected_interval_secs"], 120);
    assert!(unknown_first["last_success_at"].is_null());
    assert!(unknown_first["age_seconds"].is_null());
    assert_eq!(unknown_first["healthy"], Value::Null);

    let unknown = &workers[7];
    assert_eq!(unknown["status"], "UNKNOWN");
    assert_eq!(unknown["expected_interval_secs"], 0);
    assert!(unknown["last_success_at"].is_null());
    assert!(unknown["age_seconds"].is_null());
    assert_eq!(unknown["healthy"], Value::Null);

    let stale = &workers[8];
    assert_eq!(stale["status"], "OK");
    let age = stale["age_seconds"].as_i64().expect("stale age_seconds");
    assert!(age >= 600, "unexpected stale age_seconds: {age}");
    assert_eq!(
        stale["healthy"], false,
        "an OK worker older than the freshness window is unhealthy"
    );

    // A non-positive declared cadence is also unknown, not healthy.
    let zero_interval = &workers[9];
    assert_eq!(zero_interval["status"], "OK");
    assert_eq!(zero_interval["expected_interval_secs"], 0);
    assert!(zero_interval["age_seconds"].as_i64().is_some());
    assert_eq!(zero_interval["healthy"], Value::Null);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_crud_is_admin_only(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_ADMIN,
        "websdr-admin",
        "websdr admin password",
    )
    .await;

    seed_user(
        &state.db,
        "websdr-viewer",
        "websdr viewer password",
        Role::User,
        true,
    )
    .await;
    let mut user_jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut user_jar,
        IP_WEBSDR_USER,
        "websdr-viewer",
        "websdr viewer password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    // A normal user cannot read or mutate the receiver list.
    let response = get(&app, "/api/v1/admin/web-sdrs", &user_jar, IP_WEBSDR_USER).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/web-sdrs",
        &user_jar,
        IP_WEBSDR_USER,
        json!({"name": "Nope", "url": "https://sdr.example.test/"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Anonymous callers are rejected before the admin layer.
    let response = get(
        &app,
        "/api/v1/admin/web-sdrs",
        &CookieJar::default(),
        IP_WEBSDR_UNAUTH,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // An inactive receiver is still visible to admins.
    let inactive_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (\
             name, url, location_name, bands, source, is_active, created_by\
         ) VALUES (\
             'Stary WebSDR', 'https://old.example.test/', 'Kraków', '40m', \
             'KIWISDR', false, $1\
         ) RETURNING id",
    )
    .bind(admin_id)
    .fetch_one(&state.db)
    .await
    .expect("inactive receiver is inserted");

    let response = get(&app, "/api/v1/admin/web-sdrs", &jar, IP_WEBSDR_ADMIN).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = body_json(response).await;
    let receivers = body["receivers"].as_array().expect("receivers array");
    assert_eq!(receivers.len(), 1);
    assert_eq!(receivers[0]["id"], inactive_id.to_string());
    assert_eq!(receivers[0]["is_active"], false);

    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/web-sdrs",
        &jar,
        IP_WEBSDR_ADMIN,
        json!({
            "name": "Nowy WebSDR",
            "url": "https://sdr.example.test:8073/",
            "lat": 52.2297,
            "lon": 21.0122,
            "location_name": "Warszawa",
            "bands": "80m,40m",
            "notes": "Operator SP5ABC"
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = body_json(response).await;
    assert_eq!(created["name"], "Nowy WebSDR");
    assert_eq!(created["url"], "https://sdr.example.test:8073/");
    assert_eq!(created["location_name"], "Warszawa");
    assert_eq!(created["bands"], "80m,40m");
    assert_eq!(created["notes"], "Operator SP5ABC");
    assert_eq!(created["status"], "UNKNOWN");
    assert_eq!(created["is_active"], true);
    assert_eq!(created["users"], Value::Null);
    assert!(created["last_checked_at"].is_null());
    assert!(created["last_online_at"].is_null());
    assert!((created["location"]["lat"].as_f64().expect("lat") - 52.2297).abs() < 1e-6);
    assert!((created["location"]["lon"].as_f64().expect("lon") - 21.0122).abs() < 1e-6);
    let created_id = created["id"].as_str().expect("created id").to_string();
    let created_uuid = Uuid::parse_str(&created_id).expect("uuid");

    // A normal user cannot update or delete a receiver either.
    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{created_id}"),
        &user_jar,
        IP_WEBSDR_USER,
        json!({"name": "Nope"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/admin/web-sdrs/{created_id}"),
            IP_WEBSDR_USER,
            &user_jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let stored: (Option<Uuid>, String) =
        sqlx::query_as("SELECT created_by, source FROM web_sdr_receivers WHERE id = $1")
            .bind(created_uuid)
            .fetch_one(&state.db)
            .await
            .expect("created receiver row");
    assert_eq!(stored.0, Some(admin_id), "created_by must be the admin");
    assert_eq!(stored.1, "MANUAL");

    let response = get(&app, "/api/v1/admin/web-sdrs", &jar, IP_WEBSDR_ADMIN).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let receivers = body["receivers"].as_array().expect("receivers array");
    assert_eq!(receivers.len(), 2, "inactive receivers are included");
    let names: Vec<&str> = receivers
        .iter()
        .map(|receiver| receiver["name"].as_str().expect("receiver name"))
        .collect();
    assert_eq!(names, vec!["Nowy WebSDR", "Stary WebSDR"]);

    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{created_id}"),
        &jar,
        IP_WEBSDR_ADMIN,
        json!({
            "name": "Zmieniony WebSDR",
            "bands": "20m",
            "location_name": "",
            "notes": null,
            "is_active": false
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let updated = body_json(response).await;
    assert_eq!(updated["id"], created_id);
    assert_eq!(updated["name"], "Zmieniony WebSDR");
    assert_eq!(updated["bands"], "20m");
    assert_eq!(
        updated["location_name"],
        Value::Null,
        "empty text clears the field"
    );
    assert_eq!(updated["notes"], Value::Null, "null clears the field");
    assert_eq!(updated["is_active"], false);
    assert_eq!(updated["url"], "https://sdr.example.test:8073/");
    assert!(
        updated["location"]["lat"].is_number(),
        "an omitted location is unchanged"
    );

    let response = get(&app, "/api/v1/admin/web-sdrs", &jar, IP_WEBSDR_ADMIN).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(
        body["receivers"].as_array().expect("receivers array").len(),
        2,
        "deactivated receivers remain visible to admins"
    );

    // Reactivating flips both the response and the stored row.
    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{created_id}"),
        &jar,
        IP_WEBSDR_ADMIN,
        json!({"is_active": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let reactivated = body_json(response).await;
    assert_eq!(reactivated["is_active"], true);
    let stored_active: bool =
        sqlx::query_scalar("SELECT is_active FROM web_sdr_receivers WHERE id = $1")
            .bind(created_uuid)
            .fetch_one(&state.db)
            .await
            .expect("stored active flag");
    assert!(stored_active, "reactivation must be stored");

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/admin/web-sdrs/{created_id}"),
            IP_WEBSDR_ADMIN,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes()
            .len(),
        0
    );

    let response = get(&app, "/api/v1/admin/web-sdrs", &jar, IP_WEBSDR_ADMIN).await;
    let body = body_json(response).await;
    let receivers = body["receivers"].as_array().expect("receivers array");
    assert_eq!(receivers.len(), 1);
    assert_eq!(receivers[0]["id"], inactive_id.to_string());

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/admin/web-sdrs/{created_id}"),
            IP_WEBSDR_ADMIN,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{}", Uuid::new_v4()),
        &jar,
        IP_WEBSDR_ADMIN,
        json!({"name": "Brak"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_rejects_duplicate_url(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_DUPLICATE,
        "websdr-duplicate-admin",
        "websdr duplicate password",
    )
    .await;

    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/web-sdrs",
        &jar,
        IP_WEBSDR_DUPLICATE,
        json!({"name": "Pierwszy", "url": "https://sdr.example.test:8073/"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    // The duplicate differs only before normalization, which must still hit the
    // unique constraint.
    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/web-sdrs",
        &jar,
        IP_WEBSDR_DUPLICATE,
        json!({"name": "Duplikat", "url": "HTTPS://SDR.EXAMPLE.TEST:8073"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "conflict", "{body}");
    assert_eq!(
        body["error"]["message"], "odbiornik z tym URL już istnieje",
        "{body}"
    );

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_receivers")
        .fetch_one(&state.db)
        .await
        .expect("receiver count");
    assert_eq!(count, 1, "the duplicate must not be stored");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_rejects_empty_patch(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_EMPTY_PATCH,
        "websdr-empty-admin",
        "websdr empty password",
    )
    .await;

    let receiver_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (name, url, source, created_by) \
         VALUES ('Bez zmian', 'https://empty.example.test/', 'MANUAL', $1) \
         RETURNING id",
    )
    .bind(admin_id)
    .fetch_one(&state.db)
    .await
    .expect("receiver is inserted");

    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{receiver_id}"),
        &jar,
        IP_WEBSDR_EMPTY_PATCH,
        json!({}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "bad_request", "{body}");
    assert_eq!(
        body["error"]["message"], "podaj co najmniej jedno pole odbiornika",
        "{body}"
    );

    let name: String = sqlx::query_scalar("SELECT name FROM web_sdr_receivers WHERE id = $1")
        .bind(receiver_id)
        .fetch_one(&state.db)
        .await
        .expect("stored receiver");
    assert_eq!(name, "Bez zmian");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_missing_receiver_is_localized(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_MISSING,
        "websdr-missing-admin",
        "websdr missing password",
    )
    .await;

    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{}", Uuid::new_v4()),
        &jar,
        IP_WEBSDR_MISSING,
        json!({"name": "x"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "not_found", "{body}");
    assert_eq!(
        body["error"]["message"], "nie znaleziono odbiornika WebSDR",
        "{body}"
    );

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_receivers")
        .fetch_one(&state.db)
        .await
        .expect("receiver count");
    assert_eq!(count, 0, "a missing receiver must not be created");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_localizes_field_validation(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_LOCALE,
        "websdr-locale-admin",
        "websdr locale password",
    )
    .await;

    let too_long_location_name = "a".repeat(256);
    for (label, payload, expected) in [
        (
            "too-long location name",
            json!({
                "name": "Lokalizacja",
                "url": "https://locale.example.test/",
                "location_name": too_long_location_name,
            }),
            "nazwa lokalizacji jest za długa",
        ),
        (
            "invalid latitude",
            json!({
                "name": "Szerokość",
                "url": "https://locale.example.test/",
                "lat": 91.0,
                "lon": 21.0,
            }),
            "szerokość geograficzna musi być liczbą skończoną z zakresu -90 do 90",
        ),
        (
            "invalid longitude",
            json!({
                "name": "Długość",
                "url": "https://locale.example.test/",
                "lat": 52.0,
                "lon": 181.0,
            }),
            "długość geograficzna musi być liczbą skończoną z zakresu -180 do 180",
        ),
    ] {
        let response = send_json(
            &app,
            Method::POST,
            "/api/v1/admin/web-sdrs",
            &jar,
            IP_WEBSDR_LOCALE,
            payload,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{label}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{label}: {body}");
        assert_eq!(body["error"]["message"], expected, "{label}: {body}");
    }

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_receivers")
        .fetch_one(&state.db)
        .await
        .expect("receiver count");
    assert_eq!(count, 0, "invalid receivers must not be created");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_delete_cascades_checks(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_CASCADE,
        "websdr-cascade-admin",
        "websdr cascade password",
    )
    .await;

    let receiver_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (name, url, source, created_by) \
         VALUES ('Kasowany', 'https://cascade.example.test/', 'MANUAL', $1) \
         RETURNING id",
    )
    .bind(admin_id)
    .fetch_one(&state.db)
    .await
    .expect("receiver is inserted");

    sqlx::query(
        "INSERT INTO web_sdr_checks (receiver_id, status, http_status, latency_ms, users) \
         VALUES ($1, 'ONLINE', 200, 42, 3)",
    )
    .bind(receiver_id)
    .execute(&state.db)
    .await
    .expect("receiver check is inserted");

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/admin/web-sdrs/{receiver_id}"),
            IP_WEBSDR_CASCADE,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let checks: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_checks")
        .fetch_one(&state.db)
        .await
        .expect("check count");
    assert_eq!(checks, 0, "web_sdr_checks rows must cascade on delete");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_rejects_private_url(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_PRIVATE,
        "websdr-private-admin",
        "websdr private password",
    )
    .await;

    for url in [
        "http://127.0.0.1:8073/",
        "http://localhost:8073/",
        "http://sdr.localhost/",
        "http://10.0.0.1/",
        "http://192.168.1.20/",
        "http://172.16.0.1/",
        "http://100.64.0.1/",
        "http://100.127.255.254/",
        "http://198.18.0.1/",
        "http://240.0.0.1/",
        "http://255.255.255.255/",
        "http://169.254.169.254/",
        "http://224.0.0.1/",
        "http://0.0.0.0/",
        "http://[::1]/",
        "http://[fc00::1]/",
        "http://[fe80::1]/",
        "http://[::127.0.0.1]/",
        "http://[64:ff9b::a00:1]/",
        "http://[2002:0a00:0001::]/",
        "http://[2001:0000::1]/",
        "http://user:pass@example.test/sdr",
        "file:///etc/passwd",
        "ftp://example.test/receiver",
    ] {
        let response = send_json(
            &app,
            Method::POST,
            "/api/v1/admin/web-sdrs",
            &jar,
            IP_WEBSDR_PRIVATE,
            json!({"name": format!("Odrzut {url}"), "url": url}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{url}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{url}: {body}");
    }

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_receivers")
        .fetch_one(&state.db)
        .await
        .expect("receiver count");
    assert_eq!(count, 0, "rejected URLs must not be stored");

    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/web-sdrs",
        &jar,
        IP_WEBSDR_PRIVATE,
        json!({"name": "Publiczny", "url": "https://sdr.example.test/"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = body_json(response).await;
    let id = created["id"].as_str().expect("created id");

    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{id}"),
        &jar,
        IP_WEBSDR_PRIVATE,
        json!({"url": "http://127.0.0.1:8073/"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let stored: String = sqlx::query_scalar("SELECT url FROM web_sdr_receivers WHERE id = $1")
        .bind(Uuid::parse_str(id).expect("uuid"))
        .fetch_one(&state.db)
        .await
        .expect("stored url");
    assert_eq!(stored, "https://sdr.example.test/");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_responses_omit_internal_fields(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_FIELDS,
        "websdr-fields-admin",
        "websdr fields password",
    )
    .await;

    let receiver_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (\
             name, url, location, location_name, bands, status, users, notes, \
             source, is_active, created_by, last_checked_at\
         ) VALUES (\
             'Polski WebSDR', 'https://sdr.example.test/', \
             ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography, \
             'Warszawa', '80m', 'ONLINE', 7, 'Notatka operatora', \
             'KIWISDR', true, $1, now()\
         ) RETURNING id",
    )
    .bind(admin_id)
    .fetch_one(&state.db)
    .await
    .expect("receiver is inserted");

    let response = get(&app, "/api/v1/admin/web-sdrs", &jar, IP_WEBSDR_FIELDS).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let receiver = &body["receivers"].as_array().expect("receivers array")[0];
    assert_eq!(receiver["id"], receiver_id.to_string());
    assert_eq!(receiver["name"], "Polski WebSDR");
    assert_eq!(receiver["notes"], "Notatka operatora");
    assert_eq!(receiver["is_active"], true);

    let keys = receiver_keys(receiver);
    for internal in [
        "source",
        "created_by",
        "raw",
        "password_hash",
        "created_at",
        "updated_at",
    ] {
        assert!(
            !keys.iter().any(|key| key == internal),
            "receiver response must not expose {internal}: {keys:?}"
        );
    }

    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/web-sdrs",
        &jar,
        IP_WEBSDR_FIELDS,
        json!({"name": "Drugi", "url": "https://drugi.example.test/", "notes": "opis"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = body_json(response).await;
    let keys = receiver_keys(&created);
    assert!(!keys.iter().any(|key| key == "source"), "{keys:?}");
    assert!(!keys.iter().any(|key| key == "created_by"), "{keys:?}");
    let created_id = created["id"].as_str().expect("created id");

    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{created_id}"),
        &jar,
        IP_WEBSDR_FIELDS,
        json!({"is_active": false}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let updated = body_json(response).await;
    let keys = receiver_keys(&updated);
    assert!(!keys.iter().any(|key| key == "source"), "{keys:?}");
    assert!(!keys.iter().any(|key| key == "created_by"), "{keys:?}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_web_sdr_normalizes_urls(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEBSDR_NORMALIZE,
        "websdr-normalize-admin",
        "websdr normalize password",
    )
    .await;

    let mut created_ids = Vec::new();
    for (index, (raw, expected)) in [
        ("HTTP://example.com/", "http://example.com/"),
        ("http:/example.org", "http://example.org/"),
        ("http:example.net", "http://example.net/"),
        (r"http:\\example.edu", "http://example.edu/"),
        ("HTTPS://Example.COM/sdr", "https://example.com/sdr"),
    ]
    .into_iter()
    .enumerate()
    {
        let response = send_json(
            &app,
            Method::POST,
            "/api/v1/admin/web-sdrs",
            &jar,
            IP_WEBSDR_NORMALIZE,
            json!({"name": format!("Odbiornik {index}"), "url": raw}),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::CREATED,
            "{raw} must be accepted and normalized"
        );

        let created = body_json(response).await;
        assert_eq!(created["url"], expected, "{raw} response URL");
        let id = created["id"].as_str().expect("created id").to_string();
        let stored: String = sqlx::query_scalar("SELECT url FROM web_sdr_receivers WHERE id = $1")
            .bind(Uuid::parse_str(&id).expect("uuid"))
            .fetch_one(&state.db)
            .await
            .expect("stored receiver URL");
        assert_eq!(stored, expected, "{raw} stored URL");
        created_ids.push(id);
    }

    let response = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/web-sdrs/{}", created_ids[0]),
        &jar,
        IP_WEBSDR_NORMALIZE,
        json!({"url": "HTTPS://Example.COM/nowy"}),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "PATCH must normalize the URL instead of failing the database CHECK"
    );
    let updated = body_json(response).await;
    assert_eq!(updated["url"], "https://example.com/nowy");

    let stored: String = sqlx::query_scalar("SELECT url FROM web_sdr_receivers WHERE id = $1")
        .bind(Uuid::parse_str(&created_ids[0]).expect("uuid"))
        .fetch_one(&state.db)
        .await
        .expect("stored receiver URL");
    assert_eq!(stored, "https://example.com/nowy");
}
