//! Phase C14a OpenCelliD MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test cell_sites_tiles -- --ignored`
//!
//! The `cell_sites` layer is current-only, source-gated on OPENCELLID being
//! enabled and licence-approved, and only renders at zoom 10 or deeper. Tiles
//! carry exactly `cell_id`, `external_id`, `radio`, `mcc`, `mnc`, `lac`,
//! `range_m`, and `samples`; `raw`, inactive rows, and rows without a location
//! never reach a tile. No test contacts `opencellid.org`.

mod common;

use axum::Router;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use sqlx::PgPool;

use api_server::app;

use common::cell_sites::{
    self, GSM_EXTERNAL_ID, LTE_EXTERNAL_ID, RAW_SENTINEL, TILE_X, TILE_Y, TILE_Z,
};
use common::{CookieJar, body_bytes, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.227";
const IP_LOW: &str = "198.51.100.228";
const IP_RENDER: &str = "198.51.100.229";
const IP_GATES: &str = "198.51.100.230";
const IP_CAP: &str = "198.51.100.231";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

fn tile_uri(z: u32, x: u32, y: u32) -> String {
    format!("/api/v1/map/tiles/cell_sites/{z}/{x}/{y}.mvt")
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

fn assert_no_sentinel(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    assert!(
        !text.contains(RAW_SENTINEL),
        "raw sentinel must never reach a tile"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_site_tiles_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, &render_uri(), &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_site_tiles_are_empty_below_zoom_10(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LOW,
        "cell-low-admin",
        "cell low password",
    )
    .await;
    cell_sites::seed(&state.db).await;

    // z=9 is the deepest zoom below the gate; z=0 is the world view.
    for uri in [tile_uri(9, 285, 168), tile_uri(0, 0, 0)] {
        let response = get(&app, &uri, &jar, IP_LOW).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some(MVT_CONTENT_TYPE)
        );
        assert!(
            body_bytes(response).await.is_empty(),
            "{uri} must render an empty tile below z=10"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_site_tile_renders_mapped_rows_with_exact_properties(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "cell-tile-admin",
        "cell tile password",
    )
    .await;
    let fixtures = cell_sites::seed(&state.db).await;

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
    assert_eq!(layers.len(), 1, "one cell_sites layer");
    let cells = layer(&layers, "cell_sites");
    assert_eq!(
        cells.features.len() as i64,
        fixtures.mapped_rows,
        "active rows with a location inside the tile render"
    );

    let (lte_tags, lte) = feature_with(cells, "external_id", LTE_EXTERNAL_ID);
    assert_eq!(
        value(&lte, "cell_id").and_then(MvtValue::as_i64),
        Some(6789)
    );
    assert_eq!(value(&lte, "radio").and_then(MvtValue::as_str), Some("LTE"));
    assert_eq!(value(&lte, "mcc").and_then(MvtValue::as_i64), Some(260));
    assert_eq!(value(&lte, "mnc").and_then(MvtValue::as_i64), Some(1));
    assert_eq!(value(&lte, "lac").and_then(MvtValue::as_i64), Some(12345));
    assert_eq!(
        value(&lte, "range_m").and_then(MvtValue::as_i64),
        Some(1500)
    );
    assert_eq!(value(&lte, "samples").and_then(MvtValue::as_i64), Some(12));
    assert_property_keys(
        cells,
        lte_tags,
        &[
            "cell_id",
            "external_id",
            "radio",
            "mcc",
            "mnc",
            "lac",
            "range_m",
            "samples",
        ],
    );

    let (gsm_tags, gsm) = feature_with(cells, "external_id", GSM_EXTERNAL_ID);
    assert_eq!(
        value(&gsm, "cell_id").and_then(MvtValue::as_i64),
        Some(33001)
    );
    assert_eq!(value(&gsm, "radio").and_then(MvtValue::as_str), Some("GSM"));
    assert_eq!(value(&gsm, "mnc").and_then(MvtValue::as_i64), Some(2));
    assert_eq!(value(&gsm, "lac").and_then(MvtValue::as_i64), Some(22001));
    assert_property_keys(
        cells,
        gsm_tags,
        &[
            "cell_id",
            "external_id",
            "radio",
            "mcc",
            "mnc",
            "lac",
            "range_m",
            "samples",
        ],
    );

    // Optional upstream range/samples are omitted, not fabricated as zero.
    let umts_id = "UMTS:260:1:12346:7000:321";
    let (umts_tags, umts) = feature_with(cells, "external_id", umts_id);
    assert_eq!(
        value(&umts, "cell_id").and_then(MvtValue::as_i64),
        Some(7000)
    );
    assert_eq!(
        value(&umts, "radio").and_then(MvtValue::as_str),
        Some("UMTS")
    );
    assert!(value(&umts, "range_m").is_none());
    assert!(value(&umts, "samples").is_none());
    assert_property_keys(
        cells,
        umts_tags,
        &["cell_id", "external_id", "radio", "mcc", "mnc", "lac"],
    );

    // Rows without a location, inactive rows, and rows outside the tile never
    // render.
    for external in [
        "NR:260:3:30001:40001",
        "LTE:260:1:12347:7001:124",
        "LTE:260:1:12348:7002:125",
    ] {
        assert!(
            !cells.features.iter().any(|tags| {
                value(&properties(cells, tags), "external_id").and_then(MvtValue::as_str)
                    == Some(external)
            }),
            "{external} must not render"
        );
    }

    assert!(
        !cells.keys.iter().any(|key| key == "raw"),
        "raw is never a tile property"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_site_tiles_are_source_gated_and_reject_filters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATES,
        "cell-tile-gate-admin",
        "cell tile gate password",
    )
    .await;
    let fixtures = cell_sites::seed(&state.db).await;

    for query in ["as_of=2026-01-01", "category=HOTSPOT", "source=OPENCELLID"] {
        let response = get(&app, &format!("{}?{query}", render_uri()), &jar, IP_GATES).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }

    let rendered = get(&app, &render_uri(), &jar, IP_GATES).await;
    assert_eq!(rendered.status(), StatusCode::OK);
    let bytes = body_bytes(rendered).await;
    assert_eq!(
        layer(&mvt_layers(&bytes), "cell_sites").features.len() as i64,
        fixtures.mapped_rows
    );

    for (enabled, status) in [(false, "approved"), (true, "pending")] {
        cell_sites::set_source_gate(&state.db, enabled, status).await;
        let gated = get(&app, &render_uri(), &jar, IP_GATES).await;
        assert_eq!(gated.status(), StatusCode::OK);
        assert!(
            body_bytes(gated).await.is_empty(),
            "enabled={enabled} status={status} must render no cells"
        );
    }

    cell_sites::set_source_gate(&state.db, true, "approved").await;
    let restored = get(&app, &render_uri(), &jar, IP_GATES).await;
    assert_eq!(restored.status(), StatusCode::OK);
    let restored_bytes = body_bytes(restored).await;
    assert_eq!(
        layer(&mvt_layers(&restored_bytes), "cell_sites")
            .features
            .len() as i64,
        fixtures.mapped_rows
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_site_tile_is_limited_to_5000_features(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CAP,
        "cell-tile-cap-admin",
        "cell tile cap password",
    )
    .await;
    let fixtures = cell_sites::seed(&state.db).await;
    cell_sites::seed_cap_rows(&state.db, 5005).await;

    let response = get(&app, &render_uri(), &jar, IP_CAP).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    assert_no_sentinel(&bytes);
    let layers = mvt_layers(&bytes);
    let cells = layer(&layers, "cell_sites");
    assert_eq!(
        cells.features.len(),
        5000,
        "tile output is capped at 5000 features (mapped total {})",
        fixtures.mapped_rows + 5005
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
