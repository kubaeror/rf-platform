//! Phase C4 satellite catalog and frequency-search API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test satellites -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_LIST: &str = "198.51.100.80";
const IP_FREQ: &str = "198.51.100.81";
const IP_DETAIL: &str = "198.51.100.82";
const IP_VALIDATION: &str = "198.51.100.83";
const IP_AUTH: &str = "198.51.100.84";

async fn seed_fixtures(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO satellites
             (norad_cat_id, satnogs_sat_id, name, alt_names, status, categories,
              launched, operator, countries, website, tle_epoch, tle_source,
              tle_license, tle_attribution, metadata_source, metadata_license,
              metadata_attribution)
         VALUES
             (25544, 'XSKZ-5603-1870-9019-3066', 'ISS', 'ZARYA, RS0ISS, NA1SS',
              'IN_ORBIT', ARRAY['active','amateur','stations'],
              '1998-11-20', 'NASA', 'US,RU',
              'https://www.nasa.gov/station', '2026-12-03T14:29:06Z',
              'CELESTRAK', 'USSF GP public data; CelesTrak usage policy',
              'CelesTrak / Dr. T.S. Kelso', 'SATNOGS', 'CC BY-SA 4.0',
              'SatNOGS DB contributors / Libre Space Foundation'),
             (7530, 'HHSS-6325-1344-4603-7774', 'OSCAR 7', 'AO-7',
              'IN_ORBIT', ARRAY['active','amateur'], '1974-11-15', 'AMSAT',
              'US', 'https://www.amsat.org', '2026-12-03T12:00:00Z',
              'CELESTRAK', 'USSF GP public data; CelesTrak usage policy',
              'CelesTrak / Dr. T.S. Kelso', 'SATNOGS', 'CC BY-SA 4.0',
              'SatNOGS DB contributors / Libre Space Foundation'),
             (33591, 'NOAA-19', 'NOAA 19', 'NOAA-19',
              'IN_ORBIT', ARRAY['active','weather'], '2009-02-06', 'NOAA',
              'US', NULL, '2026-12-03T11:00:00Z', 'CELESTRAK',
              'USSF GP public data; CelesTrak usage policy',
              'CelesTrak / Dr. T.S. Kelso', NULL, NULL, NULL),
             (101400, 'UNLT-7458-6697-2171-0383', 'SIDLOC PQ-06', NULL,
              'FUTURE', ARRAY['active'], '2026-10-01', NULL, NULL, NULL,
              NULL, NULL, NULL, NULL, 'SATNOGS', 'CC BY-SA 4.0',
              'SatNOGS DB contributors / Libre Space Foundation')",
    )
    .execute(pool)
    .await
    .expect("satellites");

    sqlx::query(
        "INSERT INTO satellite_transponders
             (satellite_id, source, source_uuid, description, transmitter_type,
              mode, mode_id, uplink_low_hz, uplink_high_hz, downlink_low_hz,
              downlink_high_hz, baud, invert, status, service, citation,
              license, attribution, source_updated_at, raw)
         SELECT id, 'SATNOGS', 'ZJxCeQmih9zDfYNVrB4wRN', 'Mode V APRS',
                'Transceiver', 'AFSK', 49, 145825000, NULL, 145825000, NULL,
                1200, false, 'active', 'Unknown',
                'https://spaceflight.nasa.gov/station/reference/radio/',
                'CC BY-SA 4.0', 'SatNOGS DB contributors / Libre Space Foundation',
                '2019-06-16T08:49:33Z', '{}'::jsonb
         FROM satellites WHERE norad_cat_id = 25544",
    )
    .execute(pool)
    .await
    .expect("ISS APRS");

    sqlx::query(
        "INSERT INTO satellite_transponders
             (satellite_id, source, source_uuid, description, transmitter_type,
              mode, mode_id, uplink_low_hz, uplink_high_hz, downlink_low_hz,
              downlink_high_hz, baud, invert, status, service, citation,
              license, attribution, source_updated_at, raw)
         SELECT id, 'SATNOGS', 'aBrZNKzhZH4gguH8F75o86', 'Mode V/A Lin SSB',
                'Transponder', 'USB', 9, 145850000, 145950000, 29400000,
                29500000, NULL, true, 'active', 'Amateur',
                'https://www.amsat.org/two-way-satellites/ao-7/',
                'CC BY-SA 4.0', 'SatNOGS DB contributors / Libre Space Foundation',
                '2019-11-07T00:01:17Z', '{}'::jsonb
         FROM satellites WHERE norad_cat_id = 25544",
    )
    .execute(pool)
    .await
    .expect("ISS transponder");

    sqlx::query(
        "INSERT INTO satellite_transponders
             (satellite_id, source, source_uuid, description, transmitter_type,
              mode, mode_id, downlink_low_hz, status, raw)
         SELECT id, 'SATNOGS', 'inactive-mode', 'Inactive mode', 'Transmitter',
                'FM', 1, 146000000, 'inactive', '{}'::jsonb
         FROM satellites WHERE norad_cat_id = 25544",
    )
    .execute(pool)
    .await
    .expect("inactive transmitter");

    sqlx::query(
        "INSERT INTO satellite_transponders
             (satellite_id, source, source_uuid, description, transmitter_type,
              mode, mode_id, downlink_low_hz, status, withdrawn_at, raw)
         SELECT id, 'SATNOGS', 'withdrawn-mode', 'Withdrawn mode', 'Transmitter',
                'GMSK', 18, 146100000, 'active', now(),
                '{}'::jsonb
         FROM satellites WHERE norad_cat_id = 25544",
    )
    .execute(pool)
    .await
    .expect("withdrawn transmitter");

    sqlx::query(
        "INSERT INTO satellite_transponders
             (satellite_id, source, source_uuid, description, transmitter_type,
              mode, mode_id, downlink_low_hz, downlink_high_hz, status, raw)
         SELECT id, 'SATNOGS', 'noaa-apt', 'NOAA APT', 'Transmitter', 'FM', 1,
                137100000, 137100000, 'active', '{}'::jsonb
         FROM satellites WHERE norad_cat_id = 33591",
    )
    .execute(pool)
    .await
    .expect("NOAA transmitter");
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_list_searches_categories_status_and_paginates(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "satellite-list-admin",
        "satellite list password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let body = body_json(get(&app, "/api/v1/satellites", &jar, IP_LIST).await).await;
    assert_eq!(body["total"], 4);
    assert_eq!(body["items"].as_array().expect("items").len(), 4);
    assert_eq!(body["items"][0]["name"], "ISS");

    let by_name = body_json(get(&app, "/api/v1/satellites?q=ISS", &jar, IP_LIST).await).await;
    assert_eq!(by_name["total"], 1);
    let by_alt = body_json(get(&app, "/api/v1/satellites?q=ZARYA", &jar, IP_LIST).await).await;
    assert_eq!(by_alt["total"], 1, "alt_names are searchable");
    let by_norad = body_json(get(&app, "/api/v1/satellites?q=25544", &jar, IP_LIST).await).await;
    assert_eq!(by_norad["total"], 1, "a numeric q matches the NORAD ID");

    let amateur =
        body_json(get(&app, "/api/v1/satellites?category=amateur", &jar, IP_LIST).await).await;
    assert_eq!(amateur["total"], 2);
    let weather =
        body_json(get(&app, "/api/v1/satellites?category=weather", &jar, IP_LIST).await).await;
    assert_eq!(weather["total"], 1);
    let any_category = body_json(
        get(
            &app,
            "/api/v1/satellites?category=amateur,weather",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(
        any_category["total"], 3,
        "comma-separated categories match any membership"
    );
    let missing_category =
        body_json(get(&app, "/api/v1/satellites?category=satnogs", &jar, IP_LIST).await).await;
    assert_eq!(missing_category["total"], 0);

    let in_orbit =
        body_json(get(&app, "/api/v1/satellites?status=in_orbit", &jar, IP_LIST).await).await;
    assert_eq!(in_orbit["total"], 3, "status is case-insensitive");
    let future =
        body_json(get(&app, "/api/v1/satellites?status=FUTURE", &jar, IP_LIST).await).await;
    assert_eq!(future["total"], 1);

    let exact = body_json(get(&app, "/api/v1/satellites?norad_id=7530", &jar, IP_LIST).await).await;
    assert_eq!(exact["total"], 1);
    assert_eq!(exact["items"][0]["name"], "OSCAR 7");

    let with = body_json(
        get(
            &app,
            "/api/v1/satellites?has_transponders=true",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(with["total"], 2, "ISS and NOAA 19");
    let without = body_json(
        get(
            &app,
            "/api/v1/satellites?has_transponders=false",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(without["total"], 2, "OSCAR 7 and SIDLOC");

    let page =
        body_json(get(&app, "/api/v1/satellites?limit=1&offset=1", &jar, IP_LIST).await).await;
    assert_eq!(page["total"], 4);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_frequency_mode_and_direction_filters_use_active_transponders(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FREQ,
        "satellite-freq-admin",
        "satellite frequency password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let exact =
        body_json(get(&app, "/api/v1/satellites?freq_hz=145825000", &jar, IP_FREQ).await).await;
    assert_eq!(exact["total"], 1);
    assert_eq!(exact["items"][0]["name"], "ISS");

    let downlink = body_json(
        get(
            &app,
            "/api/v1/satellites?freq_hz=29400000&direction=downlink",
            &jar,
            IP_FREQ,
        )
        .await,
    )
    .await;
    assert_eq!(downlink["total"], 1);
    let uplink_miss = body_json(
        get(
            &app,
            "/api/v1/satellites?freq_hz=29400000&direction=uplink",
            &jar,
            IP_FREQ,
        )
        .await,
    )
    .await;
    assert_eq!(uplink_miss["total"], 0);

    let range = body_json(
        get(
            &app,
            "/api/v1/satellites?freq_min_hz=145850000&freq_max_hz=145950000",
            &jar,
            IP_FREQ,
        )
        .await,
    )
    .await;
    assert_eq!(range["total"], 1, "range overlap matches the uplink");

    let noaa = body_json(
        get(
            &app,
            "/api/v1/satellites?freq_min_hz=137000000&freq_max_hz=138000000",
            &jar,
            IP_FREQ,
        )
        .await,
    )
    .await;
    assert_eq!(noaa["total"], 1);
    assert_eq!(noaa["items"][0]["name"], "NOAA 19");

    let afsk = body_json(get(&app, "/api/v1/satellites?mode=afsk", &jar, IP_FREQ).await).await;
    assert_eq!(afsk["total"], 1, "mode is case-insensitive");
    let usb = body_json(get(&app, "/api/v1/satellites?mode=USB", &jar, IP_FREQ).await).await;
    assert_eq!(usb["total"], 1);
    let fm = body_json(get(&app, "/api/v1/satellites?mode=FM", &jar, IP_FREQ).await).await;
    assert_eq!(fm["total"], 1, "the inactive FM transmitter is ignored");

    let inactive =
        body_json(get(&app, "/api/v1/satellites?freq_hz=146000000", &jar, IP_FREQ).await).await;
    assert_eq!(inactive["total"], 0, "inactive transmitters are ignored");
    let withdrawn =
        body_json(get(&app, "/api/v1/satellites?freq_hz=146100000", &jar, IP_FREQ).await).await;
    assert_eq!(withdrawn["total"], 0, "withdrawn transmitters are ignored");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_detail_returns_metadata_and_orders_active_transponders(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "satellite-detail-admin",
        "satellite detail password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let detail = body_json(get(&app, "/api/v1/satellites/25544", &jar, IP_DETAIL).await).await;
    assert_eq!(detail["norad_cat_id"], 25544);
    assert_eq!(detail["name"], "ISS");
    assert_eq!(detail["status"], "IN_ORBIT");
    assert_eq!(detail["operator"], "NASA");
    assert_eq!(detail["countries"], "US,RU");
    assert_eq!(detail["launched"], "1998-11-20");
    assert_eq!(detail["metadata_license"], "CC BY-SA 4.0");
    assert_eq!(
        detail["metadata_attribution"],
        "SatNOGS DB contributors / Libre Space Foundation"
    );
    assert!(detail["tle_age_hours"].as_f64().is_some());

    let transponders = detail["transponders"].as_array().expect("transponders");
    assert_eq!(
        transponders.len(),
        3,
        "withdrawn transmitters are hidden but inactive history is retained"
    );
    assert_eq!(
        transponders[0]["description"], "Mode V/A Lin SSB",
        "active rows are ordered first, by downlink frequency"
    );
    assert_eq!(transponders[1]["description"], "Mode V APRS");
    assert_eq!(transponders[1]["license"], "CC BY-SA 4.0");
    assert_eq!(transponders[1]["mode"], "AFSK");
    assert_eq!(transponders[1]["updated_at"], "2019-06-16T08:49:33Z");
    assert_eq!(transponders[2]["description"], "Inactive mode");
    assert_eq!(transponders[2]["status"], "inactive");

    let no_transponders =
        body_json(get(&app, "/api/v1/satellites/7530", &jar, IP_DETAIL).await).await;
    assert_eq!(no_transponders["name"], "OSCAR 7");
    assert!(
        no_transponders["transponders"]
            .as_array()
            .expect("transponders")
            .is_empty()
    );

    let missing = get(&app, "/api/v1/satellites/99999", &jar, IP_DETAIL).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_validation_and_auth_reject_bad_requests(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "satellite-validation-admin",
        "satellite validation password",
    )
    .await;

    for uri in [
        "/api/v1/satellites?status=BOGUS",
        "/api/v1/satellites?direction=sideways",
        "/api/v1/satellites?freq_hz=0",
        "/api/v1/satellites?freq_min_hz=100&freq_max_hz=99",
        "/api/v1/satellites?freq_hz=100&freq_min_hz=50",
        "/api/v1/satellites?norad_id=0",
    ] {
        let response = get(&app, uri, &jar, IP_VALIDATION).await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{uri} must be rejected"
        );
    }

    let anonymous = CookieJar::default();
    let response = get(&app, "/api/v1/satellites", &anonymous, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
