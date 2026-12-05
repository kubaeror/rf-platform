//! Phase C11 UKE DAB+ and DVB-T/T2 MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test broadcast_tiles -- --ignored`

mod common;

use axum::Router;
use axum::http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::PgPool;

use api_server::app;

use common::broadcast::{self, RAW_SENTINEL};
use common::{CookieJar, login_as_admin, request, send, state};

const IP_RENDER: &str = "198.51.100.120";
const IP_ETAG: &str = "198.51.100.121";
const IP_AUTH: &str = "198.51.100.122";
const IP_DVB_RENDER: &str = "198.51.100.140";
const IP_DVB_ETAG: &str = "198.51.100.141";
const IP_DVB_AUTH: &str = "198.51.100.142";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const TILE_URI: &str = "/api/v1/map/tiles/broadcast_sites/0/0/0.mvt";
const DVB_TILE_URI: &str = "/api/v1/map/tiles/broadcast_dvb_sites/0/0/0.mvt";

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
async fn broadcast_site_tiles_render_only_current_sites_from_an_approved_source(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "broadcast-tile-admin",
        "broadcast tile password",
    )
    .await;
    broadcast::seed(&state.db).await;

    let response = get(&app, TILE_URI, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
    let bytes = body_bytes(response).await;

    assert!(body_contains(&bytes, "broadcast_sites"), "layer name");
    assert!(
        body_contains(&bytes, "Warszawa"),
        "a current site is rendered"
    );
    assert!(
        body_contains(&bytes, "Katowice"),
        "a second current site is rendered"
    );
    assert!(
        !body_contains(&bytes, "Wrocław"),
        "a site with only expired transmitters must not render"
    );
    assert!(
        !body_contains(&bytes, RAW_SENTINEL),
        "internal raw data must never reach a tile"
    );
    assert!(body_contains(&bytes, "MUXR3"));
    assert!(body_contains(&bytes, "MUXRL Warszawa"));
    assert!(body_contains(&bytes, "11A"));
    assert!(body_contains(&bytes, "10B"));
    assert!(body_contains(&bytes, "CC BY 4.0"));

    let layers = mvt_layers(&bytes);
    let layer = layers
        .iter()
        .find(|layer| layer.name == "broadcast_sites")
        .expect("broadcast_sites layer");
    assert_eq!(
        layer.feature_keys.len(),
        2,
        "only the two sites with current transmitters are rendered"
    );
    for key in [
        "site_id",
        "external_id",
        "name",
        "voivodeship",
        "network",
        "block",
        "transmitter_count",
        "erp",
        "source",
        "license",
        "attribution",
    ] {
        assert!(
            layer
                .feature_keys
                .iter()
                .any(|keys| keys.iter().any(|candidate| candidate == key)),
            "broadcast_sites tile must expose {key}"
        );
    }

    broadcast::set_gate(&state.db, true, "pending").await;
    let pending = get(&app, TILE_URI, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(pending.status(), StatusCode::OK);
    assert!(
        body_bytes(pending).await.is_empty(),
        "an enabled source with a pending licence renders an empty tile"
    );

    broadcast::set_gate(&state.db, false, "approved").await;
    let disabled = get(&app, TILE_URI, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(disabled.status(), StatusCode::OK);
    assert!(
        body_bytes(disabled).await.is_empty(),
        "a disabled but approved source renders an empty tile"
    );

    broadcast::open_gate(&state.db).await;
    let reopened = get(&app, TILE_URI, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(reopened.status(), StatusCode::OK);
    assert!(
        !body_bytes(reopened).await.is_empty(),
        "an enabled, approved source renders the layer again"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadcast_site_tiles_are_current_only_and_support_etags(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ETAG,
        "broadcast-tile-etag-admin",
        "broadcast tile etag password",
    )
    .await;
    broadcast::seed(&state.db).await;

    let as_of = "/api/v1/map/tiles/broadcast_sites/0/0/0.mvt?as_of=2026-01-01";
    let response = get(&app, as_of, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "the DAB layer is current-only"
    );

    let category = "/api/v1/map/tiles/broadcast_sites/0/0/0.mvt?category=HOTSPOT";
    let response = get(&app, category, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "the DAB layer has no category dimension"
    );

    let first = get(&app, TILE_URI, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG).expect("tile ETag").to_string();
    assert!(!body_bytes(first).await.is_empty());

    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, etag.parse().expect("valid ETag"));
    let second = get(&app, TILE_URI, &jar, IP_ETAG, headers).await;
    assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadcast_site_tile_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, TILE_URI, &jar, IP_AUTH, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadcast_dvb_site_tiles_render_only_current_dvb_sites(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_RENDER,
        "broadcast-dvb-tile-admin",
        "broadcast dvb tile password",
    )
    .await;

    let empty = get(&app, DVB_TILE_URI, &jar, IP_DVB_RENDER, HeaderMap::new()).await;
    assert_eq!(empty.status(), StatusCode::OK);
    assert!(
        body_bytes(empty).await.is_empty(),
        "an approved source with no rows renders an empty DVB tile"
    );

    broadcast::seed(&state.db).await;
    broadcast::seed_dvb(&state.db).await;

    let response = get(&app, DVB_TILE_URI, &jar, IP_DVB_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
    let bytes = body_bytes(response).await;

    assert!(body_contains(&bytes, "broadcast_dvb_sites"), "layer name");
    assert!(
        body_contains(&bytes, "Warszawa, al. Bema 1"),
        "a current DVB site is rendered"
    );
    assert!(
        body_contains(&bytes, "Katowice, ul. Bytkowska 1"),
        "a second current DVB site is rendered"
    );
    assert!(
        body_contains(&bytes, "Opole"),
        "the DVB transmitter on a shared site is rendered"
    );
    assert!(
        !body_contains(&bytes, "Ślężna"),
        "a site with only expired DVB transmitters must not render"
    );
    assert!(
        !body_contains(&bytes, "Gdańsk"),
        "a site with only 5G transmitters must not render"
    );
    assert!(
        !body_contains(&bytes, "Narutowicza"),
        "a site with an expired DVB permit and only a current 5G transmitter must not render"
    );
    assert!(
        !body_contains(&bytes, "5G Broadcast"),
        "the stored 5G network must never reach the DVB tile"
    );
    assert!(
        !body_contains(&bytes, "Jana Pawła"),
        "a DAB site must not leak into the DVB layer"
    );
    assert!(
        !body_contains(&bytes, "Mickiewicza"),
        "a DAB site must not leak into the DVB layer"
    );
    assert!(
        !body_contains(&bytes, RAW_SENTINEL),
        "internal raw data must never reach a tile"
    );
    assert!(body_contains(&bytes, "MUX3"));
    assert!(body_contains(&bytes, "MUX8"));
    assert!(body_contains(&bytes, "MUXL1"));
    assert!(body_contains(&bytes, "MUX Litwa"));
    assert!(body_contains(&bytes, "CC BY 4.0"));

    let layers = mvt_layers(&bytes);
    assert_eq!(layers.len(), 1, "one DVB layer per tile");
    let layer = layers
        .iter()
        .find(|layer| layer.name == "broadcast_dvb_sites")
        .expect("broadcast_dvb_sites layer");
    assert_eq!(
        layer.feature_keys.len(),
        3,
        "only sites with current, non-5G DVB transmitters are rendered"
    );
    for key in [
        "site_id",
        "external_id",
        "name",
        "voivodeship",
        "network",
        "block",
        "transmitter_count",
        "erp",
        "source",
        "license",
        "attribution",
    ] {
        assert!(
            layer
                .feature_keys
                .iter()
                .any(|keys| keys.iter().any(|candidate| candidate == key)),
            "broadcast_dvb_sites tile must expose {key}"
        );
    }

    let dab_response = get(&app, TILE_URI, &jar, IP_DVB_RENDER, HeaderMap::new()).await;
    assert_eq!(dab_response.status(), StatusCode::OK);
    let dab_bytes = body_bytes(dab_response).await;
    assert!(body_contains(&dab_bytes, "broadcast_sites"));
    assert!(
        !body_contains(&dab_bytes, "broadcast_dvb_sites"),
        "the DAB layer must not expose the DVB layer name"
    );
    assert!(
        !body_contains(&dab_bytes, "al. Bema 1"),
        "a DVB site must not leak into the DAB layer"
    );
    let dab_layers = mvt_layers(&dab_bytes);
    let dab_layer = dab_layers
        .iter()
        .find(|layer| layer.name == "broadcast_sites")
        .expect("broadcast_sites layer");
    assert_eq!(dab_layer.feature_keys.len(), 2);

    broadcast::set_dvb_gate(&state.db, true, "pending").await;
    let pending = get(&app, DVB_TILE_URI, &jar, IP_DVB_RENDER, HeaderMap::new()).await;
    assert_eq!(pending.status(), StatusCode::OK);
    assert!(
        body_bytes(pending).await.is_empty(),
        "an enabled DVB source with a pending licence renders an empty tile"
    );

    broadcast::set_dvb_gate(&state.db, false, "approved").await;
    let disabled = get(&app, DVB_TILE_URI, &jar, IP_DVB_RENDER, HeaderMap::new()).await;
    assert_eq!(disabled.status(), StatusCode::OK);
    assert!(
        body_bytes(disabled).await.is_empty(),
        "a disabled but approved DVB source renders an empty tile"
    );

    broadcast::open_dvb_gate(&state.db).await;
    let reopened = get(&app, DVB_TILE_URI, &jar, IP_DVB_RENDER, HeaderMap::new()).await;
    assert_eq!(reopened.status(), StatusCode::OK);
    assert!(
        !body_bytes(reopened).await.is_empty(),
        "an enabled, approved DVB source renders the layer again"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadcast_dvb_site_tiles_are_current_only_and_support_etags(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_ETAG,
        "broadcast-dvb-tile-etag-admin",
        "broadcast dvb tile etag password",
    )
    .await;
    broadcast::seed_dvb(&state.db).await;

    let as_of = "/api/v1/map/tiles/broadcast_dvb_sites/0/0/0.mvt?as_of=2026-01-01";
    let response = get(&app, as_of, &jar, IP_DVB_ETAG, HeaderMap::new()).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "the DVB layer is current-only"
    );

    let category = "/api/v1/map/tiles/broadcast_dvb_sites/0/0/0.mvt?category=HOTSPOT";
    let response = get(&app, category, &jar, IP_DVB_ETAG, HeaderMap::new()).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "the DVB layer has no category dimension"
    );

    let first = get(&app, DVB_TILE_URI, &jar, IP_DVB_ETAG, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG).expect("tile ETag").to_string();
    assert!(!body_bytes(first).await.is_empty());

    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, etag.parse().expect("valid ETag"));
    let second = get(&app, DVB_TILE_URI, &jar, IP_DVB_ETAG, headers).await;
    assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadcast_dvb_site_tile_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, DVB_TILE_URI, &jar, IP_DVB_AUTH, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// Minimal MVT protobuf reader used to assert the layer name, feature count,
/// and the property keys present on each feature.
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
