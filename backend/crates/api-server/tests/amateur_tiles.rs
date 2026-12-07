//! Phase C8a amateur-network MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test amateur_tiles -- --ignored`
//!
//! The PZK layer is current-only, PZK-only, and gated on an enabled,
//! licence-approved source plus an enabled network. AllStar/M17/DVRef never
//! render here.

mod common;

use axum::Router;
use axum::http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::PgPool;

use api_server::app;

use common::amateur::{self, RAW_SENTINEL};
use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_RENDER: &str = "198.51.100.220";
const IP_ETAG: &str = "198.51.100.221";
const IP_AUTH: &str = "198.51.100.222";
const IP_OPTOUT: &str = "198.51.100.223";
const IP_NO_POINT: &str = "198.51.100.224";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const TILE_URI: &str = "/api/v1/map/tiles/amateur_nodes/0/0/0.mvt";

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
async fn amateur_node_tile_renders_pzk_only_with_expected_properties(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "amateur-tile-admin",
        "amateur tile password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    let response = get(&app, TILE_URI, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
    let bytes = body_bytes(response).await;

    assert!(body_contains(&bytes, "amateur_nodes"), "layer name");
    assert!(body_contains(&bytes, "SR1ASR"), "a PZK node is rendered");
    assert!(
        body_contains(&bytes, "Szczecin"),
        "the node name is rendered"
    );
    assert!(body_contains(&bytes, "DMR"), "the node modes are rendered");
    assert!(
        body_contains(&bytes, "1906"),
        "the stable node id is rendered"
    );
    assert!(
        !body_contains(&bytes, "SP9TT"),
        "AllStar nodes are not part of the PZK layer"
    );
    assert!(
        !body_contains(&bytes, "M17-512"),
        "M17 reflectors never render in the node layer"
    );
    assert!(
        !body_contains(&bytes, "YSF-TEST"),
        "pending DVRef data never renders"
    );
    assert!(
        !body_contains(&bytes, RAW_SENTINEL),
        "internal raw data must never reach a tile"
    );

    let layers = mvt_layers(&bytes);
    let layer = layers
        .iter()
        .find(|layer| layer.name == "amateur_nodes")
        .expect("amateur_nodes layer");
    assert_eq!(
        layer.features.len() as i64,
        fixtures.pzk_geolocated_nodes,
        "every geolocated PZK node renders; the LOW/no-point row is omitted"
    );

    let mut keys: Vec<&str> = layer
        .features
        .iter()
        .flat_map(|tags| layer.properties(tags))
        .map(|(key, _)| key)
        .collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(
        keys,
        [
            "callsign",
            "freq_hz",
            "modes",
            "name",
            "node_id",
            "offset_hz",
            "status"
        ],
        "the tile exposes exactly the seven documented properties"
    );

    let feature = layer
        .features
        .iter()
        .find(|tags| {
            layer
                .properties(tags)
                .iter()
                .any(|(key, value)| *key == "callsign" && value.as_str() == Some("SR1ASR"))
        })
        .expect("SR1ASR feature");
    let properties = layer.properties(feature);
    let mut names: Vec<&str> = properties.iter().map(|(key, _)| *key).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "callsign",
            "freq_hz",
            "modes",
            "name",
            "node_id",
            "offset_hz",
            "status"
        ],
        "the SR1ASR feature has every property (none are null)"
    );

    let value = |key: &str| {
        properties
            .iter()
            .find(|(candidate, _)| *candidate == key)
            .map(|(_, value)| *value)
            .unwrap_or_else(|| panic!("missing property {key}"))
    };
    assert_eq!(value("node_id").as_str(), Some("1906"));
    assert_eq!(value("callsign").as_str(), Some("SR1ASR"));
    assert_eq!(value("name").as_str(), Some("Szczecin"));
    assert_eq!(value("modes").as_str(), Some("DMR"));
    assert_eq!(value("status").as_str(), Some("on_air"));
    assert_eq!(value("freq_hz").as_i64(), Some(438_625_000));
    assert_eq!(value("offset_hz").as_i64(), Some(-7_600_000));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_node_tile_skips_rows_without_a_point(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_NO_POINT,
        "amateur-tile-no-point-admin",
        "amateur tile no point password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    let before = get(&app, TILE_URI, &jar, IP_NO_POINT, HeaderMap::new()).await;
    assert_eq!(before.status(), StatusCode::OK);
    let before = body_bytes(before).await;

    let external_id = amateur::seed_no_point_node(&state.db).await;
    assert_eq!(external_id, "9901");

    let all_nodes = body_json(
        get(
            &app,
            "/api/v1/amateur/nodes",
            &jar,
            IP_NO_POINT,
            HeaderMap::new(),
        )
        .await,
    )
    .await;
    assert_eq!(
        all_nodes["total"],
        fixtures.pzk_nodes + fixtures.allstar_nodes + 1,
        "the JSON API counts the no-point row"
    );

    let nodes = body_json(
        get(
            &app,
            "/api/v1/amateur/nodes?q=SR0NPT",
            &jar,
            IP_NO_POINT,
            HeaderMap::new(),
        )
        .await,
    )
    .await;
    assert_eq!(nodes["total"], 1);
    assert!(nodes["items"][0]["lat"].is_null());
    assert!(nodes["items"][0]["lon"].is_null());
    assert_eq!(
        nodes["items"][0]["confidence"], "LOW",
        "the parser keeps the row without a point"
    );

    let detail = get(
        &app,
        "/api/v1/amateur/nodes/PZK/9901",
        &jar,
        IP_NO_POINT,
        HeaderMap::new(),
    )
    .await;
    assert_eq!(detail.status(), StatusCode::OK);

    let after = get(&app, TILE_URI, &jar, IP_NO_POINT, HeaderMap::new()).await;
    assert_eq!(after.status(), StatusCode::OK);
    let after = body_bytes(after).await;
    assert!(
        !body_contains(&after, "SR0NPT"),
        "a no-point row must not render in the tile"
    );
    let before_layer = mvt_layers(&before)
        .into_iter()
        .find(|layer| layer.name == "amateur_nodes")
        .expect("amateur_nodes layer");
    let after_layer = mvt_layers(&after)
        .into_iter()
        .find(|layer| layer.name == "amateur_nodes")
        .expect("amateur_nodes layer");
    assert_eq!(
        after_layer.features.len(),
        before_layer.features.len(),
        "adding a no-point row does not change the rendered feature count"
    );
    assert_eq!(
        after_layer.features.len() as i64,
        fixtures.pzk_geolocated_nodes
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_node_tile_is_current_only_and_gated_by_pzk(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ETAG,
        "amateur-tile-gate-admin",
        "amateur tile gate password",
    )
    .await;
    amateur::seed(&state.db).await;

    let as_of = "/api/v1/map/tiles/amateur_nodes/0/0/0.mvt?as_of=2026-01-01";
    let response = get(&app, as_of, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "the amateur node layer is current-only"
    );

    let category = "/api/v1/map/tiles/amateur_nodes/0/0/0.mvt?category=HOTSPOT";
    let response = get(&app, category, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "the amateur node layer has no category dimension"
    );

    amateur::set_source_gate(&state.db, "PZK", false, "approved").await;
    let disabled = get(&app, TILE_URI, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(disabled.status(), StatusCode::OK);
    assert!(
        body_bytes(disabled).await.is_empty(),
        "a disabled source renders an empty tile"
    );

    amateur::set_source_gate(&state.db, "PZK", true, "pending").await;
    let pending = get(&app, TILE_URI, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(pending.status(), StatusCode::OK);
    assert!(
        body_bytes(pending).await.is_empty(),
        "a pending licence renders an empty tile"
    );

    amateur::set_source_gate(&state.db, "PZK", true, "approved").await;
    amateur::set_network_enabled(&state.db, "PZK", false).await;
    let network_disabled = get(&app, TILE_URI, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(network_disabled.status(), StatusCode::OK);
    assert!(
        body_bytes(network_disabled).await.is_empty(),
        "a disabled network renders an empty tile"
    );

    amateur::set_network_enabled(&state.db, "PZK", true).await;
    let reopened = get(&app, TILE_URI, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(reopened.status(), StatusCode::OK);
    let etag = header(&reopened, ETAG).expect("tile ETag").to_string();
    assert!(
        !body_bytes(reopened).await.is_empty(),
        "an enabled, approved PZK layer renders again"
    );

    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, etag.parse().expect("valid ETag"));
    let not_modified = get(&app, TILE_URI, &jar, IP_ETAG, headers).await;
    assert_eq!(not_modified.status(), StatusCode::NOT_MODIFIED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_node_tile_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, TILE_URI, &jar, IP_AUTH, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_node_tile_honors_optouts(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_OPTOUT,
        "amateur-tile-optout-admin",
        "amateur tile optout password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    sqlx::query(
        "INSERT INTO amateur_optouts (network_id, external_id, reason)
         VALUES ('PZK', '1906', 'test removal')",
    )
    .execute(&state.db)
    .await
    .expect("opt-out");

    let response = get(&app, TILE_URI, &jar, IP_OPTOUT, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    assert!(
        !body_contains(&bytes, "SR1ASR"),
        "an opted-out node must not render"
    );

    let layers = mvt_layers(&bytes);
    let layer = layers
        .iter()
        .find(|layer| layer.name == "amateur_nodes")
        .expect("amateur_nodes layer");
    assert_eq!(
        layer.features.len() as i64,
        fixtures.pzk_geolocated_nodes - 1
    );
}

/// Minimal MVT protobuf reader used to assert the layer name, feature count,
/// exact property set, and decoded property values.
struct MvtLayer {
    name: String,
    keys: Vec<String>,
    values: Vec<MvtValue>,
    features: Vec<Vec<u32>>,
}

#[derive(Debug, Clone, PartialEq)]
enum MvtValue {
    String(String),
    Float(f32),
    Double(f64),
    Int(i64),
    UInt(u64),
    SInt(i64),
    Bool(bool),
}

impl MvtValue {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) | Self::SInt(value) => Some(*value),
            Self::UInt(value) => i64::try_from(*value).ok(),
            Self::Double(value) if value.fract() == 0.0 => Some(*value as i64),
            _ => None,
        }
    }
}

impl MvtLayer {
    fn properties<'a>(&'a self, tags: &[u32]) -> Vec<(&'a str, &'a MvtValue)> {
        tags.as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| {
                let key = self.keys.get(pair[0] as usize)?;
                let value = self.values.get(pair[1] as usize)?;
                Some((key.as_str(), value))
            })
            .collect()
    }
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
    let mut values = Vec::new();
    let mut features = Vec::new();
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
                features.push(parse_mvt_feature_tags(feature));
            }
            (3, 2) => {
                keys.push(
                    String::from_utf8_lossy(
                        read_length_delimited(bytes, &mut position).expect("layer key"),
                    )
                    .into_owned(),
                );
            }
            (4, 2) => {
                let value = read_length_delimited(bytes, &mut position).expect("layer value");
                values.push(parse_mvt_value(value));
            }
            _ => skip_field(bytes, &mut position, wire),
        }
    }

    MvtLayer {
        name,
        keys,
        values,
        features,
    }
}

