//! Phase C3 aviation JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test aviation -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_LIST: &str = "198.51.100.60";
const IP_NAVAIDS: &str = "198.51.100.61";
const IP_AIRSPACES: &str = "198.51.100.62";
const IP_VALIDATION: &str = "198.51.100.63";

struct Fixtures {
    airport_id: Uuid,
}

async fn seed_fixtures(pool: &PgPool) -> Fixtures {
    let airport_id: Uuid = sqlx::query_scalar(
        "INSERT INTO external_airports
             (source, external_id, ident, icao, iata, name, airport_type,
              municipality, iso_region, country, elevation_m, latitude, longitude,
              location, license, attribution, confidence, raw, fetched_at)
         VALUES
             ('OURAIRPORTS', '1001', 'EPWA', 'EPWA', 'WAW', 'Warsaw Chopin',
              'large_airport', 'Warszawa', 'PL-MZ', 'PL', 110.3, 52.1657, 20.9671,
              ST_SetSRID(ST_MakePoint(20.9671, 52.1657), 4326)::geography,
              'Public Domain', 'OurAirports', 'HIGH', '{}'::jsonb,
              '2026-11-01T12:00:00Z')
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("Warsaw airport");

    sqlx::query(
        "INSERT INTO external_airports
             (source, external_id, ident, icao, iata, name, airport_type,
              municipality, iso_region, country, elevation_m, latitude, longitude,
              location, license, attribution, confidence, raw, fetched_at)
         VALUES
             ('OURAIRPORTS', '1002', 'EPKK', 'EPKK', 'KRK',
              'Kraków John Paul II', 'medium_airport', 'Kraków', 'PL-MA', 'PL',
              241.1, 50.0777, 19.7848,
              ST_SetSRID(ST_MakePoint(19.7848, 50.0777), 4326)::geography,
              'Public Domain', 'OurAirports', 'HIGH', '{}'::jsonb,
              '2026-11-01T12:00:00Z'),
             ('OPENAIP', 'pending-airport', 'EPLL', 'EPLL', NULL,
              'PENDING OPENAIP AIRPORT', 'Airfield Civil', NULL, NULL, 'PL',
              185.0, 51.7217, 19.3981,
              ST_SetSRID(ST_MakePoint(19.3981, 51.7217), 4326)::geography,
              'CC BY-NC 4.0', 'OpenAIP', 'MEDIUM', '{}'::jsonb,
              '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("remaining airports");

    sqlx::query(
        "INSERT INTO external_runways
             (source, external_id, airport_external_id, airport_ident, length_m,
              width_m, surface, lighted, closed, le_ident, le_lat, le_lon,
              le_elevation_m, le_heading, he_ident, he_lat, he_lon,
              he_elevation_m, he_heading, raw, fetched_at)
         VALUES
             ('OURAIRPORTS', '249997', '1001', 'EPWA', 3000.1, 60.0, 'ASP',
              true, false, '11', 52.17, 20.96, 110.3, 169.0, '29', 52.16,
              20.97, 110.3, 349.0, '{}'::jsonb, '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("runway");

    sqlx::query(
        "INSERT INTO external_airport_frequencies
             (source, external_id, airport_external_id, airport_ident,
              frequency_type, description, frequency_hz, raw, fetched_at)
         VALUES
             ('OURAIRPORTS', '4001', '1001', 'EPWA', 'TWR', 'Warsaw Tower',
              118300000, '{}'::jsonb, '2026-11-01T12:00:00Z'),
             ('OURAIRPORTS', '4003', '1001', 'EPWA', 'ATIS', 'Warsaw ATIS',
              118025000, '{}'::jsonb, '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("frequencies");

    sqlx::query(
        "INSERT INTO external_navaids
             (source, external_id, ident, name, navaid_type, frequency_hz,
              latitude, longitude, location, elevation_m, iso_country,
              associated_airport, usage_type, power, license, attribution,
              confidence, raw, fetched_at)
         VALUES
             ('OURAIRPORTS', '3001', 'WAW', 'Warszawa', 'VOR-DME', 114900000,
              52.16, 20.96,
              ST_SetSRID(ST_MakePoint(20.96, 52.16), 4326)::geography,
              110.0, 'PL', 'EPWA', 'HI', 'HIGH', 'Public Domain', 'OurAirports',
              'HIGH', '{}'::jsonb, '2026-11-01T12:00:00Z'),
             ('OPENAIP', 'pending-navaid', 'BYZ', 'BYDGOSZCZ', 'DVOR-DME',
              112700000, 53.09833, 17.97167,
              ST_SetSRID(ST_MakePoint(17.97167, 53.09833), 4326)::geography,
              67.0, 'PL', NULL, NULL, NULL, 'CC BY-NC 4.0', 'OpenAIP', 'MEDIUM',
              '{}'::jsonb, '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("navaids");

    sqlx::query(
        "INSERT INTO external_airspaces
             (source, external_id, name, airspace_class, airspace_type, country,
              lower_limit_m, upper_limit_m, lower_raw, upper_raw, geometry,
              license, attribution, confidence, raw, fetched_at)
         VALUES
             ('OPENAIP', 'airspace-1', 'MTMA DĘBLIN', 'D', 'TMA', 'PL',
              609.6, 2895.6, '{\"value\":2000,\"unit\":1}'::jsonb,
              '{\"value\":95,\"unit\":6}'::jsonb,
              ST_Multi(ST_GeomFromText(
                  'POLYGON((21.6 51.4, 22.4 51.4, 22.4 51.9, 21.6 51.9, 21.6 51.4))',
                  4326)),
              'CC BY-NC 4.0', 'OpenAIP', 'MEDIUM', '{}'::jsonb,
              '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("airspace");

    Fixtures { airport_id }
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn airport_list_filters_paginates_and_hides_pending_sources(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "aviation-list-admin",
        "aviation list password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let body = body_json(get(&app, "/api/v1/airports", &jar, IP_LIST).await).await;
    assert_eq!(
        body["total"], 2,
        "only approved OurAirports rows are visible"
    );
    assert!(
        !body.to_string().contains("PENDING OPENAIP AIRPORT"),
        "a pending licence source must stay hidden"
    );

    let warsaw = body_json(get(&app, "/api/v1/airports?q=Warszawa", &jar, IP_LIST).await).await;
    assert_eq!(warsaw["total"], 1);
    assert_eq!(warsaw["items"][0]["icao"], "EPWA");
    assert_eq!(warsaw["items"][0]["source"], "OURAIRPORTS");
    assert_eq!(warsaw["items"][0]["license"], "Public Domain");
    assert_eq!(warsaw["items"][0]["attribution"], "OurAirports");

    let by_icao = body_json(get(&app, "/api/v1/airports?icao=epwa", &jar, IP_LIST).await).await;
    assert_eq!(by_icao["total"], 1, "ICAO filters are case-normalized");

    let by_type =
        body_json(get(&app, "/api/v1/airports?type=large_airport", &jar, IP_LIST).await).await;
    assert_eq!(by_type["total"], 1);

    let by_bbox = body_json(
        get(
            &app,
            "/api/v1/airports?bbox=20.8,52.0,21.2,52.4",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(by_bbox["total"], 1);

    let page = body_json(get(&app, "/api/v1/airports?limit=1&offset=1", &jar, IP_LIST).await).await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);

    let detail = body_json(
        get(
            &app,
            &format!("/api/v1/airports/{}", fixtures.airport_id),
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(detail["airport"]["icao"], "EPWA");
    assert_eq!(detail["runways"].as_array().expect("runways").len(), 1);
    assert_eq!(detail["runways"][0]["le_ident"], "11");
    assert_eq!(
        detail["frequencies"].as_array().expect("frequencies").len(),
        2
    );
    assert_eq!(detail["frequencies"][0]["frequency_hz"], 118025000);

    let missing = get(
        &app,
        &format!("/api/v1/airports/{}", Uuid::new_v4()),
        &jar,
        IP_LIST,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn navaid_list_filters_units_and_hides_pending_sources(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_NAVAIDS,
        "aviation-navaid-admin",
        "aviation navaid password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let body = body_json(get(&app, "/api/v1/navaids", &jar, IP_NAVAIDS).await).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["ident"], "WAW");
    assert_eq!(body["items"][0]["frequency_hz"], 114900000);

    for (query, expected) in [
        ("ident=waw", 1),
        ("type=vor-dme", 1),
        ("type=NDB", 0),
        ("min_frequency_hz=114000000&max_frequency_hz=115000000", 1),
        ("min_frequency_hz=115000000", 0),
        ("q=Warszawa", 1),
        ("bbox=20.8,52.0,21.2,52.4", 1),
    ] {
        let body =
            body_json(get(&app, &format!("/api/v1/navaids?{query}"), &jar, IP_NAVAIDS).await).await;
        assert_eq!(body["total"], expected, "{query}");
    }

    let invalid = get(
        &app,
        "/api/v1/navaids?min_frequency_hz=120000000&max_frequency_hz=110000000",
        &jar,
        IP_NAVAIDS,
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let zero = get(&app, "/api/v1/navaids?min_frequency_hz=0", &jar, IP_NAVAIDS).await;
    assert_eq!(zero.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn airspace_list_is_empty_until_the_source_is_approved(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AIRSPACES,
        "aviation-airspace-admin",
        "aviation airspace password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let hidden = body_json(get(&app, "/api/v1/airspaces", &jar, IP_AIRSPACES).await).await;
    assert_eq!(hidden["total"], 0, "pending OpenAIP airspaces stay hidden");

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'approved'
         WHERE key = 'OPENAIP'",
    )
    .execute(&state.db)
    .await
    .expect("approve OpenAIP for the test");

    let body = body_json(get(&app, "/api/v1/airspaces", &jar, IP_AIRSPACES).await).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["name"], "MTMA DĘBLIN");
    assert_eq!(body["items"][0]["airspace_type"], "TMA");
    assert_eq!(body["items"][0]["airspace_class"], "D");
    assert_eq!(body["items"][0]["license"], "CC BY-NC 4.0");
    assert_eq!(body["items"][0]["attribution"], "OpenAIP");

    for (query, expected) in [
        ("q=MTMA", 1),
        ("class=d", 1),
        ("type=tma", 1),
        ("class=G", 0),
        ("bbox=21.0,51.0,23.0,52.0", 1),
        ("bbox=14.0,49.0,15.0,50.0", 0),
    ] {
        let body = body_json(
            get(
                &app,
                &format!("/api/v1/airspaces?{query}"),
                &jar,
                IP_AIRSPACES,
            )
            .await,
        )
        .await;
        assert_eq!(body["total"], expected, "{query}");
    }

    let navaids = body_json(get(&app, "/api/v1/navaids", &jar, IP_AIRSPACES).await).await;
    assert_eq!(navaids["total"], 2);
    assert!(
        navaids.to_string().contains("BYZ"),
        "the approved OpenAIP navaid becomes visible"
    );

    let airports = body_json(get(&app, "/api/v1/airports", &jar, IP_AIRSPACES).await).await;
    assert_eq!(airports["total"], 3);
    assert!(
        airports.to_string().contains("PENDING OPENAIP AIRPORT"),
        "the approved OpenAIP airport becomes visible"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aviation_query_validation_rejects_bad_bounds(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "aviation-validation-admin",
        "aviation validation password",
    )
    .await;

    for uri in [
        "/api/v1/airports?bbox=1,2,3",
        "/api/v1/airports?bbox=200,0,201,1",
        "/api/v1/airports?bbox=10,60,9,59",
        "/api/v1/airports?bbox=nan,0,1,1",
    ] {
        let response = get(&app, uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}
