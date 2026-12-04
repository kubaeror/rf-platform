//! Phase C10a GIOŚ air-quality MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test environment_tiles -- --ignored`

mod common;

use axum::Router;
use axum::http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, login_as_admin, request, send, state};

const IP_RENDER: &str = "198.51.100.203";
const IP_ETAG: &str = "198.51.100.204";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

async fn seed_fixtures(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO env_stations
             (source_key, external_id, station_kind, name, city, voivodeship,
              location, location_precision, metadata, first_seen_at, last_seen_at,
              license, attribution, raw)
         VALUES
             ('GIOS', '52', 'AIR_QUALITY', 'Warszawa Krucza', 'Warszawa',
              'mazowieckie',
              ST_SetSRID(ST_MakePoint(21.0067, 52.2297), 4326)::geography,
              'EXACT', '{}'::jsonb,
              '2026-12-04T09:00:00Z', '2026-12-04T09:00:00Z',
              'CC BY 4.0', 'Źródło danych: GIOŚ - EKOINFONET',
              '{\"sentinel\":\"STATION_RAW_SENTINEL\"}'::jsonb),
             ('GIOS', '55', 'AIR_QUALITY', 'Poznań Cytadela', 'Poznań',
              'wielkopolskie',
              ST_SetSRID(ST_MakePoint(16.9252, 52.4064), 4326)::geography,
              'EXACT', '{}'::jsonb,
              '2026-12-04T09:00:00Z', '2026-12-04T09:00:00Z',
              'CC BY 4.0', 'Źródło danych: GIOŚ - EKOINFONET',
              '{\"sentinel\":\"STATION_RAW_SENTINEL\"}'::jsonb),
             ('GIOS', '53', 'AIR_QUALITY', 'Gdańsk Wrzeszcz', 'Gdańsk',
              'pomorskie', NULL, 'UNKNOWN', '{}'::jsonb,
              '2026-12-04T09:00:00Z', '2026-12-04T09:00:00Z',
              'CC BY 4.0', 'Źródło danych: GIOŚ - EKOINFONET',
              '{\"sentinel\":\"STATION_RAW_SENTINEL\"}'::jsonb)",
    )
    .execute(pool)
    .await
    .expect("stations");

    sqlx::query(
        "INSERT INTO env_current
             (station_id, variable, value, unit, observed_at, quality, detail, raw)
         SELECT s.id, 'aqi', 3, 'index', now() - interval '1 hour', 'OK',
                '{\"category\":\"Umiarkowany\",\"critical\":\"PM10\"}'::jsonb,
                '{\"sentinel\":\"CURRENT_RAW_SENTINEL\"}'::jsonb
         FROM env_stations s
         WHERE s.source_key = 'GIOS' AND s.external_id = '52'",
    )
    .execute(pool)
    .await
    .expect("Warsaw AQI");
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str, headers: HeaderMap) -> Response {
    let mut request = request(Method::GET, uri, ip, jar, false, None);
    request.headers_mut().extend(headers);
    send(app, request).await
}

async fn body_bytes(response: Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes()
        .to_vec()
}

fn body_contains(bytes: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(bytes).contains(needle)
}

fn header(response: &Response, name: axum::http::header::HeaderName) -> Option<&str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn air_quality_tile_renders_points_properties_and_gate(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "environment-tile-admin",
        "environment tile password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let uri = "/api/v1/map/tiles/air_quality/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
    let bytes = body_bytes(response).await;
    for expected in [
        "air_quality",
        "Warszawa Krucza",
        "Warszawa",
        "Umiarkowany",
        "Poznań Cytadela",
        "aqi",
        "category",
        "name",
        "city",
        "observed_at",
        "52",
    ] {
        assert!(
            body_contains(&bytes, expected),
            "tile must expose {expected}"
        );
    }
    assert!(
        !body_contains(&bytes, "Gdańsk Wrzeszcz"),
        "a station without coordinates must not render"
    );
    assert!(
        !body_contains(&bytes, "STATION_RAW_SENTINEL")
            && !body_contains(&bytes, "CURRENT_RAW_SENTINEL"),
        "raw payloads must never reach the tile"
    );

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'GIOS'")
        .execute(&state.db)
        .await
        .expect("disable GIOS");
    assert!(
        body_bytes(get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await)
            .await
            .is_empty(),
        "a disabled source renders an empty tile"
    );

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending'
         WHERE key = 'GIOS'",
    )
    .execute(&state.db)
    .await
    .expect("set GIOS pending");
    assert!(
        body_bytes(get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await)
            .await
            .is_empty(),
        "a pending licence renders an empty tile"
    );

    sqlx::query("UPDATE source_catalog SET license_status = 'approved' WHERE key = 'GIOS'")
        .execute(&state.db)
        .await
        .expect("re-approve GIOS");
    assert!(
        !body_bytes(get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await)
            .await
            .is_empty(),
        "the approved source renders again"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn air_quality_tile_is_current_only_and_supports_etags(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ETAG,
        "environment-etag-admin",
        "environment etag password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let as_of = get(
        &app,
        "/api/v1/map/tiles/air_quality/0/0/0.mvt?as_of=2026-01-01",
        &jar,
        IP_ETAG,
        HeaderMap::new(),
    )
    .await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);

    let uri = "/api/v1/map/tiles/air_quality/0/0/0.mvt";
    let first = get(&app, uri, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG).expect("tile ETag").to_string();
    assert!(!body_bytes(first).await.is_empty());

    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, etag.parse().expect("valid ETag"));
    let second = get(&app, uri, &jar, IP_ETAG, headers).await;
    assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
}
