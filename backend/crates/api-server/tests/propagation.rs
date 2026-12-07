//! Phase C9a NOAA SWPC propagation JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test propagation -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{Duration, Utc};
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_SUMMARY: &str = "198.51.100.130";
const IP_PARTIAL: &str = "198.51.100.131";
const IP_SERIES: &str = "198.51.100.132";
const IP_DRAP: &str = "198.51.100.133";
const IP_GRID: &str = "198.51.100.134";
const IP_SOURCES: &str = "198.51.100.135";
const IP_AUTH: &str = "198.51.100.136";
const IP_ALERTS: &str = "198.51.100.137";
const IP_COMPONENT: &str = "198.51.100.138";
const IP_ROWS: &str = "198.51.100.139";
const IP_SOLAR: &str = "198.51.100.140";
const IP_F107: &str = "198.51.100.141";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

#[allow(clippy::too_many_arguments)]
async fn insert_observation(
    pool: &PgPool,
    product: &str,
    component: &str,
    valid_at: chrono::DateTime<Utc>,
    value: f64,
    unit: &str,
    quality: &str,
    fetched_at: chrono::DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO space_weather_observations
             (source_key, product, component, valid_at, value, unit, quality,
              fetched_at, raw)
         VALUES ('NOAA_SWPC', $1, $2, $3, $4, $5, $6, $7, '{}'::jsonb)",
    )
    .bind(product)
    .bind(component)
    .bind(valid_at)
    .bind(value)
    .bind(unit)
    .bind(quality)
    .bind(fetched_at)
    .execute(pool)
    .await
    .expect("insert space weather observation");
}

async fn insert_feed(
    pool: &PgPool,
    product: &str,
    last_success_at: Option<chrono::DateTime<Utc>>,
    stale_after_secs: i32,
) {
    sqlx::query(
        "INSERT INTO space_weather_feed_state
             (source_key, product, last_success_at, last_attempt_at, last_valid_at,
              expected_interval_secs, stale_after_secs)
         VALUES ('NOAA_SWPC', $1, $2, $2, $2, 300, $3)",
    )
    .bind(product)
    .bind(last_success_at)
    .bind(stale_after_secs)
    .execute(pool)
    .await
    .expect("insert feed state");
}

async fn insert_scales(pool: &PgPool, fetched_at: chrono::DateTime<Utc>) {
    sqlx::query(
        "INSERT INTO space_weather_scales
             (source_key, valid_on, issued_at, lead_day, r_scale, r_text,
              s_scale, s_text, g_scale, g_text, fetched_at)
         VALUES ('NOAA_SWPC', current_date, $1, 0, 0, 'none', 0, 'none',
                 0, 'none', $2)",
    )
    .bind(fetched_at)
    .bind(fetched_at)
    .execute(pool)
    .await
    .expect("insert scales");
}

async fn insert_alert(pool: &PgPool, product_id: &str, issue_datetime: chrono::DateTime<Utc>) {
    sqlx::query(
        "INSERT INTO space_weather_alerts
             (source_key, product_id, issue_datetime, message_code,
              serial_number, message, fetched_at)
         VALUES ('NOAA_SWPC', $1, $2, 'ALT', $1, $3, now())",
    )
    .bind(product_id)
    .bind(issue_datetime)
    .bind(format!("Alert {product_id}"))
    .execute(pool)
    .await
    .expect("insert alert");
}

