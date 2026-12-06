//! Phase C12a maritime MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test maritime_tiles -- --ignored`
//!
//! The six maritime layers are current-only, source-gated, and isolated by
//! source: SIPAM feeds the zone/port/feature layers, EMODNET_HA feeds the
//! human-activities layer. Bathymetry carries `elevation_m`; habitats carry
//! `eunis2019_code`/`eunis_level2`. No live network is used.

mod common;

use axum::Router;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use sqlx::PgPool;

use api_server::app;

use common::maritime::{self, FOREIGN_SENTINEL, NC_SA_SENTINEL, RAW_SENTINEL};
use common::{CookieJar, body_bytes, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.239";
const IP_RENDER: &str = "198.51.100.240";
const IP_ISOLATION: &str = "198.51.100.241";
const IP_PROPERTIES: &str = "198.51.100.242";
const IP_GATES: &str = "198.51.100.243";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

fn tile_uri(layer: &str) -> String {
    format!("/api/v1/map/tiles/{layer}/0/0/0.mvt")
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

fn assert_no_sentinels(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    for sentinel in [NC_SA_SENTINEL, RAW_SENTINEL, FOREIGN_SENTINEL] {
        assert!(
            !text.contains(sentinel),
            "sentinel {sentinel} must never reach a tile"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_tiles_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for layer in [
        "maritime_zones",
        "maritime_ports",
        "maritime_features",
        "bathymetry",
        "seabed_habitats",
        "human_activities",
    ] {
        let response = get(&app, &tile_uri(layer), &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{layer}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_zone_and_port_tiles_render_sipam_with_provenance(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "maritime-tile-admin",
        "maritime tile password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let zones_response = get(&app, &tile_uri("maritime_zones"), &jar, IP_RENDER).await;
    assert_eq!(zones_response.status(), StatusCode::OK);
    assert_eq!(
        zones_response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(MVT_CONTENT_TYPE)
    );
    let zones_bytes = body_bytes(zones_response).await;
    assert_no_sentinels(&zones_bytes);
    let zones = mvt_layers(&zones_bytes);
    let zones_layer = layer(&zones, "maritime_zones");
    assert_eq!(
        zones_layer.features.len() as i64,
        fixtures.zone_rows,
        "all four SIPAM zones render"
    );

    let (eez_tags, eez) = feature_with(zones_layer, "feature_type", "EEZ");
    assert_eq!(
        value(&eez, "name").and_then(MvtValue::as_str),
        Some("Polska Wyłączna Strefa Ekonomiczna")
    );
    assert_eq!(
        value(&eez, "area_calculated").and_then(MvtValue::as_str),
        Some("12345.6")
    );
    assert_eq!(
        value(&eez, "source").and_then(MvtValue::as_str),
        Some("SIPAM")
    );
    assert_eq!(
        value(&eez, "license").and_then(MvtValue::as_str),
        Some("CC BY 3.0 PL")
    );
    assert!(
        value(&eez, "attribution")
            .and_then(MvtValue::as_str)
            .is_some_and(|attribution| attribution.contains("SIPAM"))
    );
    assert_property_keys(
        zones_layer,
        eez_tags,
        &[
            "id",
            "name",
            "feature_type",
            "source",
            "license",
            "attribution",
            "area_calculated",
        ],
    );

    let ports_response = get(&app, &tile_uri("maritime_ports"), &jar, IP_RENDER).await;
    assert_eq!(ports_response.status(), StatusCode::OK);
    let ports_bytes = body_bytes(ports_response).await;
    assert_no_sentinels(&ports_bytes);
    let ports = mvt_layers(&ports_bytes);
    let ports_layer = layer(&ports, "maritime_ports");
    assert_eq!(ports_layer.features.len() as i64, fixtures.port_rows);

    let (port_tags, port) = feature_with(ports_layer, "feature_type", "PORT");
    assert_eq!(
        value(&port, "name").and_then(MvtValue::as_str),
        Some("Port Morski w Gdańsku")
    );
    assert_eq!(
        value(&port, "name_short").and_then(MvtValue::as_str),
        Some("Port Gdańsk")
    );
    assert_eq!(
        value(&port, "port_type_code").and_then(MvtValue::as_str),
        Some("P")
    );
    assert_eq!(
        value(&port, "area_official").and_then(MvtValue::as_str),
        Some("1.2")
    );
    assert_eq!(
        value(&port, "area_calculated").and_then(MvtValue::as_str),
        Some("1.1")
    );
    assert_eq!(
        value(&port, "source").and_then(MvtValue::as_str),
        Some("SIPAM")
    );
    assert_property_keys(
        ports_layer,
        port_tags,
        &[
            "id",
            "name",
            "name_short",
            "feature_type",
            "status",
            "port_type_code",
            "area_official",
            "area_calculated",
            "source",
            "license",
            "attribution",
        ],
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_feature_tile_is_isolated_from_human_activities(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ISOLATION,
        "maritime-isolation-admin",
        "maritime isolation password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let features_response = get(&app, &tile_uri("maritime_features"), &jar, IP_ISOLATION).await;
    assert_eq!(features_response.status(), StatusCode::OK);
    let features_bytes = body_bytes(features_response).await;
    assert_no_sentinels(&features_bytes);
    let features = mvt_layers(&features_bytes);
    let features_layer = layer(&features, "maritime_features");
    assert_eq!(
        features_layer.features.len() as i64,
        fixtures.feature_rows,
        "the SIPAM layer excludes retired, EFIS/GFW, and EMODNET_HA rows"
    );
    let (wreck_tags, wreck) = feature_with(features_layer, "feature_type", "WRECK");
    assert_eq!(
        value(&wreck, "name").and_then(MvtValue::as_str),
        Some("BROK")
    );
    assert_eq!(
        value(&wreck, "min_wreck_depth").and_then(MvtValue::as_str),
        Some("14.2")
    );
    assert_eq!(
        value(&wreck, "depth_m").and_then(MvtValue::as_str),
        Some("12.5")
    );
    assert_eq!(
        value(&wreck, "length_m").and_then(MvtValue::as_str),
        Some("45")
    );
    assert_eq!(
        value(&wreck, "width_m").and_then(MvtValue::as_str),
        Some("12")
    );
    assert_eq!(
        value(&wreck, "height_m").and_then(MvtValue::as_str),
        Some("8")
    );
    assert_eq!(
        value(&wreck, "area_official").and_then(MvtValue::as_str),
        Some("900")
    );
    assert_eq!(
        value(&wreck, "area_calculated").and_then(MvtValue::as_str),
        Some("880.5")
    );
    assert_property_keys(
        features_layer,
        wreck_tags,
        &[
            "id",
            "name",
            "name_short",
            "feature_type",
            "min_wreck_depth",
            "depth_m",
            "length_m",
            "width_m",
            "height_m",
            "area_official",
            "area_calculated",
            "area_sqkm",
            "source",
            "license",
            "attribution",
        ],
    );

    let (wind_tags, sipam_wind) = feature_with(features_layer, "feature_type", "WIND_FARM");
    assert_eq!(
        value(&sipam_wind, "name").and_then(MvtValue::as_str),
        Some("Morska Farma Wiatrowa")
    );
    assert_eq!(
        value(&sipam_wind, "name_short").and_then(MvtValue::as_str),
        Some("MFW")
    );
    assert_eq!(
        value(&sipam_wind, "target_mw").and_then(MvtValue::as_str),
        Some("900")
    );
    assert_eq!(
        value(&sipam_wind, "power_mw").and_then(MvtValue::as_str),
        Some("900")
    );
    assert_eq!(
        value(&sipam_wind, "n_turbines").and_then(MvtValue::as_str),
        Some("60")
    );
    assert_eq!(
        value(&sipam_wind, "area_sqkm").and_then(MvtValue::as_str),
        Some("12.5")
    );
    assert_property_keys(
        features_layer,
        wind_tags,
        &[
            "id",
            "name",
            "name_short",
            "feature_type",
            "status",
            "target_mw",
            "power_mw",
            "n_turbines",
            "area_sqkm",
            "source",
            "license",
            "attribution",
        ],
    );
    let features_text = String::from_utf8_lossy(&features_bytes);
    assert!(!features_text.contains("Baltic Power"));
    assert!(!features_text.contains("PZP_43"));

    let activities_response = get(&app, &tile_uri("human_activities"), &jar, IP_ISOLATION).await;
    assert_eq!(activities_response.status(), StatusCode::OK);
    let activities_bytes = body_bytes(activities_response).await;
    assert_no_sentinels(&activities_bytes);
    let activities = mvt_layers(&activities_bytes);
    let activities_layer = layer(&activities, "human_activities");
    assert_eq!(
        activities_layer.features.len() as i64,
        fixtures.activity_rows,
        "the EMODNET_HA layer excludes SIPAM rows"
    );
    let (_, wind) = feature_with(activities_layer, "feature_type", "WIND_FARM_POINT");
    assert_eq!(
        value(&wind, "name").and_then(MvtValue::as_str),
        Some("Baltic Power")
    );
    assert_eq!(
        value(&wind, "source").and_then(MvtValue::as_str),
        Some("EMODNET_HA")
    );
    let activities_text = String::from_utf8_lossy(&activities_bytes);
    assert!(!activities_text.contains("BROK"));
    assert!(!activities_text.contains("Morska Farma Wiatrowa"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bathymetry_and_habitat_tiles_expose_expected_properties(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PROPERTIES,
        "maritime-properties-admin",
        "maritime properties password",
    )
    .await;
    let fixtures = maritime::seed(&state.db).await;

    let bathy_response = get(&app, &tile_uri("bathymetry"), &jar, IP_PROPERTIES).await;
    assert_eq!(bathy_response.status(), StatusCode::OK);
    let bathy_bytes = body_bytes(bathy_response).await;
    let bathy = mvt_layers(&bathy_bytes);
    let bathy_layer = layer(&bathy, "bathymetry");
    assert_eq!(bathy_layer.features.len() as i64, fixtures.contour_rows);

    let mut elevations: Vec<i64> = bathy_layer
        .features
        .iter()
        .map(|tags| {
            let properties = properties(bathy_layer, tags);
            value(&properties, "elevation_m")
                .and_then(MvtValue::as_i64)
                .expect("elevation_m property")
        })
        .collect();
    elevations.sort_unstable();
    assert_eq!(elevations, vec![-20, -10, 50]);

    let (_, deep) = bathy_layer
        .features
        .iter()
        .find_map(|tags| {
            let properties = properties(bathy_layer, tags);
            (value(&properties, "elevation_m").and_then(MvtValue::as_i64) == Some(-20))
                .then_some((tags.as_slice(), properties))
        })
        .expect("deep contour");
    assert_eq!(
        value(&deep, "source").and_then(MvtValue::as_str),
        Some("EMODNET_BATHY")
    );
    assert_eq!(
        value(&deep, "external_id").and_then(MvtValue::as_str),
        Some("DTM_2024:contours.19107")
    );

    let habitats_response = get(&app, &tile_uri("seabed_habitats"), &jar, IP_PROPERTIES).await;
    assert_eq!(habitats_response.status(), StatusCode::OK);
    let habitats_bytes = body_bytes(habitats_response).await;
    let habitats = mvt_layers(&habitats_bytes);
    let habitats_layer = layer(&habitats, "seabed_habitats");
    assert_eq!(habitats_layer.features.len() as i64, fixtures.habitat_rows);

    let (mb33_tags, mb33) = feature_with(habitats_layer, "eunis2019_code", "MB33");
    assert_eq!(
        value(&mb33, "eunis_level2").and_then(MvtValue::as_str),
        Some("MB3: Infralittoral coarse sediment")
    );
    assert_eq!(
        value(&mb33, "energy_class").and_then(MvtValue::as_str),
        Some("Moderate")
    );
    assert_eq!(
        value(&mb33, "salinity").and_then(MvtValue::as_str),
        Some("Euhaline")
    );
    assert_eq!(
        value(&mb33, "oxygen").and_then(MvtValue::as_str),
        Some("Well oxygenated")
    );
    assert_eq!(
        value(&mb33, "msfd_bbht").and_then(MvtValue::as_str),
        Some("MB6")
    );
    assert_eq!(
        value(&mb33, "source").and_then(MvtValue::as_str),
        Some("EMODNET_HABITATS")
    );
    assert_eq!(
        value(&mb33, "confidence").and_then(MvtValue::as_str),
        Some("MEDIUM")
    );
    assert_property_keys(
        habitats_layer,
        mb33_tags,
        &[
            "id",
            "external_id",
            "eunis2019_code",
            "eunis_level2",
            "substrate",
            "biozone",
            "energy_class",
            "salinity",
            "oxygen",
            "msfd_bbht",
            "source",
            "license",
            "attribution",
            "confidence",
        ],
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maritime_tiles_are_current_only_and_source_gated(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATES,
        "maritime-tile-gate-admin",
        "maritime tile gate password",
    )
    .await;
    maritime::seed(&state.db).await;

    for layer_name in [
        "maritime_zones",
        "maritime_ports",
        "maritime_features",
        "bathymetry",
        "seabed_habitats",
        "human_activities",
    ] {
        let as_of = get(
            &app,
            &format!("/api/v1/map/tiles/{layer_name}/0/0/0.mvt?as_of=2026-01-01"),
            &jar,
            IP_GATES,
        )
        .await;
        assert_eq!(
            as_of.status(),
            StatusCode::BAD_REQUEST,
            "{layer_name} is current-only"
        );

        let category = get(
            &app,
            &format!("/api/v1/map/tiles/{layer_name}/0/0/0.mvt?category=HOTSPOT"),
            &jar,
            IP_GATES,
        )
        .await;
        assert_eq!(
            category.status(),
            StatusCode::BAD_REQUEST,
            "{layer_name} has no category dimension"
        );

        let source = get(
            &app,
            &format!("/api/v1/map/tiles/{layer_name}/0/0/0.mvt?source=SIPAM"),
            &jar,
            IP_GATES,
        )
        .await;
        assert_eq!(
            source.status(),
            StatusCode::BAD_REQUEST,
            "{layer_name} is source-specific and rejects a source filter"
        );
    }

    maritime::set_source_gate(&state.db, "SIPAM", false, "approved").await;
    for layer_name in ["maritime_zones", "maritime_ports", "maritime_features"] {
        let response = get(&app, &tile_uri(layer_name), &jar, IP_GATES).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            body_bytes(response).await.is_empty(),
            "{layer_name} renders nothing while SIPAM is disabled"
        );
    }

    maritime::set_source_gate(&state.db, "EMODNET_BATHY", true, "pending").await;
    let bathy = get(&app, &tile_uri("bathymetry"), &jar, IP_GATES).await;
    assert_eq!(bathy.status(), StatusCode::OK);
    assert!(
        body_bytes(bathy).await.is_empty(),
        "a pending bathymetry licence renders nothing"
    );

    maritime::set_source_gate(&state.db, "EMODNET_HABITATS", false, "approved").await;
    let habitats = get(&app, &tile_uri("seabed_habitats"), &jar, IP_GATES).await;
    assert_eq!(habitats.status(), StatusCode::OK);
    assert!(
        body_bytes(habitats).await.is_empty(),
        "a disabled habitats source renders nothing"
    );

    maritime::set_source_gate(&state.db, "EMODNET_HA", true, "pending").await;
    let activities = get(&app, &tile_uri("human_activities"), &jar, IP_GATES).await;
    assert_eq!(activities.status(), StatusCode::OK);
    assert!(
        body_bytes(activities).await.is_empty(),
        "a pending human-activities licence renders nothing"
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
