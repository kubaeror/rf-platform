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
                '{\"category\":\"Dostateczny\",\"critical\":\"PM10\"}'::jsonb,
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
        "Dostateczny",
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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn air_quality_tile_omits_observed_at_for_null_value_aqi(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "environment-null-aqi-tile-admin",
        "environment null aqi tile password",
    )
    .await;

    sqlx::query(
        "INSERT INTO env_stations
             (source_key, external_id, station_kind, name, city, voivodeship,
              location, location_precision, metadata, first_seen_at, last_seen_at,
              license, attribution, raw)
         VALUES
             ('GIOS', '60', 'AIR_QUALITY', 'Null AQI Station', 'Lublin',
              'lubelskie',
              ST_SetSRID(ST_MakePoint(22.5684, 51.2465), 4326)::geography,
              'EXACT', '{}'::jsonb,
              '2026-12-04T09:00:00Z', '2026-12-04T09:00:00Z',
              'CC BY 4.0', 'Źródło danych: GIOŚ - EKOINFONET',
              '{}'::jsonb)",
    )
    .execute(&state.db)
    .await
    .expect("null AQI station");

    sqlx::query(
        "INSERT INTO env_current
             (station_id, variable, value, unit, observed_at, quality, detail, raw)
         SELECT s.id, 'aqi', NULL, 'index', now(), 'MISSING', '{}'::jsonb,
                '{}'::jsonb
         FROM env_stations s
         WHERE s.source_key = 'GIOS' AND s.external_id = '60'",
    )
    .execute(&state.db)
    .await
    .expect("null AQI row");

    let uri = "/api/v1/map/tiles/air_quality/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    assert!(body_contains(&bytes, "Null AQI Station"));
    let layers = mvt_layers(&bytes);
    let layer = layers
        .iter()
        .find(|layer| layer.name == "air_quality")
        .expect("air_quality layer");
    assert_eq!(layer.feature_keys.len(), 1);
    let feature_keys = &layer.feature_keys[0];
    assert!(
        feature_keys.iter().any(|key| key == "name"),
        "the station feature must keep its name property"
    );
    assert!(
        !feature_keys.iter().any(|key| key == "observed_at"),
        "a null AQI value must not emit an observed_at property"
    );
    assert!(
        !feature_keys.iter().any(|key| key == "aqi"),
        "a null AQI value must not emit an aqi property"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn air_quality_tile_requires_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    let response = get(
        &app,
        "/api/v1/map/tiles/air_quality/0/0/0.mvt",
        &jar,
        IP_RENDER,
        HeaderMap::new(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// Minimal MVT protobuf reader used to assert that null-valued properties are
/// omitted from a feature's tags (ST_AsMVT still lists every column key).
struct MvtLayer {
    name: String,
    feature_keys: Vec<Vec<String>>,
}

fn mvt_layers(bytes: &[u8]) -> Vec<MvtLayer> {
    let mut layers = Vec::new();
    let mut position = 0;

    while position < bytes.len() {
        let header = read_varint(bytes, &mut position).expect("tile field header");
        let field = header >> 3;
        let wire = header & 7;
        if field == 3 && wire == 2 {
            let layer = read_length_delimited(bytes, &mut position).expect("layer");
            layers.push(parse_mvt_layer(layer));
        } else {
            skip_field(bytes, &mut position, wire);
        }
    }

    layers
}

fn parse_mvt_layer(bytes: &[u8]) -> MvtLayer {
    let mut name = String::new();
    let mut keys = Vec::new();
    let mut tag_indices = Vec::new();
    let mut position = 0;

    while position < bytes.len() {
        let header = read_varint(bytes, &mut position).expect("layer field header");
        let field = header >> 3;
        let wire = header & 7;
        match (field, wire) {
            (1, 2) => {
                name = String::from_utf8_lossy(
                    read_length_delimited(bytes, &mut position).expect("layer name"),
                )
                .into_owned();
            }
            (2, 2) => {
                let feature = read_length_delimited(bytes, &mut position).expect("feature");
                tag_indices.push(parse_mvt_feature_tags(feature));
            }
            (3, 2) => {
                keys.push(
                    String::from_utf8_lossy(
                        read_length_delimited(bytes, &mut position).expect("layer key"),
                    )
                    .into_owned(),
                );
            }
            _ => skip_field(bytes, &mut position, wire),
        }
    }

    let feature_keys = tag_indices
        .into_iter()
        .map(|tags| {
            tags.as_chunks::<2>()
                .0
                .iter()
                .filter_map(|pair| keys.get(pair[0] as usize).cloned())
                .collect()
        })
        .collect();

    MvtLayer { name, feature_keys }
}

fn parse_mvt_feature_tags(bytes: &[u8]) -> Vec<u32> {
    let mut tags = Vec::new();
    let mut position = 0;

    while position < bytes.len() {
        let header = read_varint(bytes, &mut position).expect("feature field header");
        let field = header >> 3;
        let wire = header & 7;
        if field == 2 && wire == 2 {
            let packed = read_length_delimited(bytes, &mut position).expect("feature tags");
            let mut packed_position = 0;
            while packed_position < packed.len() {
                tags.push(read_varint(packed, &mut packed_position).expect("packed tag") as u32);
            }
        } else {
            skip_field(bytes, &mut position, wire);
        }
    }

    tags
}

fn read_varint(bytes: &[u8], position: &mut usize) -> Option<u64> {
    let mut value = 0_u64;
    let mut shift = 0;
    loop {
        let byte = *bytes.get(*position)?;
        *position += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
}

fn read_length_delimited<'a>(bytes: &'a [u8], position: &mut usize) -> Option<&'a [u8]> {
    let length = read_varint(bytes, position)? as usize;
    let end = position.checked_add(length)?;
    let slice = bytes.get(*position..end)?;
    *position = end;
    Some(slice)
}

fn skip_field(bytes: &[u8], position: &mut usize, wire: u64) {
    match wire {
        0 => {
            read_varint(bytes, position);
        }
        1 => *position = position.saturating_add(8),
        2 => {
            if let Some(length) = read_varint(bytes, position) {
                *position = position.saturating_add(length as usize);
            }
        }
        5 => *position = position.saturating_add(4),
        _ => *position = bytes.len(),
    }
}