#[allow(clippy::too_many_arguments)]
async fn insert_grid(
    pool: &PgPool,
    lat_min: f64,
    lat_max: f64,
    lon_min: f64,
    lon_max: f64,
    lat_step: f64,
    lon_step: f64,
    rows: i32,
    cols: i32,
    values: Vec<f32>,
    bbox_max: Option<f64>,
    bbox_mean: Option<f64>,
    fetched_at: chrono::DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO space_weather_grids
             (source_key, product, valid_at, lat_min, lat_max, lon_min, lon_max,
              lat_step, lon_step, rows, cols, grid_order, values, unit, quality,
              bbox_max, bbox_mean, fetched_at)
         VALUES ('NOAA_SWPC', 'drap_haf_1db', $1, $2, $3, $4, $5, $6, $7, $8,
                 $9, 'lat_desc_lon_asc', $10, 'MHz', 'predicted', $11, $12, $13)",
    )
    .bind(fetched_at)
    .bind(lat_min)
    .bind(lat_max)
    .bind(lon_min)
    .bind(lon_max)
    .bind(lat_step)
    .bind(lon_step)
    .bind(rows)
    .bind(cols)
    .bind(values)
    .bind(bbox_max)
    .bind(bbox_mean)
    .bind(fetched_at)
    .execute(pool)
    .await
    .expect("insert space weather grid");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn summary_returns_complete_cards_without_raw_payloads(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SUMMARY,
        "propagation-summary-admin",
        "propagation summary password",
    )
    .await;

    let now = Utc::now();
    let fresh = now - Duration::minutes(1);
    let recent = now - Duration::minutes(2);

    insert_observation(
        &state.db,
        "kp_1m",
        "",
        recent,
        5.33,
        "unitless",
        "estimated",
        fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "kp_3h",
        "",
        now - Duration::minutes(90),
        4.67,
        "unitless",
        "observed",
        fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "solar_wind_speed",
        "",
        recent,
        558.0,
        "km/s",
        "observed",
        fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "solar_wind_density",
        "",
        recent,
        6.4,
        "cm^-3",
        "observed",
        fresh,
    )
    .await;
    insert_observation(
        &state.db, "imf_bt", "", recent, 10.0, "nT", "observed", fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "imf_bz_gsm",
        "",
        recent,
        5.0,
        "nT",
        "observed",
        fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "xray_flux",
        "0.1-0.8nm",
        recent,
        7.6e-7,
        "W/m^2",
        "observed",
        fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "proton_flux",
        ">=10 MeV",
        recent,
        0.228,
        "pfu",
        "observed",
        fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "drap_haf_max",
        "poland_bbox",
        recent,
        1.1,
        "MHz",
        "predicted",
        fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "drap_haf_mean",
        "poland_bbox",
        recent,
        0.925,
        "MHz",
        "predicted",
        fresh,
    )
    .await;
    insert_observation(
        &state.db,
        "f107",
        "2800MHz",
        now - Duration::hours(20),
        127.0,
        "sfu",
        "observed",
        fresh,
    )
    .await;

    for product in [
        "kp_1m",
        "kp_3h",
        "scales",
        "solar_wind_speed_summary",
        "solar_wind_mag_summary",
        "xray_latest",
        "proton_1d",
        "drap_haf",
        "f107_summary",
        "alerts",
    ] {
        insert_feed(&state.db, product, Some(fresh), 900).await;
    }
    insert_scales(&state.db, fresh).await;
    insert_alert(&state.db, "ALT-OLDER", now - Duration::hours(2)).await;
    insert_alert(&state.db, "ALT-NEWER", now - Duration::hours(1)).await;

    let response = get(&app, "/api/v1/propagation/summary", &jar, IP_SUMMARY).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["source_key"], "NOAA_SWPC");
    assert!(body["generated_at"].is_string());

    assert!((body["geomagnetic"]["kp_estimated"].as_f64().unwrap() - 5.33).abs() < 1e-9);
    assert!((body["geomagnetic"]["kp_3h"].as_f64().unwrap() - 4.67).abs() < 1e-9);
    assert_eq!(body["geomagnetic"]["stale"], false);
    assert_eq!(body["geomagnetic"]["source_key"], "NOAA_SWPC");
    assert!(body["geomagnetic"]["as_of"].is_string());

    assert_eq!(body["scales"]["r_scale"], 0);
    assert_eq!(body["scales"]["g_text"], "none");
    assert_eq!(body["scales"]["stale"], false);

    assert!((body["solar_wind"]["speed_kms"].as_f64().unwrap() - 558.0).abs() < 1e-9);
    assert!((body["solar_wind"]["density_pcm3"].as_f64().unwrap() - 6.4).abs() < 1e-9);
    assert!((body["solar_wind"]["bt_nt"].as_f64().unwrap() - 10.0).abs() < 1e-9);
    assert!((body["solar_wind"]["bz_nt"].as_f64().unwrap() - 5.0).abs() < 1e-9);

    assert_eq!(body["xray"]["class"], "B7.6");
    assert!((body["xray"]["flux_wm2"].as_f64().unwrap() - 7.6e-7).abs() < 1e-15);

    assert!((body["proton"]["ge10mev_pfu"].as_f64().unwrap() - 0.228).abs() < 1e-9);

    assert!((body["drap"]["poland_haf_max_mhz"].as_f64().unwrap() - 1.1).abs() < 1e-9);
    assert!((body["drap"]["poland_haf_mean_mhz"].as_f64().unwrap() - 0.925).abs() < 1e-9);

    assert!((body["f107"]["sfu"].as_f64().unwrap() - 127.0).abs() < 1e-9);

    let alerts = body["alerts"]["alerts"].as_array().expect("summary alerts");
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[0]["product_id"], "ALT-NEWER");

    assert!(
        !body.to_string().contains("\"raw\""),
        "raw upstream payloads must never be exposed"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn summary_partial_data_returns_nulls_and_per_card_staleness(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PARTIAL,
        "propagation-partial-admin",
        "propagation partial password",
    )
    .await;

    let now = Utc::now();
    let stale_at = now - Duration::hours(2);
    insert_observation(
        &state.db,
        "kp_1m",
        "",
        stale_at,
        3.0,
        "unitless",
        "estimated",
        stale_at,
    )
    .await;
    insert_feed(&state.db, "kp_1m", Some(stale_at), 900).await;

    // A fresh proton card proves a missing X-ray product does not make every
    // card stale or fail the whole response.
    let fresh = now - Duration::minutes(1);
    insert_observation(
        &state.db,
        "proton_flux",
        ">=10 MeV",
        fresh,
        0.5,
        "pfu",
        "observed",
        fresh,
    )
    .await;
    insert_feed(&state.db, "proton_1d", Some(fresh), 2_700).await;

    let response = get(&app, "/api/v1/propagation/summary", &jar, IP_PARTIAL).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert!((body["geomagnetic"]["kp_estimated"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    assert_eq!(body["geomagnetic"]["stale"], true);
    assert!(body["geomagnetic"]["kp_3h"].is_null());

    assert!(body["xray"]["class"].is_null());
    assert!(body["xray"]["flux_wm2"].is_null());
    assert_eq!(body["xray"]["stale"], true);
    assert!(body["xray"]["as_of"].is_null());

    assert!((body["proton"]["ge10mev_pfu"].as_f64().unwrap() - 0.5).abs() < 1e-9);
    assert_eq!(body["proton"]["stale"], false);

    assert!(body["scales"]["g_scale"].is_null());
    assert_eq!(body["scales"]["stale"], true);
    assert!(body["drap"]["poland_haf_max_mhz"].is_null());
    assert_eq!(body["drap"]["stale"], true);
    assert_eq!(body["alerts"]["stale"], true);
    assert!(body["alerts"]["alerts"].as_array().unwrap().is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn observations_filter_by_product_window_and_limit(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SERIES,
        "propagation-series-admin",
        "propagation series password",
    )
    .await;

    let now = Utc::now();
    for (hours, value) in [(1, 4.0), (2, 3.0), (3, 2.0), (200, 9.0)] {
        insert_observation(
            &state.db,
            "kp_3h",
            "",
            now - Duration::hours(hours),
            value,
            "unitless",
            "observed",
            now - Duration::minutes(1),
        )
        .await;
    }
    insert_observation(
        &state.db,
        "kp_1m",
        "",
        now - Duration::hours(1),
        4.33,
        "unitless",
        "estimated",
        now - Duration::minutes(1),
    )
    .await;
    insert_feed(&state.db, "kp_3h", Some(now - Duration::minutes(1)), 2_700).await;

    let body = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=kp_3h&hours=48&limit=2",
            &jar,
            IP_SERIES,
        )
        .await,
    )
    .await;
    assert_eq!(body["product"], "kp_3h");
    assert_eq!(body["hours"], 48);
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items[0]["product"], "kp_3h");
    assert_eq!(items[0]["value"], 3.0, "limit keeps the newest rows");
    assert_eq!(items[1]["value"], 4.0);
    assert!(
        items[0]["valid_at"].as_str().unwrap() < items[1]["valid_at"].as_str().unwrap(),
        "series are stable and ascending by valid_at"
    );
    assert_eq!(body["stale"], false);
    assert!(body["as_of"].is_string());

    let default_window = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=kp_3h",
            &jar,
            IP_SERIES,
        )
        .await,
    )
    .await;
    assert_eq!(default_window["hours"], 168);
    assert_eq!(default_window["items"].as_array().unwrap().len(), 3);

    let only_one_minute = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=kp_1m",
            &jar,
            IP_SERIES,
        )
        .await,
    )
    .await;
    assert_eq!(only_one_minute["items"].as_array().unwrap().len(), 1);
    assert_eq!(only_one_minute["items"][0]["quality"], "estimated");

    for uri in [
        "/api/v1/propagation/observations",
        "/api/v1/propagation/observations?product=unknown",
        "/api/v1/propagation/observations?product=alerts",
        "/api/v1/propagation/observations?product=kp_3h&hours=0",
        "/api/v1/propagation/observations?product=kp_3h&hours=721",
        "/api/v1/propagation/observations?product=kp_3h&limit=0",
        "/api/v1/propagation/observations?product=kp_3h&limit=5001",
    ] {
        let response = get(&app, uri, &jar, IP_SERIES).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn series_filters_by_component_and_defaults_to_the_canonical_channel(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_COMPONENT,
        "propagation-component-admin",
        "propagation component password",
    )
    .await;

    let now = Utc::now();
    let fresh = now - Duration::minutes(1);
    for (minutes, value) in [(30, 10.0), (20, 11.0), (10, 12.0)] {
        insert_observation(
            &state.db,
            "proton_flux",
            ">=10 MeV",
            now - Duration::minutes(minutes),
            value,
            "pfu",
            "observed",
            fresh,
        )
        .await;
        insert_observation(
            &state.db,
            "proton_flux",
            ">=100 MeV",
            now - Duration::minutes(minutes),
            value * 10.0,
            "pfu",
            "observed",
            fresh,
        )
        .await;
    }
    for (minutes, flux) in [(20, 7.6e-7), (10, 8.0e-7)] {
        insert_observation(
            &state.db,
            "xray_flux",
            "0.1-0.8nm",
            now - Duration::minutes(minutes),
            flux,
            "W/m^2",
            "observed",
            fresh,
        )
        .await;
        insert_observation(
            &state.db,
            "xray_flux",
            "0.05-0.4nm",
            now - Duration::minutes(minutes),
            flux / 10.0,
            "W/m^2",
            "observed",
            fresh,
        )
        .await;
    }
    insert_feed(&state.db, "proton_1d", Some(fresh), 2_700).await;
    insert_feed(&state.db, "xray_latest", Some(fresh), 900).await;

    let protons = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=proton_flux&component=%3E%3D10%20MeV&limit=2",
            &jar,
            IP_COMPONENT,
        )
        .await,
    )
    .await;
    assert_eq!(protons["component"], ">=10 MeV");
    assert_eq!(protons["returned"], 2);
    assert_eq!(protons["limit"], 2);
    assert_eq!(protons["truncated"], true);
    let proton_items = protons["items"].as_array().unwrap();
    assert_eq!(proton_items.len(), 2);
    assert_eq!(proton_items[0]["value"], 11.0);
    assert_eq!(proton_items[1]["value"], 12.0);
    assert!(
        proton_items
            .iter()
            .all(|item| item["component"] == ">=10 MeV")
    );

    let xrays = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=xray_flux&component=0.1-0.8nm",
            &jar,
            IP_COMPONENT,
        )
        .await,
    )
    .await;
    assert_eq!(xrays["component"], "0.1-0.8nm");
    let xray_items = xrays["items"].as_array().unwrap();
    assert_eq!(xray_items.len(), 2);
    assert_eq!(xray_items[0]["value"], 7.6e-7);
    assert_eq!(xray_items[1]["value"], 8.0e-7);
    assert!(
        xray_items
            .iter()
            .all(|item| item["component"] == "0.1-0.8nm")
    );

    let canonical = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=xray_flux",
            &jar,
            IP_COMPONENT,
        )
        .await,
    )
    .await;
    assert_eq!(canonical["component"], "0.1-0.8nm");
    assert!(
        canonical["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["component"] == "0.1-0.8nm"),
        "an omitted component must not silently mix channels"
    );

    let canonical_proton = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=proton_flux",
            &jar,
            IP_COMPONENT,
        )
        .await,
    )
    .await;
    assert_eq!(canonical_proton["component"], ">=10 MeV");
    assert!(
        canonical_proton["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["component"] == ">=10 MeV")
    );

    for uri in [
        "/api/v1/propagation/observations?product=proton_flux&component=%3E%3D7%20MeV",
        "/api/v1/propagation/observations?product=kp_3h&component=%3E%3D10%20MeV",
    ] {
        let response = get(&app, uri, &jar, IP_COMPONENT).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn series_default_returns_more_than_500_rows_and_reports_truncation(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ROWS,
        "propagation-rows-admin",
        "propagation rows password",
    )
    .await;

    sqlx::query(
        "INSERT INTO space_weather_observations
             (source_key, product, component, valid_at, value, unit, quality,
              fetched_at, raw)
         SELECT 'NOAA_SWPC', 'kp_1m', '', now() - make_interval(mins => g),
                5000.0 + g, 'unitless', 'estimated', now(), '{}'::jsonb
         FROM generate_series(1, 600) AS g",
    )
    .execute(&state.db)
    .await
    .expect("insert 600 observations");
    insert_feed(
        &state.db,
        "kp_1m",
        Some(Utc::now() - Duration::minutes(1)),
        900,
    )
    .await;

    let body = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=kp_1m",
            &jar,
            IP_ROWS,
        )
        .await,
    )
    .await;
    assert_eq!(body["limit"], 5000);
    assert_eq!(body["returned"], 600);
    assert_eq!(body["truncated"], false);
    assert_eq!(body["items"].as_array().unwrap().len(), 600);

    let limited = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=kp_1m&limit=550",
            &jar,
            IP_ROWS,
        )
        .await,
    )
    .await;
    assert_eq!(limited["limit"], 550);
    assert_eq!(limited["returned"], 550);
    assert_eq!(limited["truncated"], true);
    assert_eq!(limited["items"].as_array().unwrap().len(), 550);
    assert_eq!(limited["items"][0]["value"], 5550.0);
    assert_eq!(limited["items"][549]["value"], 5001.0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn solar_cycle_series_accepts_a_twelve_month_window(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SOLAR,
        "propagation-solar-admin",
        "propagation solar password",
    )
    .await;

    sqlx::query(
        "INSERT INTO space_weather_observations
             (source_key, product, component, valid_at, value, unit, quality,
              fetched_at, raw)
         SELECT 'NOAA_SWPC', 'solar_cycle_ssn', 'monthly',
                now() - make_interval(days => g * 30), 100.0 + g, 'count',
                'observed', now(), '{}'::jsonb
         FROM generate_series(0, 11) AS g",
    )
    .execute(&state.db)
    .await
    .expect("insert 12 monthly solar-cycle rows");
    insert_observation(
        &state.db,
        "f107",
        "2800MHz",
        Utc::now() - Duration::days(30),
        127.0,
        "sfu",
        "observed",
        Utc::now(),
    )
    .await;
    insert_feed(
        &state.db,
        "solar_cycle",
        Some(Utc::now() - Duration::minutes(1)),
        259_200,
    )
    .await;
    insert_feed(
        &state.db,
        "f107_30d",
        Some(Utc::now() - Duration::minutes(1)),
        259_200,
    )
    .await;

    let body = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=solar_cycle_ssn&hours=8760",
            &jar,
            IP_SOLAR,
        )
        .await,
    )
    .await;
    assert_eq!(body["hours"], 8760);
    assert_eq!(body["component"], "monthly");
    assert_eq!(body["returned"], 12);
    assert_eq!(body["truncated"], false);
    assert_eq!(body["items"].as_array().unwrap().len(), 12);

    let f107 = body_json(
        get(
            &app,
            "/api/v1/propagation/observations?product=f107&hours=8760",
            &jar,
            IP_SOLAR,
        )
        .await,
    )
    .await;
    assert_eq!(f107["hours"], 8760);
    assert_eq!(f107["returned"], 1);

    let oversized = get(
        &app,
        "/api/v1/propagation/observations?product=solar_cycle_ssn&hours=8761",
        &jar,
        IP_SOLAR,
    )
    .await;
    assert_eq!(oversized.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn f107_staleness_is_not_masked_by_a_fresh_solar_cycle_feed(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_F107,
        "propagation-f107-admin",
        "propagation f107 password",
    )
    .await;

    let now = Utc::now();
    let stale_at = now - Duration::hours(2);
    insert_observation(
        &state.db, "f107", "2800MHz", stale_at, 127.0, "sfu", "observed", stale_at,
    )
    .await;
    insert_feed(
        &state.db,
        "solar_cycle",
        Some(now - Duration::minutes(1)),
        259_200,
    )
    .await;

    let body = body_json(get(&app, "/api/v1/propagation/summary", &jar, IP_F107).await).await;
    assert_eq!(body["f107"]["sfu"], 127.0);
    assert_eq!(
        body["f107"]["stale"], true,
        "a fresh solar_cycle feed must not mask a stale F10.7 summary"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn alerts_are_newest_first_and_limit_is_bounded(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ALERTS,
        "propagation-alerts-admin",
        "propagation alerts password",
    )
    .await;

    let now = Utc::now();
    for (hours, product_id) in [(3, "ALT-1"), (2, "ALT-2"), (1, "ALT-3")] {
        insert_alert(&state.db, product_id, now - Duration::hours(hours)).await;
    }
    insert_feed(&state.db, "alerts", Some(now - Duration::minutes(1)), 900).await;

    let body =
        body_json(get(&app, "/api/v1/propagation/alerts?limit=2", &jar, IP_ALERTS).await).await;
    let alerts = body["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[0]["product_id"], "ALT-3");
    assert_eq!(alerts[1]["product_id"], "ALT-2");
    assert_eq!(body["stale"], false);

    for uri in [
        "/api/v1/propagation/alerts?limit=0",
        "/api/v1/propagation/alerts?limit=201",
    ] {
        let response = get(&app, uri, &jar, IP_ALERTS).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn drap_nearest_cell_uses_grid_math_and_poland_summary(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DRAP,
        "propagation-drap-admin",
        "propagation drap password",
    )
    .await;

    let now = Utc::now();
    let mut values = Vec::with_capacity(20);
    for row in 0..5 {
        for column in 0..4 {
            values.push((row * 10 + column) as f32);
        }
    }
    // f32 cannot represent 7.2 exactly; the API boundary must round it.
    values[2 * 4 + 2] = 7.2_f32;
    insert_grid(
        &state.db,
        48.0,
        56.0,
        12.0,
        24.0,
        2.0,
        4.0,
        5,
        4,
        values,
        Some(7.5),
        Some(2.5),
        now - Duration::minutes(1),
    )
    .await;
    insert_feed(&state.db, "drap_haf", Some(now - Duration::minutes(1)), 900).await;

    let body = body_json(
        get(
            &app,
            "/api/v1/propagation/drap?lat=52.2&lon=21.1",
            &jar,
            IP_DRAP,
        )
        .await,
    )
    .await;
    assert_eq!(body["cell"]["lat"], 52.0);
    assert_eq!(body["cell"]["lon"], 20.0);
    assert_eq!(body["cell"]["haf_mhz"], 7.2);
    assert_eq!(body["poland_haf_max_mhz"], 7.5);
    assert_eq!(body["poland_haf_mean_mhz"], 2.5);
    assert_eq!(body["stale"], false);
    assert!(body["as_of"].is_string());

    for uri in [
        "/api/v1/propagation/drap",
        "/api/v1/propagation/drap?lat=95&lon=21",
        "/api/v1/propagation/drap?lat=52&lon=200",
    ] {
        let response = get(&app, uri, &jar, IP_DRAP).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn drap_grid_clips_and_downsamples_to_at_most_2000_features(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GRID,
        "propagation-grid-admin",
        "propagation grid password",
    )
    .await;

    let now = Utc::now();
    let mut values = vec![1.0_f32; 90 * 90];
    // Row 17 is 55N, column 48 is 14E: the first Poland cell. f32 7.2 is
    // 7.1999998 and must round to one decimal in the FeatureCollection.
    values[17 * 90 + 48] = 7.2_f32;
    insert_grid(
        &state.db,
        -89.0,
        89.0,
        -178.0,
        178.0,
        2.0,
        4.0,
        90,
        90,
        values,
        Some(1.0),
        Some(1.0),
        now - Duration::minutes(1),
    )
    .await;
    insert_feed(&state.db, "drap_haf", Some(now - Duration::minutes(1)), 900).await;

    let poland = body_json(
        get(
            &app,
            "/api/v1/propagation/drap/grid?bbox=14,49,24,55",
            &jar,
            IP_GRID,
        )
        .await,
    )
    .await;
    assert_eq!(poland["type"], "FeatureCollection");
    assert_eq!(poland["count"], 12);
    assert_eq!(poland["features"].as_array().unwrap().len(), 12);
    let first = &poland["features"][0];
    assert_eq!(first["type"], "Feature");
    assert_eq!(first["properties"]["lat"], 55.0);
    assert_eq!(first["properties"]["lon"], 14.0);
    assert_eq!(first["properties"]["haf_mhz"], 7.2);
    let ring = first["geometry"]["coordinates"][0].as_array().unwrap();
    assert_eq!(ring[0][0], 12.0);
    assert_eq!(ring[0][1], 54.0);
    assert_eq!(ring[2][0], 16.0);
    assert_eq!(ring[2][1], 56.0);

    let full = body_json(get(&app, "/api/v1/propagation/drap/grid", &jar, IP_GRID).await).await;
    assert_eq!(full["count"], 900, "90x90 downsamples by stride 3");
    assert_eq!(full["step"], 3);
    assert!(full["count"].as_u64().unwrap() <= 2_000);

    let strided = body_json(
        get(
            &app,
            "/api/v1/propagation/drap/grid?bbox=14,49,24,55&step=10",
            &jar,
            IP_GRID,
        )
        .await,
    )
    .await;
    assert_eq!(strided["count"], 1);

    let empty = body_json(
        get(
            &app,
            "/api/v1/propagation/drap/grid?bbox=179,0,180,1",
            &jar,
            IP_GRID,
        )
        .await,
    )
    .await;
    assert_eq!(empty["count"], 0);
    assert_eq!(empty["features"].as_array().unwrap().len(), 0);

    for uri in [
        "/api/v1/propagation/drap/grid?bbox=1,2,3",
        "/api/v1/propagation/drap/grid?bbox=200,0,201,1",
        "/api/v1/propagation/drap/grid?bbox=10,60,9,59",
        "/api/v1/propagation/drap/grid?step=0",
        "/api/v1/propagation/drap/grid?step=11",
    ] {
        let response = get(&app, uri, &jar, IP_GRID).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sources_returns_licence_attribution_and_product_freshness(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SOURCES,
        "propagation-sources-admin",
        "propagation sources password",
    )
    .await;

    let now = Utc::now();
    insert_feed(&state.db, "kp_1m", Some(now - Duration::minutes(1)), 900).await;
    insert_feed(&state.db, "kp_3h", Some(now - Duration::hours(3)), 2_700).await;

    let body = body_json(get(&app, "/api/v1/propagation/sources", &jar, IP_SOURCES).await).await;
    let sources = body["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    let source = &sources[0];
    assert_eq!(source["key"], "NOAA_SWPC");
    assert_eq!(source["license_status"], "approved");
    assert_eq!(
        source["attribution"],
        "Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain."
    );
    assert_eq!(source["refresh_interval_secs"], 300);
    assert_eq!(source["stale"], false);

    let products = source["products"].as_array().unwrap();
    assert_eq!(products.len(), 2);
    let kp_1m = products
        .iter()
        .find(|product| product["product"] == "kp_1m")
        .expect("kp_1m feed state");
    assert_eq!(kp_1m["stale"], false);
    let kp_3h = products
        .iter()
        .find(|product| product["product"] == "kp_3h")
        .expect("kp_3h feed state");
    assert_eq!(kp_3h["stale"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn propagation_routes_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    for uri in [
        "/api/v1/propagation/summary",
        "/api/v1/propagation/observations?product=kp_3h",
        "/api/v1/propagation/alerts",
        "/api/v1/propagation/drap?lat=52&lon=21",
        "/api/v1/propagation/drap/grid",
        "/api/v1/propagation/sources",
    ] {
        let response = get(&app, uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn summary_with_no_space_weather_rows_is_empty_not_an_error(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AUTH,
        "propagation-empty-admin",
        "propagation empty password",
    )
    .await;

    let response = get(&app, "/api/v1/propagation/summary", &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert!(body["geomagnetic"]["kp_estimated"].is_null());
    assert_eq!(body["geomagnetic"]["stale"], true);
    assert!(body["scales"]["valid_on"].is_null());
    assert!(body["alerts"]["alerts"].as_array().unwrap().is_empty());

    let grid = body_json(get(&app, "/api/v1/propagation/drap/grid", &jar, IP_AUTH).await).await;
    assert_eq!(grid["type"], "FeatureCollection");
    assert_eq!(grid["count"], 0);
    assert_eq!(grid["stale"], true);

    let drap = body_json(
        get(
            &app,
            "/api/v1/propagation/drap?lat=52&lon=21",
            &jar,
            IP_AUTH,
        )
        .await,
    )
    .await;
    assert!(drap["cell"].is_null());
    assert!(drap["poland_haf_max_mhz"].is_null());
    assert_eq!(drap["stale"], true);
}
