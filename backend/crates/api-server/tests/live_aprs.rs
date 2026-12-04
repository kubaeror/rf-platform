//! APRS live JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test live_aprs -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "198.51.100.120";
const IP_LIST: &str = "198.51.100.121";
const IP_DETAIL: &str = "198.51.100.122";
const IP_FILTER: &str = "198.51.100.123";
const IP_AS_OF: &str = "198.51.100.124";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> axum::response::Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn seed_aprs(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO live_aprs
             (callsign, base_callsign, ssid, packet_type, lat, lon, location,
              symbol_table, symbol_code, comment, weather, observed_at,
              last_seen_at, first_seen_at, packet_count, raw, confidence,
              attribution)
         VALUES
             ('SQ9IAB-13', 'SQ9IAB', '13', 'WEATHER', 49.9815, 20.072167,
              ST_SetSRID(ST_MakePoint(20.072167, 49.9815), 4326)::geography,
              '/', '_', 'op. Rafal QRV SR9OA',
              '{\"wind_dir_deg\":0,\"temp_c\":0.56,\"humidity_pct\":85,\"pressure_hpa\":1051.1}'::jsonb,
              now() - interval '2 minutes', now() - interval '1 minute',
              now() - interval '4 hours', 42,
              jsonb_build_object('tnc2', 'raw payload must not leak'), 'HIGH',
              'APRS-IS / T2POLAND'),
             ('SP1AKB-7', 'SP1AKB', '7', 'POSITION', 53.906833, 14.240333,
              ST_SetSRID(ST_MakePoint(14.240333, 53.906833), 4326)::geography,
              '/', '#', 'Dom#AKB',
              NULL,
              now() - interval '3 minutes', now() - interval '3 minutes',
              now() - interval '1 hour', 7,
              jsonb_build_object('tnc2', 'raw payload must not leak'), 'HIGH',
              'APRS-IS / T2POLAND'),
             ('SR9WXL', 'SR9WXL', NULL, 'TELEMETRY', NULL, NULL, NULL,
              NULL, NULL, NULL, NULL,
              NULL, now() - interval '10 minutes', now() - interval '10 minutes', 3,
              jsonb_build_object('tnc2', 'raw payload must not leak'), 'HIGH',
              'APRS-IS / T2POLAND')",
    )
    .execute(pool)
    .await
    .expect("APRS rows");

    // A stale row is outside the 36 h retention window and must not appear.
    sqlx::query(
        "INSERT INTO live_aprs
             (callsign, base_callsign, packet_type, last_seen_at, first_seen_at, raw)
         VALUES ('OLD1', 'OLD1', 'OTHER', now() - interval '40 hours',
                 now() - interval '40 hours', '{}'::jsonb)",
    )
    .execute(pool)
    .await
    .expect("stale APRS row");
}

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items array")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_aprs_requires_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state);

    for uri in [
        "/api/v1/live/aprs".to_string(),
        "/api/v1/live/aprs/SQ9IAB-13".to_string(),
    ] {
        let response = get(&app, &uri, &CookieJar::default(), IP_UNAUTH).await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{uri} must require authentication"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_aprs_list_returns_current_rows_without_raw(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "aprs-list-admin",
        "aprs list password",
    )
    .await;
    seed_aprs(&state.db).await;

    let response = get(&app, "/api/v1/live/aprs", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3, "the stale row is excluded");

    let rows = items(&body);
    assert_eq!(rows[0]["callsign"], "SQ9IAB-13");
    assert_eq!(rows[0]["packet_type"], "WEATHER");
    assert_eq!(rows[0]["position"]["lat"], 49.9815);
    assert_eq!(rows[0]["symbol"]["table"], "/");
    assert_eq!(rows[0]["symbol"]["code"], "_");
    assert_eq!(rows[0]["weather"]["temp_c"], 0.56);
    assert!(rows[0]["last_seen_at"].is_string());
    assert_eq!(rows[0]["attribution"], "APRS-IS / T2POLAND");
    for internal in ["raw", "path", "license", "first_seen_at"] {
        assert!(
            rows[0].get(internal).is_none(),
            "public list must not expose {internal}: {rows:?}"
        );
    }

    let telemetry = rows
        .iter()
        .find(|row| row["callsign"] == "SR9WXL")
        .expect("telemetry row");
    assert!(telemetry["position"].is_null());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_aprs_filters_are_validated_and_applied(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTER,
        "aprs-filter-admin",
        "aprs filter password",
    )
    .await;
    seed_aprs(&state.db).await;

    for (query, expected) in [
        ("q=SQ9", 1),
        ("q=sq9iab", 1),
        ("packet_type=WEATHER", 1),
        ("packet_type=position", 1),
        ("bbox=19.9,49.9,20.2,50.0", 1),
        ("bbox=0,0,1,1", 0),
        ("since=1", 3),
    ] {
        let response = get(&app, &format!("/api/v1/live/aprs?{query}"), &jar, IP_FILTER).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        assert_eq!(body_json(response).await["total"], expected, "{query}");
    }

    for query in [
        "packet_type=NOPE",
        "bbox=1,2,3",
        "bbox=1,2,3,200",
        "since=not-a-number",
    ] {
        let response = get(&app, &format!("/api/v1/live/aprs?{query}"), &jar, IP_FILTER).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_aprs_detail_returns_provenance_and_rejects_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "aprs-detail-admin",
        "aprs detail password",
    )
    .await;
    seed_aprs(&state.db).await;

    let response = get(&app, "/api/v1/live/aprs/sq9iab-13", &jar, IP_DETAIL).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["callsign"], "SQ9IAB-13");
    assert_eq!(body["packet_count"], 42);
    assert_eq!(body["license"], "AMATEUR_RADIO_PUBLIC");
    assert_eq!(body["weather"]["humidity_pct"], 85.0);
    assert!(body["observed_at"].is_string());
    assert!(body.get("raw").is_none());

    let response = get(&app, "/api/v1/live/aprs/SQ9IAB-13", &jar, IP_DETAIL).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "lookup is case-insensitive"
    );

    let response = get(&app, "/api/v1/live/aprs/OLD1", &jar, IP_DETAIL).await;
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "rows outside the retention window are not current state"
    );

    for callsign in ["AB", "SP5ABC-123", "SP5ABC-", "SP5%20ABC"] {
        let response = get(
            &app,
            &format!("/api/v1/live/aprs/{callsign}"),
            &jar,
            IP_DETAIL,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{callsign}");
    }

    let response = get(&app, "/api/v1/live/aprs/MISSING", &jar, IP_DETAIL).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    for uri in [
        "/api/v1/live/aprs?as_of=2026-09-30".to_string(),
        "/api/v1/live/aprs/SQ9IAB-13?as_of=2026-09-30".to_string(),
    ] {
        let response = get(&app, &uri, &jar, IP_AS_OF).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(
            body_json(response).await["error"]["message"],
            "as_of is not supported for live data",
            "{uri}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_aprs_fixture_route_is_current_state_only(pool: PgPool) {
    // A quick shape assertion for an empty database: an empty page, not a 404.
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AS_OF,
        "aprs-empty-admin",
        "aprs empty password",
    )
    .await;

    let response = get(&app, "/api/v1/live/aprs", &jar, IP_AS_OF).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body_json(response).await,
        json!({"items": [], "total": 0, "limit": 50, "offset": 0})
    );
}
