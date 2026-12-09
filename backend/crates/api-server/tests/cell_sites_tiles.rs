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
use common::mvt::{MvtLayer, MvtValue, mvt_layers};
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