fn parse_mvt_value(bytes: &[u8]) -> MvtValue {
    let mut value = MvtValue::String(String::new());
    let mut position = 0;

    while position < bytes.len() {
        let header = read_varint(bytes, &mut position).expect("value field header");
        let field = header >> 3;
        let wire = header & 7;
        match (field, wire) {
            (1, 2) => {
                value = MvtValue::String(
                    String::from_utf8_lossy(
                        read_length_delimited(bytes, &mut position).expect("string value"),
                    )
                    .into_owned(),
                );
            }
            (2, 5) => {
                value = MvtValue::Float(f32::from_le_bytes(
                    read_fixed32(bytes, &mut position).expect("float value"),
                ));
            }
            (3, 1) => {
                value = MvtValue::Double(f64::from_le_bytes(
                    read_fixed64(bytes, &mut position).expect("double value"),
                ));
            }
            (4, 0) => {
                value = MvtValue::Int(read_varint(bytes, &mut position).expect("int value") as i64);
            }
            (5, 0) => {
                value = MvtValue::UInt(read_varint(bytes, &mut position).expect("uint value"));
            }
            (6, 0) => {
                let raw = read_varint(bytes, &mut position).expect("sint value");
                value = MvtValue::SInt(((raw >> 1) as i64) ^ -((raw & 1) as i64));
            }
            (7, 0) => {
                value = MvtValue::Bool(read_varint(bytes, &mut position).expect("bool value") != 0);
            }
            _ => skip_field(bytes, &mut position, wire),
        }
    }

    value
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

fn read_fixed32(bytes: &[u8], position: &mut usize) -> Option<[u8; 4]> {
    let end = position.checked_add(4)?;
    let slice = bytes.get(*position..end)?;
    *position = end;
    slice.try_into().ok()
}

fn read_fixed64(bytes: &[u8], position: &mut usize) -> Option<[u8; 8]> {
    let end = position.checked_add(8)?;
    let slice = bytes.get(*position..end)?;
    *position = end;
    slice.try_into().ok()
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
