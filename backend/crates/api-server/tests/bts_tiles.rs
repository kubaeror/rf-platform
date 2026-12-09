//! Phase C14b canonical BTS MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test bts_tiles -- --ignored`
//!
//! The `bts_sites` layer is current-only, gated on `BTS_MATCH` enabled and
//! licence-approved, and hides OpenCelliD-only sites at zooms below 10. Tiles
//! carry exactly `site_key`, `operator_key`, `match_state`, `confidence`,
//! `has_uke`, `has_opencellid`, `network_types`, and `status`; licence text
//! comes from the detail endpoint, not the tile. Rows without a location never
//! render and no test contacts `opencellid.org`.

mod common;

use axum::Router;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use sqlx::PgPool;

use api_server::app;

use common::bts::{self, LOW_TILE_X, LOW_TILE_Y, LOW_TILE_Z, RAW_SENTINEL, TILE_X, TILE_Y, TILE_Z};
use common::{CookieJar, body_bytes, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.247";
const IP_RENDER: &str = "198.51.100.248";
const IP_GATE: &str = "198.51.100.249";
const IP_LOW: &str = "198.51.100.250";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

fn tile_uri(z: u32, x: u32, y: u32) -> String {
    format!("/api/v1/map/tiles/bts_sites/{z}/{x}/{y}.mvt")
}

fn render_uri() -> String {
    tile_uri(TILE_Z, TILE_X, TILE_Y)
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

fn layer<'a>(layers: &'a [MvtLayer], name: &str) -> &'a MvtLayer {
    layers
        .iter()
        .find(|layer| layer.name == name)
        .unwrap_or_else(|| panic!("missing {name} layer"))
}

fn properties<'a>(layer: &'a MvtLayer, tags: &[u32]) -> Vec<(&'a str, &'a MvtValue)> {
    layer.properties(tags)
}

fn value<'a>(properties: &'a [(&'a str, &'a MvtValue)], key: &str) -> Option<&'a MvtValue> {
    properties
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map(|(_, value)| *value)
}

fn assert_property_keys(layer: &MvtLayer, tags: &[u32], expected: &[&str]) {
    let mut keys: Vec<&str> = properties(layer, tags)
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    keys.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(keys, expected, "exact MVT property set");
}

fn feature_with<'a>(
    layer: &'a MvtLayer,
    key: &str,
    expected: &str,
) -> (&'a [u32], Vec<(&'a str, &'a MvtValue)>) {
    layer
        .features
        .iter()
        .find_map(|tags| {
            let properties = properties(layer, tags);
            (value(&properties, key).and_then(MvtValue::as_str) == Some(expected))
                .then_some((tags.as_slice(), properties))
        })
        .unwrap_or_else(|| panic!("missing feature with {key}={expected}"))
}

fn feature_keys(layer: &MvtLayer) -> Vec<String> {
    layer
        .features
        .iter()
        .filter_map(|tags| {
            value(&properties(layer, tags), "site_key")
                .and_then(MvtValue::as_str)
                .map(str::to_string)
        })
        .collect()
}

fn assert_no_sentinel(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    assert!(
        !text.contains(RAW_SENTINEL),
        "raw sentinel must never reach a tile"
    );
}

