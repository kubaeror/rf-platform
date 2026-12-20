//! Phase Wave 2 satellite pass prediction API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test satellite_passes -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, body_text, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.251";
const IP_VALIDATION: &str = "198.51.100.252";
const IP_RESPONSE: &str = "198.51.100.253";

const ISS_LINE1: &str = "1 25544U 98067A   26340.50000000  .00016717  00000-0  10270-3 0  9007";
const ISS_LINE2: &str = "2 25544  51.6416 247.4627 0006703 130.5360 325.0288 15.72125391563537";

const PASSES_URI: &str = "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn seed_iss_with_tle(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO satellites
             (norad_cat_id, name, status, tle_line1, tle_line2, tle_epoch, tle_source)
         VALUES
             (25544, 'ISS', 'IN_ORBIT', $1, $2, $3, 'CELESTRAK'),
             (7530, 'OSCAR 7', 'IN_ORBIT', NULL, NULL, NULL, NULL),
             (11111, 'BROKEN TLE', 'IN_ORBIT',
              '1 ' || repeat('X', 67), '2 ' || repeat('X', 67), $3, 'CELESTRAK')",
    )
    .bind(ISS_LINE1)
    .bind(ISS_LINE2)
    .bind(Utc::now())
    .execute(pool)
    .await
    .expect("seed satellites");
}

