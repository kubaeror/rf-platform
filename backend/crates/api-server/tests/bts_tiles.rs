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

use common::bts::{
    self, AMBIGUOUS_LOW_TILE_X, AMBIGUOUS_LOW_TILE_Y, AMBIGUOUS_LOW_TILE_Z, AMBIGUOUS_TILE_X,
    AMBIGUOUS_TILE_Y, AMBIGUOUS_TILE_Z, LOW_TILE_X, LOW_TILE_Y, LOW_TILE_Z, RAW_SENTINEL, TILE_X,
    TILE_Y, TILE_Z,
};
use common::mvt::{MvtLayer, MvtValue, mvt_layers};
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

    let (cell_tags, cell_only) = feature_with(sites, "site_key", &fixtures.cell_only_key);
    assert_eq!(
        value(&cell_only, "match_state").and_then(MvtValue::as_str),
        Some("OPENCELLID_ONLY")
    );
    assert_eq!(
        value(&cell_only, "confidence").and_then(MvtValue::as_i64),
        Some(0)
    );
    assert_eq!(
        value(&cell_only, "network_types").and_then(MvtValue::as_str),
        Some("LTE"),
        "the tile aggregates the visible cell radio"
    );
    assert_property_keys(sites, cell_tags, &BTS_PROPERTIES);

    // The mixed-status fixtures at (16.0, 50.0) are far outside this
    // central-Poland tile: the early bounds prefilter must drop them before
    // members are grouped, and the final exact filter must not let them back.
    for far_key in [
        &fixtures.fallback_key,
        &fixtures.active_wins_key,
        &fixtures.expired_wins_key,
        &fixtures.dead_key,
    ] {
        assert!(
            !feature_keys(sites).contains(far_key),
            "far-away site {far_key} must not render in this tile"
        );
    }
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
        value(&orange, "confidence").and_then(MvtValue::as_i64),
        Some(100),
        "a gated cell must not leak the stored matched confidence"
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
async fn bts_tile_is_limited_to_5000_features(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LOW,
        "bts-tile-cap-admin",
        "bts tile cap password",
    )
    .await;
    bts::seed(&state.db).await;
    bts::seed_cap_sites(&state.db, 5005).await;
    bts::run_matcher(&state.db).await;

    let response = get(&app, &render_uri(), &jar, IP_LOW).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    assert_no_sentinel(&bytes);
    let layers = mvt_layers(&bytes);
    let sites = layer(&layers, "bts_sites");
    assert_eq!(
        sites.features.len(),
        5000,
        "tile output is capped at 5000 features"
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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_tile_includes_ambiguous_cluster_only_at_zoom_10(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LOW,
        "bts-tile-ambiguous-admin",
        "bts tile ambiguous password",
    )
    .await;
    let fixtures = bts::seed(&state.db).await;

    let response = get(
        &app,
        &tile_uri(AMBIGUOUS_TILE_Z, AMBIGUOUS_TILE_X, AMBIGUOUS_TILE_Y),
        &jar,
        IP_LOW,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    let layers = mvt_layers(&bytes);
    let sites = layer(&layers, "bts_sites");
    let (tags, ambiguous) = feature_with(sites, "site_key", &fixtures.ambiguous_key);
    assert_eq!(
        value(&ambiguous, "match_state").and_then(MvtValue::as_str),
        Some("AMBIGUOUS")
    );
    assert_eq!(
        value(&ambiguous, "status").and_then(MvtValue::as_str),
        Some("OBSERVED")
    );
    assert_eq!(
        value(&ambiguous, "has_uke").and_then(MvtValue::as_bool),
        Some(false)
    );
    assert_eq!(
        value(&ambiguous, "has_opencellid").and_then(MvtValue::as_bool),
        Some(true)
    );
    assert_property_keys(sites, tags, &BTS_PROPERTIES);

    let low = get(
        &app,
        &tile_uri(
            AMBIGUOUS_LOW_TILE_Z,
            AMBIGUOUS_LOW_TILE_X,
            AMBIGUOUS_LOW_TILE_Y,
        ),
        &jar,
        IP_LOW,
    )
    .await;
    assert_eq!(low.status(), StatusCode::OK);
    let low_bytes = body_bytes(low).await;
    let low_layers = mvt_layers(&low_bytes);
    let low_sites = layer(&low_layers, "bts_sites");
    assert!(
        !feature_keys(low_sites).contains(&fixtures.ambiguous_key),
        "the ambiguous cell-only site is hidden below z=10"
    );
    assert_eq!(
        low_sites.features.len(),
        2,
        "the two UKE-only ambiguity candidates remain at z=9"
    );
}
