//! Phase C10a GIOŚ air-quality JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test environment -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_SUMMARY: &str = "198.51.100.200";
const IP_LIST: &str = "198.51.100.201";
const IP_DETAIL: &str = "198.51.100.202";
const IP_NULL_AQI: &str = "198.51.100.205";
const IP_AUTH: &str = "198.51.100.206";

struct Fixtures {
    warsaw_id: Uuid,
    gdansk_id: Uuid,
}

async fn seed_fixtures(pool: &PgPool) -> Fixtures {
    let warsaw_id: Uuid = sqlx::query_scalar(
        "INSERT INTO env_stations
             (source_key, external_id, station_kind, name, city, voivodeship,
              location, location_precision, metadata, first_seen_at, last_seen_at,
              license, attribution, raw)
         VALUES
             ('GIOS', '52', 'AIR_QUALITY', 'Warszawa Krucza', 'Warszawa',
              'mazowieckie',
              ST_SetSRID(ST_MakePoint(21.0067, 52.2297), 4326)::geography,
              'EXACT', '{\"code\":\"MZ001\"}'::jsonb,
              '2026-12-04T09:00:00Z', '2026-12-04T09:00:00Z',
              'CC BY 4.0', 'Źródło danych: GIOŚ - EKOINFONET',
              '{\"sentinel\":\"STATION_RAW_SENTINEL\"}'::jsonb)
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("Warsaw station");

    let gdansk_id: Uuid = sqlx::query_scalar(
        "INSERT INTO env_stations
             (source_key, external_id, station_kind, name, city, voivodeship,
              location, location_precision, metadata, first_seen_at, last_seen_at,
              license, attribution, raw)
         VALUES
             ('GIOS', '53', 'AIR_QUALITY', 'Gdańsk Wrzeszcz', 'Gdańsk',
              'pomorskie', NULL, 'UNKNOWN', '{}'::jsonb,
              '2026-12-04T09:00:00Z', '2026-12-04T09:00:00Z',
              'CC BY 4.0', 'Źródło danych: GIOŚ - EKOINFONET',
              '{\"sentinel\":\"STATION_RAW_SENTINEL\"}'::jsonb)
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("Gdańsk station");

    let krakow_id: Uuid = sqlx::query_scalar(
        "INSERT INTO env_stations
             (source_key, external_id, station_kind, name, city, voivodeship,
              location, location_precision, metadata, first_seen_at, last_seen_at,
              license, attribution, raw)
         VALUES
             ('GIOS', '54', 'AIR_QUALITY', 'Kraków Krasińskiego', 'Kraków',
              'małopolskie',
              ST_SetSRID(ST_MakePoint(19.9383, 50.0614), 4326)::geography,
              'EXACT', '{}'::jsonb,
              '2026-12-04T09:00:00Z', '2026-12-04T09:00:00Z',
              'CC BY 4.0', 'Źródło danych: GIOŚ - EKOINFONET',
              '{\"sentinel\":\"STATION_RAW_SENTINEL\"}'::jsonb)
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("Kraków station");

    sqlx::query(
        "INSERT INTO env_current
             (station_id, variable, value, unit, observed_at, quality, detail, raw)
         VALUES
             ($1, 'aqi', 3, 'index', now() - interval '1 hour', 'OK',
              '{\"category\":\"Umiarkowany\",\"critical\":\"PM10\"}'::jsonb,
              '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb),
             ($1, 'aqi_pm10', 2, 'index', now() - interval '1 hour', 'OK',
              '{\"category\":\"Dobry\"}'::jsonb,
              '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb),
             ($1, 'aqi_pm2_5', 3, 'index', now() - interval '1 hour', 'OK',
              '{\"category\":\"Umiarkowany\"}'::jsonb,
              '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb),
             ($1, 'aqi_no2', 1, 'index', now() - interval '1 hour', 'OK',
              '{\"category\":\"Bardzo dobry\"}'::jsonb,
              '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb),
             ($1, 'aqi_o3', NULL, 'index', now() - interval '1 hour', 'MISSING',
              '{}'::jsonb, '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb),
             ($2, 'aqi', 1, 'index', now() - interval '2 hours', 'OK',
              '{\"category\":\"Bardzo dobry\"}'::jsonb,
              '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb),
             ($3, 'aqi_pm10', 2, 'index', now() - interval '1 hour', 'OK',
              '{\"category\":\"Dobry\"}'::jsonb,
              '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb)",
    )
    .bind(warsaw_id)
    .bind(krakow_id)
    .bind(gdansk_id)
    .execute(pool)
    .await
    .expect("current rows");

    Fixtures {
        warsaw_id,
        gdansk_id,
    }
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

fn assert_no_raw_sentinels(body: &serde_json::Value) {
    let raw = body.to_string();
    assert!(
        !raw.contains("STATION_RAW_SENTINEL") && !raw.contains("CURRENT_RAW_SENTINEL"),
        "the API must not expose raw source payloads: {raw}"
    );
    assert!(
        !raw.contains("\"raw\""),
        "responses must not contain a raw field: {raw}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn summary_reports_stats_freshness_source_metadata_and_gate(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SUMMARY,
        "environment-summary-admin",
        "environment summary password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let body = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/summary",
            &jar,
            IP_SUMMARY,
        )
        .await,
    )
    .await;

    assert_eq!(body["source_key"], "GIOS");
    assert_eq!(body["station_count"], 3);
    assert_eq!(
        body["station_with_aqi_count"], 2,
        "Gdańsk has no overall AQI row"
    );
    assert_eq!(body["worst_aqi"], 3.0);
    assert_eq!(body["worst_category"], "Umiarkowany");
    assert_eq!(body["mean_aqi"], 2.0);
    assert!(body["as_of"].is_string(), "as_of is the latest AQI time");
    assert_eq!(body["stale"], false, "one-hour-old data is fresh");
    assert_eq!(body["source"]["key"], "GIOS");
    assert_eq!(body["source"]["license"], "CC BY 4.0");
    assert_eq!(
        body["source"]["attribution"],
        "Źródło danych: GIOŚ - EKOINFONET"
    );
    assert_eq!(body["source"]["data_freshness"], "LIVE");
    assert_eq!(body["source"]["enabled"], true);
    assert_eq!(body["source"]["license_status"], "approved");
    assert_eq!(body["source"]["refresh_interval_secs"], 3600);
    assert_eq!(body["source"]["stale_after_secs"], 10800);
    assert!(body["source"]["terms_url"].is_string());
    assert_no_raw_sentinels(&body);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'GIOS'")
        .execute(&state.db)
        .await
        .expect("disable GIOS");
    let disabled = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/summary",
            &jar,
            IP_SUMMARY,
        )
        .await,
    )
    .await;
    assert_eq!(disabled["station_count"], 0, "disabled source is hidden");
    assert!(disabled["worst_aqi"].is_null());
    assert!(disabled["mean_aqi"].is_null());
    assert!(disabled["as_of"].is_null());
    assert_eq!(disabled["stale"], true);
    assert_eq!(disabled["source"]["enabled"], false);

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending'
         WHERE key = 'GIOS'",
    )
    .execute(&state.db)
    .await
    .expect("set GIOS pending");
    let pending = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/summary",
            &jar,
            IP_SUMMARY,
        )
        .await,
    )
    .await;
    assert_eq!(pending["station_count"], 0, "pending licence is hidden");

    sqlx::query("UPDATE source_catalog SET license_status = 'approved' WHERE key = 'GIOS'")
        .execute(&state.db)
        .await
        .expect("re-approve GIOS");
    sqlx::query(
        "UPDATE env_current SET observed_at = now() - interval '4 hours' WHERE variable = 'aqi'",
    )
    .execute(&state.db)
    .await
    .expect("backdate AQI");
    let stale = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/summary",
            &jar,
            IP_SUMMARY,
        )
        .await,
    )
    .await;
    assert_eq!(stale["stale"], true, "four-hour-old data exceeds 3 hours");
    assert!(stale["as_of"].is_string());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_list_filters_paginates_and_keeps_partial_current_nulls(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "environment-list-admin",
        "environment list password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let body = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/stations",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(body["total"], 3);
    assert_eq!(body["items"].as_array().expect("items").len(), 3);
    assert_eq!(
        body["items"][0]["name"], "Gdańsk Wrzeszcz",
        "stations sort by lower(name)"
    );
    assert!(body["items"][0]["lat"].is_null());
    assert!(body["items"][0]["lon"].is_null());
    assert!(body["items"][0]["aqi"].is_null());
    assert!(body["items"][0]["category"].is_null());
    assert!(body["items"][0]["observed_at"].is_null());
    assert_eq!(body["items"][0]["location_precision"], "UNKNOWN");
    assert_no_raw_sentinels(&body);

    let warsaw = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/stations?q=Warszawa",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(warsaw["total"], 1);
    assert_eq!(warsaw["items"][0]["aqi"], 3.0);
    assert_eq!(warsaw["items"][0]["category"], "Umiarkowany");
    assert_eq!(warsaw["items"][0]["city"], "Warszawa");
    assert_eq!(warsaw["items"][0]["voivodeship"], "mazowieckie");
    assert!(warsaw["items"][0]["lat"].is_number());
    assert!(warsaw["items"][0]["lon"].is_number());
    assert!(warsaw["items"][0]["observed_at"].is_string());
    assert_eq!(warsaw["items"][0]["stale"], false);
    assert_eq!(warsaw["items"][0]["source_key"], "GIOS");
    assert_eq!(warsaw["items"][0]["external_id"], "52");
    assert_eq!(
        warsaw["items"][0]["attribution"],
        "Źródło danych: GIOŚ - EKOINFONET"
    );

    let by_voivodeship = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/stations?q=ma%C5%82opolskie",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(by_voivodeship["total"], 1, "q searches the voivodeship");

    let by_bbox = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/stations?bbox=20.8,52.0,21.2,52.5",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(by_bbox["total"], 1);
    assert_eq!(by_bbox["items"][0]["name"], "Warszawa Krucza");

    for (query, expected) in [
        ("aqi=3", 1),
        ("aqi=1", 1),
        ("aqi=0", 0),
        ("aqi=5", 0),
        ("bbox=14.0,49.0,15.0,50.0", 0),
    ] {
        let body = body_json(
            get(
                &app,
                &format!("/api/v1/environment/air-quality/stations?{query}"),
                &jar,
                IP_LIST,
            )
            .await,
        )
        .await;
        assert_eq!(body["total"], expected, "{query}");
    }

    let page = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/stations?limit=1&offset=1",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);
    assert_eq!(
        page["items"][0]["name"], "Kraków Krasińskiego",
        "stable pagination by name and id"
    );

    for uri in [
        "/api/v1/environment/air-quality/stations?bbox=1,2,3",
        "/api/v1/environment/air-quality/stations?bbox=200,0,201,1",
        "/api/v1/environment/air-quality/stations?bbox=10,60,9,59",
        "/api/v1/environment/air-quality/stations?aqi=abc",
        "/api/v1/environment/air-quality/stations?aqi=6",
    ] {
        let response = get(&app, uri, &jar, IP_LIST).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'GIOS'")
        .execute(&state.db)
        .await
        .expect("disable GIOS");
    let hidden = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/stations",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(hidden["total"], 0, "disabled source is hidden");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_detail_returns_all_current_variables_and_unknown_is_404(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "environment-detail-admin",
        "environment detail password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let detail = body_json(
        get(
            &app,
            &format!(
                "/api/v1/environment/air-quality/stations/{}",
                fixtures.warsaw_id
            ),
            &jar,
            IP_DETAIL,
        )
        .await,
    )
    .await;

    assert_eq!(detail["station"]["name"], "Warszawa Krucza");
    assert_eq!(detail["station"]["aqi"], 3.0);
    assert_eq!(detail["station"]["category"], "Umiarkowany");
    let current = detail["current"].as_array().expect("current variables");
    assert_eq!(current.len(), 5);
    assert_no_raw_sentinels(&detail);

    let find = |variable: &str| {
        current
            .iter()
            .find(|row| row["variable"] == variable)
            .unwrap_or_else(|| panic!("missing current variable {variable}"))
    };
    let aqi = find("aqi");
    assert_eq!(aqi["value"], 3.0);
    assert_eq!(aqi["unit"], "index");
    assert_eq!(aqi["category"], "Umiarkowany");
    assert_eq!(aqi["critical"], "PM10");
    assert_eq!(aqi["quality"], "OK");
    assert!(aqi["observed_at"].is_string());
    let pm25 = find("aqi_pm2_5");
    assert_eq!(pm25["value"], 3.0);
    assert_eq!(pm25["category"], "Umiarkowany");
    assert_eq!(pm25["unit"], "index");
    let ozone = find("aqi_o3");
    assert!(ozone["value"].is_null(), "missing sub-index remains null");
    assert_eq!(ozone["quality"], "MISSING");

    let partial = body_json(
        get(
            &app,
            &format!(
                "/api/v1/environment/air-quality/stations/{}",
                fixtures.gdansk_id
            ),
            &jar,
            IP_DETAIL,
        )
        .await,
    )
    .await;
    assert!(partial["station"]["aqi"].is_null());
    assert_eq!(
        partial["current"].as_array().expect("current").len(),
        1,
        "station without overall AQI still returns its sub-index"
    );

    let missing = get(
        &app,
        &format!(
            "/api/v1/environment/air-quality/stations/{}",
            Uuid::new_v4()
        ),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending'
         WHERE key = 'GIOS'",
    )
    .execute(&state.db)
    .await
    .expect("set GIOS pending");
    let hidden = get(
        &app,
        &format!(
            "/api/v1/environment/air-quality/stations/{}",
            fixtures.warsaw_id
        ),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(
        hidden.status(),
        StatusCode::NOT_FOUND,
        "a pending source hides existing stations"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn null_value_aqi_rows_do_not_count_as_fresh_data(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_NULL_AQI,
        "environment-null-aqi-admin",
        "environment null aqi password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    // The worker stores a null value with a fresh observation time when the
    // upstream index is -1/missing. That row must not make the station or the
    // summary look fresh.
    sqlx::query(
        "INSERT INTO env_current
             (station_id, variable, value, unit, observed_at, quality, detail, raw)
         VALUES ($1, 'aqi', NULL, 'index', now(), 'MISSING', '{}'::jsonb,
                 '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb)",
    )
    .bind(fixtures.gdansk_id)
    .execute(&state.db)
    .await
    .expect("null AQI row");

    // Every valid AQI is older than the three-hour source window, while the
    // null row above is fresh. Summary/stations must ignore the null row.
    sqlx::query(
        "UPDATE env_current SET observed_at = now() - interval '4 hours'
         WHERE variable = 'aqi' AND value IS NOT NULL",
    )
    .execute(&state.db)
    .await
    .expect("backdate valid AQI");

    let summary = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/summary",
            &jar,
            IP_NULL_AQI,
        )
        .await,
    )
    .await;
    assert_eq!(
        summary["stale"], true,
        "a fresh null AQI must not mask stale valid data"
    );
    assert_eq!(summary["station_with_aqi_count"], 2);
    assert!(summary["as_of"].is_string());

    let list = body_json(
        get(
            &app,
            "/api/v1/environment/air-quality/stations",
            &jar,
            IP_NULL_AQI,
        )
        .await,
    )
    .await;
    let gdansk = list["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["external_id"] == "53")
        .expect("Gdańsk station");
    assert!(gdansk["aqi"].is_null());
    assert!(
        gdansk["observed_at"].is_null(),
        "a null AQI value must not expose its observation time"
    );
    assert_eq!(gdansk["stale"], true);

    let detail = body_json(
        get(
            &app,
            &format!(
                "/api/v1/environment/air-quality/stations/{}",
                fixtures.gdansk_id
            ),
            &jar,
            IP_NULL_AQI,
        )
        .await,
    )
    .await;
    assert!(detail["station"]["observed_at"].is_null());
    assert_eq!(detail["station"]["stale"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn environment_routes_require_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    let uris = [
        "/api/v1/environment/air-quality/summary".to_string(),
        "/api/v1/environment/air-quality/stations".to_string(),
        format!(
            "/api/v1/environment/air-quality/stations/{}",
            Uuid::new_v4()
        ),
    ];
    for uri in uris {
        let response = get(&app, &uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}