fn parse_time(value: &serde_json::Value) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value.as_str().expect("timestamp string"))
        .expect("valid RFC3339")
        .with_timezone(&Utc)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_passes_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, PASSES_URI, &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_passes_validate_query_and_satellite_state(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "satellite-passes-admin",
        "satellite passes password",
    )
    .await;
    seed_iss_with_tle(&state.db).await;

    for uri in [
        "/api/v1/satellites/25544/passes",
        "/api/v1/satellites/25544/passes?lat=52.2297",
        "/api/v1/satellites/25544/passes?lon=21.0122",
        "/api/v1/satellites/25544/passes?lat=91&lon=21.0122",
        "/api/v1/satellites/25544/passes?lat=-91&lon=21.0122",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=181",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=-181",
        "/api/v1/satellites/25544/passes?lat=abc&lon=21.0122",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&hours=0",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&hours=73",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&hours=abc",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&min_elevation_deg=-1",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&min_elevation_deg=91",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&min_elevation_deg=abc",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&limit=0",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&limit=51",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&limit=abc",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&as_of=2026-01-01",
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&unknown=1",
    ] {
        let response = get(&app, uri, &jar, IP_VALIDATION).await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{uri} must be rejected"
        );
    }

    let unknown = get(
        &app,
        "/api/v1/satellites/99999/passes?lat=52.2297&lon=21.0122",
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let no_tle = get(
        &app,
        "/api/v1/satellites/7530/passes?lat=52.2297&lon=21.0122",
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(no_tle.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let no_tle_body = body_json(no_tle).await;
    assert_eq!(no_tle_body["error"]["code"], "satellite_has_no_tle");

    let malformed_tle = get(
        &app,
        "/api/v1/satellites/11111/passes?lat=52.2297&lon=21.0122",
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(malformed_tle.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let malformed_body = body_json(malformed_tle).await;
    assert_eq!(malformed_body["error"]["code"], "satellite_has_no_tle");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_passes_return_predictions_without_exposing_tle(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RESPONSE,
        "satellite-passes-response-admin",
        "satellite passes response password",
    )
    .await;
    seed_iss_with_tle(&state.db).await;

    let response = get(
        &app,
        "/api/v1/satellites/25544/passes?lat=52.2297&lon=21.0122&hours=72&min_elevation_deg=5&limit=20",
        &jar,
        IP_RESPONSE,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let raw = body_text(response).await;
    assert!(
        !raw.contains("25544U") && !raw.contains("tle_line") && !raw.contains(ISS_LINE2),
        "TLE lines must never be exposed: {raw}"
    );

    let body = serde_json::from_str::<serde_json::Value>(&raw).expect("json body");
    assert_eq!(body["norad_cat_id"], 25544);
    assert_eq!(body["observer"]["lat"], 52.2297);
    assert_eq!(body["observer"]["lon"], 21.0122);
    assert_eq!(body["hours"], 72);
    assert_eq!(body["min_elevation_deg"], 5.0);

    let generated_at = parse_time(&body["generated_at"]);
    assert!((generated_at - Utc::now()).num_seconds().abs() < 30);

    let passes = body["passes"].as_array().expect("passes array");
    assert!(!passes.is_empty(), "72h of ISS passes should be non-empty");
    assert!(passes.len() <= 20);

    let mut previous_los = None;
    for pass in passes {
        for field in [
            "aos_at",
            "los_at",
            "max_elevation_at",
            "max_elevation_deg",
            "aos_azimuth_deg",
            "los_azimuth_deg",
            "max_azimuth_deg",
            "duration_secs",
        ] {
            assert!(!pass[field].is_null(), "pass is missing {field}");
        }

        let aos = parse_time(&pass["aos_at"]);
        let los = parse_time(&pass["los_at"]);
        let max_at = parse_time(&pass["max_elevation_at"]);
        assert!(aos >= generated_at - Duration::seconds(1));
        assert!(los <= generated_at + Duration::hours(72) + Duration::seconds(1));
        assert!(aos < max_at && max_at < los);
        if let Some(previous_los) = previous_los {
            assert!(previous_los <= aos, "passes are ordered");
        }
        previous_los = Some(los);

        assert!(pass["max_elevation_deg"].as_f64().unwrap() >= 5.0);
        assert!(pass["duration_secs"].as_i64().unwrap() > 0);
        for field in ["aos_azimuth_deg", "los_azimuth_deg", "max_azimuth_deg"] {
            let azimuth = pass[field].as_f64().unwrap();
            assert!((0.0..=360.0).contains(&azimuth), "{field} = {azimuth}");
        }
    }

    let defaults = body_json(get(&app, PASSES_URI, &jar, IP_RESPONSE).await).await;
    assert_eq!(defaults["hours"], 24);
    assert_eq!(defaults["min_elevation_deg"], 10.0);
    assert!(defaults["passes"].as_array().unwrap().len() <= 20);

    let limited = body_json(
        get(
            &app,
            &format!("{PASSES_URI}&hours=72&limit=1"),
            &jar,
            IP_RESPONSE,
        )
        .await,
    )
    .await;
    assert!(limited["passes"].as_array().unwrap().len() <= 1);
}

const ICS_URI: &str = "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122";

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_passes_ics_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, ICS_URI, &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_passes_ics_validate_and_render_calendar(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "satellite-ics-admin",
        "satellite ics password",
    )
    .await;
    seed_iss_with_tle(&state.db).await;

    for uri in [
        "/api/v1/satellites/25544/passes.ics",
        "/api/v1/satellites/25544/passes.ics?lat=52.2297",
        "/api/v1/satellites/25544/passes.ics?lon=21.0122",
        "/api/v1/satellites/25544/passes.ics?lat=91&lon=21.0122",
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=181",
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&hours=0",
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&hours=73",
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&min_elevation_deg=91",
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&limit=51",
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&as_of=2026-01-01",
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&unknown=1",
    ] {
        let response = get(&app, uri, &jar, IP_VALIDATION).await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{uri} must be rejected"
        );
    }

    let unknown = get(
        &app,
        "/api/v1/satellites/99999/passes.ics?lat=52.2297&lon=21.0122",
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let no_tle = get(
        &app,
        "/api/v1/satellites/7530/passes.ics?lat=52.2297&lon=21.0122",
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(no_tle.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let no_tle_body = body_json(no_tle).await;
    assert_eq!(no_tle_body["error"]["code"], "satellite_has_no_tle");

    let malformed = get(
        &app,
        "/api/v1/satellites/11111/passes.ics?lat=52.2297&lon=21.0122",
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(malformed.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let malformed_body = body_json(malformed).await;
    assert_eq!(malformed_body["error"]["code"], "satellite_has_no_tle");

    let response = get(
        &app,
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&hours=72&min_elevation_deg=5&limit=5",
        &jar,
        IP_RESPONSE,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    assert_eq!(
        content_type.as_deref(),
        Some("text/calendar; charset=utf-8")
    );
    let disposition = response
        .headers()
        .get("content-disposition")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
        .expect("content disposition");
    let date = Utc::now().format("%Y%m%d").to_string();
    assert_eq!(
        disposition,
        format!("attachment; filename=\"rf-passes-25544-{date}.ics\"")
    );
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );

    let raw = body_text(response).await;
    assert!(!raw.contains("25544U") && !raw.contains(ISS_LINE2));
    assert!(raw.starts_with(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//RF Platform//Satellite Passes//PL\r\nCALSCALE:GREGORIAN\r\nX-WR-CALNAME:Rf Platform — przeloty ISS\r\n"
    ));
    assert!(raw.ends_with("END:VCALENDAR\r\n"));
    assert!(raw.contains("BEGIN:VEVENT\r\n"));
    assert!(raw.contains("UID:rf-pass-25544-"));
    assert!(raw.contains("@rf-platform\r\n"));
    assert!(raw.contains("SUMMARY:Przelot ISS\r\n"));
    assert!(raw.contains("CATEGORIES:SATELLITE\r\n"));
    assert!(raw.contains("DESCRIPTION:Maks. elewacja "));
    assert!(raw.contains("\\, azymut AOS "));
    assert!(raw.contains("END:VEVENT\r\n"));
    assert!(
        !raw.replace("\r\n", "").contains('\n'),
        "calendar lines must use CRLF only"
    );
    for line in raw.split("\r\n") {
        assert!(
            line.len() <= 75,
            "folded calendar line exceeds 75 octets: {} bytes: {line}",
            line.len()
        );
    }
    let event_count = raw.matches("BEGIN:VEVENT").count();
    assert!((1..=5).contains(&event_count));

    let empty = get(
        &app,
        "/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&min_elevation_deg=90",
        &jar,
        IP_RESPONSE,
    )
    .await;
    assert_eq!(empty.status(), StatusCode::OK);
    let empty_body = body_text(empty).await;
    assert!(empty_body.starts_with("BEGIN:VCALENDAR\r\n"));
    assert!(empty_body.ends_with("END:VCALENDAR\r\n"));
    assert!(!empty_body.contains("BEGIN:VEVENT"));
}