const BTS_PROPERTIES: [&str; 8] = [
    "site_key",
    "operator_key",
    "match_state",
    "confidence",
    "has_uke",
    "has_opencellid",
    "network_types",
    "status",
];

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_tile_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, &render_uri(), &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_tile_properties_are_exact(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "bts-tile-admin",
        "bts tile password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let response = get(&app, &render_uri(), &jar, IP_RENDER).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(MVT_CONTENT_TYPE)
    );
    let bytes = body_bytes(response).await;
    assert_no_sentinel(&bytes);

    let layers = mvt_layers(&bytes);
    assert_eq!(layers.len(), 1, "one bts_sites layer");
    let sites = layer(&layers, "bts_sites");
    assert_eq!(
        sites.features.len(),
        3,
        "two UKE sites and one cell-only site render at z=10"
    );

    let (orange_tags, orange) = feature_with(sites, "site_key", &fixtures.orange_key);
    assert_eq!(
        value(&orange, "operator_key").and_then(MvtValue::as_str),
        Some("orange")
    );
    assert_eq!(
        value(&orange, "match_state").and_then(MvtValue::as_str),
        Some("MATCHED")
    );
    assert_eq!(
        value(&orange, "confidence").and_then(MvtValue::as_i64),
        Some(99)
    );
    assert_eq!(
        value(&orange, "has_uke").and_then(MvtValue::as_bool),
        Some(true)
    );
    assert_eq!(
        value(&orange, "has_opencellid").and_then(MvtValue::as_bool),
        Some(true)
    );
    assert_eq!(
        value(&orange, "network_types").and_then(MvtValue::as_str),
        Some("LTE,NR")
    );
    assert_eq!(
        value(&orange, "status").and_then(MvtValue::as_str),
        Some("ACTIVE")
    );
    assert_property_keys(sites, orange_tags, &BTS_PROPERTIES);
    assert!(
        !sites.keys.iter().any(|key| key == "raw"),
        "raw is never a tile property"
    );
    assert!(
        !sites
            .keys
            .iter()
            .any(|key| key == "license" || key == "attribution"),
        "licence/attribution stay out of the tile"
    );

    let (plus_tags, plus) = feature_with(sites, "site_key", &fixtures.plus_key);
    assert_eq!(
        value(&plus, "match_state").and_then(MvtValue::as_str),
        Some("UKE_ONLY")
    );
    assert_eq!(
        value(&plus, "has_opencellid").and_then(MvtValue::as_bool),
        Some(false)
    );
    assert_property_keys(sites, plus_tags, &BTS_PROPERTIES);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_tile_is_empty_when_gated_or_without_location(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "bts-tile-gate-admin",
        "bts tile gate password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let response = get(&app, &render_uri(), &jar, IP_GATE).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    let layers = mvt_layers(&bytes);
    let sites = layer(&layers, "bts_sites");
    assert!(
        !feature_keys(sites).contains(&fixtures.no_location_key),
        "a row without a location never renders"
    );

    for (enabled, status) in [(false, "approved"), (true, "pending")] {
        bts::set_bts_gate(&state.db, enabled, status).await;
        let gated = get(&app, &render_uri(), &jar, IP_GATE).await;
        assert_eq!(gated.status(), StatusCode::OK);
        assert!(
            body_bytes(gated).await.is_empty(),
            "enabled={enabled} status={status} must render no BTS sites"
        );
    }

    bts::set_bts_gate(&state.db, true, "approved").await;
    let restored = get(&app, &render_uri(), &jar, IP_GATE).await;
    let restored_bytes = body_bytes(restored).await;
    let restored_layers = mvt_layers(&restored_bytes);
    assert_eq!(layer(&restored_layers, "bts_sites").features.len(), 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_tile_drops_opencellid_only_and_matched_cell_licence_when_opencellid_is_disabled(
    pool: PgPool,
) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "bts-tile-cell-gate-admin",
        "bts tile cell gate password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    bts::set_opencellid_gate(&state.db, false, "approved").await;
    let response = get(&app, &render_uri(), &jar, IP_GATE).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    assert_no_sentinel(&bytes);
    let layers = mvt_layers(&bytes);
    let sites = layer(&layers, "bts_sites");

    let mut keys = feature_keys(sites);
    keys.sort();
    let mut expected = vec![fixtures.orange_key.clone(), fixtures.plus_key.clone()];
    expected.sort();
    assert_eq!(keys, expected, "cell-only sites disappear when gated");

    let (orange_tags, orange) = feature_with(sites, "site_key", &fixtures.orange_key);
    assert_eq!(
        value(&orange, "match_state").and_then(MvtValue::as_str),
        Some("UKE_ONLY")
    );
    assert_eq!(
        value(&orange, "has_opencellid").and_then(MvtValue::as_bool),
        Some(false)
    );
    assert_eq!(
        value(&orange, "network_types").and_then(MvtValue::as_str),
        Some("LTE,NR")
    );
    assert_property_keys(sites, orange_tags, &BTS_PROPERTIES);
    assert!(
        !sites
            .keys
            .iter()
            .any(|key| key == "license" || key == "attribution"),
        "no cell licence leaks into the tile"
    );
    assert!(
        !feature_keys(sites).contains(&fixtures.cell_only_key),
        "the OpenCelliD-only site is hidden"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_tile_hides_opencellid_only_sites_below_zoom_10(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LOW,
        "bts-tile-low-admin",
        "bts tile low password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let response = get(
        &app,
        &tile_uri(LOW_TILE_Z, LOW_TILE_X, LOW_TILE_Y),
        &jar,
        IP_LOW,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    let layers = mvt_layers(&bytes);
    let sites = layer(&layers, "bts_sites");
    let keys = feature_keys(sites);
    assert!(keys.contains(&fixtures.orange_key));
    assert!(keys.contains(&fixtures.plus_key));
    assert!(
        !keys.contains(&fixtures.cell_only_key),
        "cell-only sites are not rendered below z=10"
    );
}

/// Minimal MVT protobuf reader used to assert layer names, feature counts,
/// property sets, and decoded values.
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

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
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
