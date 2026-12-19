//! Wave 5 Mapa 2.0 BTS cluster MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test bts_clusters_tiles -- --ignored`
//!
//! The `bts_clusters` layer is current-only, gated on `BTS_MATCH` enabled and
//! licence-approved, and only renders at zooms 5–9. Tiles aggregate
//! `bts_sites` points into zoom-dependent degree cells, carry only `count`,
//! are capped at 3,000 clusters and never expose raw or operator fields.

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use sqlx::PgPool;

use api_server::app;

use common::bts::{
    self, AMBIGUOUS_LAT, AMBIGUOUS_LON, LOW_TILE_X, LOW_TILE_Y, LOW_TILE_Z, PLUS_LAT, PLUS_LON,
    RAW_SENTINEL, TILE_X, TILE_Y, offset_point,
};
use common::mvt::{MvtLayer, MvtValue, mvt_layers};
use common::{CookieJar, body_bytes, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.251";
const IP_RENDER: &str = "198.51.100.252";
const IP_GATE: &str = "198.51.100.253";
const IP_VALIDATE: &str = "198.51.100.254";
const IP_CAP: &str = "198.51.100.255";
const IP_ZOOM: &str = "198.51.100.167";
const IP_ETAG: &str = "198.51.100.168";
const IP_ZOOMS: &str = "198.51.100.169";
const IP_CROSS_TILE: &str = "198.51.100.170";
const IP_CLUSTER_GATE: &str = "198.51.100.171";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const CURRENT_CACHE_CONTROL: &str = "private, max-age=60";

const SEMI_MAJOR_AXIS: f64 = 6_378_137.0;
const HALF_WORLD: f64 = std::f64::consts::PI * SEMI_MAJOR_AXIS;

fn tile_uri(z: u32, x: u32, y: u32) -> String {
    format!("/api/v1/map/tiles/bts_clusters/{z}/{x}/{y}.mvt")
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_with_headers(
    app: &Router,
    uri: &str,
    jar: &CookieJar,
    ip: &str,
    headers: HeaderMap,
) -> Response {
    let mut builder = request(Method::GET, uri, ip, jar, false, None);
    for (name, value) in headers {
        if let Some(name) = name {
            builder.headers_mut().insert(name, value);
        }
    }
    send(app, builder).await
}

fn header(response: &Response, name: axum::http::header::HeaderName) -> Option<&str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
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

fn assert_no_sentinel(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    assert!(
        !text.contains(RAW_SENTINEL),
        "raw sentinel must never reach a cluster tile"
    );
}

/// Standard slippy-map tile containing a lon/lat at zoom `z`.
fn tile_for(lon: f64, lat: f64, z: u32) -> (u32, u32) {
    let n = (1_u32 << z) as f64;
    let x = (((lon + 180.0) / 360.0) * n).floor() as u32;
    let lat_rad = lat.to_radians();
    let y = ((1.0 - ((lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / std::f64::consts::PI)) / 2.0 * n)
        .floor() as u32;
    (x, y)
}

fn mercator_x(lon: f64) -> f64 {
    lon / 180.0 * HALF_WORLD
}

fn mercator_y(lat: f64) -> f64 {
    let rad = lat.to_radians();
    (std::f64::consts::PI / 4.0 + rad / 2.0)
        .tan()
        .ln()
        .mul_add(SEMI_MAJOR_AXIS, 0.0)
}

/// Convert lon/lat to the 4096-extent MVT point coordinate used by
/// `ST_AsMVTGeom` for the given tile.
fn expected_tile_point(lon: f64, lat: f64, z: u32, x: u32, y: u32) -> (f64, f64) {
    let n = (1_u32 << z) as f64;
    let tile_size = 2.0 * HALF_WORLD / n;
    let min_x = -HALF_WORLD + x as f64 * tile_size;
    let north_y = HALF_WORLD - y as f64 * tile_size;
    let px = (mercator_x(lon) - min_x) / tile_size * 4096.0;
    let py = (north_y - mercator_y(lat)) / tile_size * 4096.0;
    (px, py)
}

fn assert_feature_point(
    layer: &MvtLayer,
    feature_index: usize,
    lon: f64,
    lat: f64,
    z: u32,
    x: u32,
    y: u32,
) {
    let geometry = layer
        .geometries
        .get(feature_index)
        .unwrap_or_else(|| panic!("missing geometry for feature {feature_index}"));
    let (actual_x, actual_y) = geometry
        .first()
        .copied()
        .unwrap_or_else(|| panic!("feature {feature_index} has no point"));
    let (expected_x, expected_y) = expected_tile_point(lon, lat, z, x, y);
    assert!(
        (actual_x as f64 - expected_x).abs() <= 2.5 && (actual_y as f64 - expected_y).abs() <= 2.5,
        "feature {feature_index} point ({actual_x},{actual_y}) should be near ({expected_x:.1},{expected_y:.1}) for ({lon},{lat})"
    );
}

fn cluster_by_count(layer: &MvtLayer, expected: i64) -> usize {
    layer
        .features
        .iter()
        .position(|tags| {
            let props = properties(layer, tags);
            value(&props, "count").and_then(MvtValue::as_i64) == Some(expected)
        })
        .unwrap_or_else(|| panic!("missing cluster with count={expected}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(
        &app,
        &tile_uri(LOW_TILE_Z, LOW_TILE_X, LOW_TILE_Y),
        &jar,
        IP_AUTH,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_is_empty_when_gated(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "bts-cluster-gate-admin",
        "bts cluster gate password",
    )
    .await;
    bts::seed(&state.db).await;

    let uri = tile_uri(LOW_TILE_Z, LOW_TILE_X, LOW_TILE_Y);
    let approved = get(&app, &uri, &jar, IP_GATE).await;
    assert_eq!(approved.status(), StatusCode::OK);
    let bytes = body_bytes(approved).await;
    assert!(
        !bytes.is_empty(),
        "approved seed must render a cluster tile"
    );
    assert_no_sentinel(&bytes);
    assert_eq!(layer(&mvt_layers(&bytes), "bts_clusters").features.len(), 2);

    for (enabled, status) in [(false, "approved"), (true, "pending")] {
        bts::set_bts_gate(&state.db, enabled, status).await;
        let gated = get(&app, &uri, &jar, IP_GATE).await;
        assert_eq!(gated.status(), StatusCode::OK);
        assert!(
            body_bytes(gated).await.is_empty(),
            "enabled={enabled} status={status} must render no BTS clusters"
        );
    }

    bts::set_bts_gate(&state.db, true, "approved").await;
    let restored = get(&app, &uri, &jar, IP_GATE).await;
    assert_eq!(restored.status(), StatusCode::OK);
    let restored_bytes = body_bytes(restored).await;
    assert_eq!(
        layer(&mvt_layers(&restored_bytes), "bts_clusters")
            .features
            .len(),
        2
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_rejects_as_of_category_and_source(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATE,
        "bts-cluster-validate-admin",
        "bts cluster validate password",
    )
    .await;
    bts::seed(&state.db).await;

    let base = "/api/v1/map/tiles/bts_clusters/9/285/168.mvt";
    for uri in [
        format!("{base}?as_of=2026-09-30"),
        format!("{base}?category=BTS"),
        format!("{base}?source=UKE"),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATE).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_is_empty_outside_zoom_5_to_9(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ZOOM,
        "bts-cluster-zoom-admin",
        "bts cluster zoom password",
    )
    .await;
    bts::seed(&state.db).await;

    for (z, x, y) in [
        (0, 0, 0),
        (
            4,
            tile_for(PLUS_LON, PLUS_LAT, 4).0,
            tile_for(PLUS_LON, PLUS_LAT, 4).1,
        ),
        (10, TILE_X, TILE_Y),
        (
            12,
            tile_for(PLUS_LON, PLUS_LAT, 12).0,
            tile_for(PLUS_LON, PLUS_LAT, 12).1,
        ),
    ] {
        let uri = tile_uri(z, x, y);
        let response = get(&app, &uri, &jar, IP_ZOOM).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            header(&response, CONTENT_TYPE),
            Some(MVT_CONTENT_TYPE),
            "{uri}"
        );
        assert!(
            body_bytes(response).await.is_empty(),
            "{uri} must render an empty tile outside zooms 5–9"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_aggregates_known_points_and_centroids(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "bts-cluster-render-admin",
        "bts cluster render password",
    )
    .await;
    bts::seed(&state.db).await;

    // z=9 grid is 0.01°: the Orange site at (21.0, 52.2) is alone in its
    // cell while Plus and the cell-only OpenCelliD site share the adjacent
    // 21.05° cell and aggregate to count 2 at their mean latitude.
    let uri = tile_uri(LOW_TILE_Z, LOW_TILE_X, LOW_TILE_Y);
    let response = get(&app, &uri, &jar, IP_RENDER).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
    let bytes = body_bytes(response).await;
    assert_no_sentinel(&bytes);

    let layers = mvt_layers(&bytes);
    assert_eq!(layers.len(), 1, "one bts_clusters layer");
    let clusters = layer(&layers, "bts_clusters");
    assert!(
        !clusters.keys.iter().any(|key| key == "raw"),
        "raw is never a cluster property"
    );
    assert_eq!(clusters.features.len(), 2, "two z9 clusters near Warsaw");

    for tags in &clusters.features {
        assert_property_keys(clusters, tags, &["count"]);
    }

    let single = cluster_by_count(clusters, 1);
    assert_feature_point(
        clusters, single, 21.0, 52.2, LOW_TILE_Z, LOW_TILE_X, LOW_TILE_Y,
    );

    let double = cluster_by_count(clusters, 2);
    let (_, cell_only_lat) = offset_point(PLUS_LON, PLUS_LAT, 0.0, 700.0);
    let centroid_lat = (PLUS_LAT + cell_only_lat) / 2.0;
    assert_feature_point(
        clusters,
        double,
        PLUS_LON,
        centroid_lat,
        LOW_TILE_Z,
        LOW_TILE_X,
        LOW_TILE_Y,
    );

    // At z=7 the 0.1° grid groups all three Warsaw sites into one count=3
    // cluster; the ambiguous fixtures at (18, 51) are outside this tile.
    let (z7_x, z7_y) = tile_for(PLUS_LON, PLUS_LAT, 7);
    let z7 = get(&app, &tile_uri(7, z7_x, z7_y), &jar, IP_RENDER).await;
    assert_eq!(z7.status(), StatusCode::OK);
    let z7_bytes = body_bytes(z7).await;
    let z7_layers = mvt_layers(&z7_bytes);
    let z7_clusters = layer(&z7_layers, "bts_clusters");
    assert_eq!(z7_clusters.features.len(), 1, "one z7 Warsaw cluster");
    let z7_count = cluster_by_count(z7_clusters, 3);
    let expected_lon = (21.0 + 21.05 + 21.05) / 3.0;
    let expected_lat = (52.2 + 52.25 + cell_only_lat) / 3.0;
    assert_feature_point(
        z7_clusters,
        z7_count,
        expected_lon,
        expected_lat,
        7,
        z7_x,
        z7_y,
    );

    // The ambiguity fixtures are far away and must never merge into Warsaw.
    let (amb_x, amb_y) = tile_for(AMBIGUOUS_LON, AMBIGUOUS_LAT, 9);
    let amb = get(&app, &tile_uri(9, amb_x, amb_y), &jar, IP_RENDER).await;
    assert_eq!(amb.status(), StatusCode::OK);
    let amb_bytes = body_bytes(amb).await;
    let amb_layers = mvt_layers(&amb_bytes);
    let amb_clusters = layer(&amb_layers, "bts_clusters");
    assert!(!amb_clusters.features.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_caps_at_3000_clusters_deterministically(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CAP,
        "bts-cluster-cap-admin",
        "bts cluster cap password",
    )
    .await;
    bts::set_bts_gate(&state.db, true, "approved").await;

    // 3,005 distinct 0.01° cells inside the z=9 equatorial tile at
    // x=256, y=255 (lon 0–0.703°, lat 0–0.703°); each gets one derived site
    // with a visible active OpenCelliD member so the tile must truncate to the
    // documented 3,000 cap.
    sqlx::query(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, location,
              fetched_at, active, license, attribution, raw)
         SELECT 'OPENCELLID', 'BTS-CAP-GRID:' || g, 'LTE', 260, 9, 900, g,
                ST_SetSRID(ST_MakePoint(
                    0.005 + ((g - 1) % 70) * 0.01,
                    0.005 + ((g - 1) / 70) * 0.01
                ), 4326)::geography,
                now(), true, 'CC BY-SA 4.0', 'OpenCelliD test', '{}'::jsonb
         FROM generate_series(1, 3005) AS g",
    )
    .execute(&state.db)
    .await
    .expect("cluster cap cells");

    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location, location_precision, match_state,
              confidence, refreshed_at)
         SELECT 'cell:' || c.id, 'cap', c.location,
                'ESTIMATED', 'OPENCELLID_ONLY', 0, now()
         FROM cell_sites c
         WHERE c.external_id LIKE 'BTS-CAP-GRID:%'",
    )
    .execute(&state.db)
    .await
    .expect("cluster cap sites");

    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, cell_site_id, confidence, match_method)
         SELECT 'cell:' || c.id, 'OPENCELLID', c.id, 0, 'test'
         FROM cell_sites c
         WHERE c.external_id LIKE 'BTS-CAP-GRID:%'",
    )
    .execute(&state.db)
    .await
    .expect("cluster cap members");

    let uri = tile_uri(9, 256, 255);
    let first = get(&app, &uri, &jar, IP_CAP).await;
    assert_eq!(first.status(), StatusCode::OK);
    let first_etag = header(&first, ETAG).expect("ETag").to_string();
    let first_bytes = body_bytes(first).await;
    let first_layers = mvt_layers(&first_bytes);
    let first_clusters = layer(&first_layers, "bts_clusters");
    assert_eq!(
        first_clusters.features.len(),
        3000,
        "cluster tile output is capped at 3000 features"
    );
    for tags in &first_clusters.features {
        let props = properties(first_clusters, tags);
        assert_property_keys(first_clusters, tags, &["count"]);
        assert_eq!(value(&props, "count").and_then(MvtValue::as_i64), Some(1));
    }

    let second = get(&app, &uri, &jar, IP_CAP).await;
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(
        header(&second, ETAG),
        Some(first_etag.as_str()),
        "cluster ordering must be deterministic"
    );
    let second_bytes = body_bytes(second).await;
    assert_eq!(first_bytes, second_bytes);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_has_deterministic_etag_and_current_cache(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ETAG,
        "bts-cluster-etag-admin",
        "bts cluster etag password",
    )
    .await;
    bts::seed(&state.db).await;

    let uri = tile_uri(LOW_TILE_Z, LOW_TILE_X, LOW_TILE_Y);
    let first = get(&app, &uri, &jar, IP_ETAG).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG)
        .expect("bts_clusters must carry an ETag")
        .to_string();
    assert_eq!(
        header(&first, CACHE_CONTROL),
        Some(CURRENT_CACHE_CONTROL),
        "current-only cluster tiles use the current-data cache policy"
    );
    let bytes = body_bytes(first).await;
    assert!(!bytes.is_empty());

    let second = get(&app, &uri, &jar, IP_ETAG).await;
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(
        header(&second, ETAG),
        Some(etag.as_str()),
        "cluster tile ETag must be deterministic"
    );
    assert!(!body_bytes(second).await.is_empty());

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        etag.parse().expect("valid If-None-Match header"),
    );
    let conditional = get_with_headers(&app, &uri, &jar, IP_ETAG, headers).await;
    assert_eq!(conditional.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(
        header(&conditional, ETAG),
        Some(etag.as_str()),
        "304 must repeat the ETag"
    );
    assert_eq!(
        header(&conditional, CACHE_CONTROL),
        Some(CURRENT_CACHE_CONTROL)
    );
    assert!(body_bytes(conditional).await.is_empty());
}

fn put_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn put_tag(field: u32, wire: u32, out: &mut Vec<u8>) {
    put_varint(u64::from((field << 3) | wire), out);
}

fn put_bytes_field(field: u32, bytes: &[u8], out: &mut Vec<u8>) {
    put_tag(field, 2, out);
    put_varint(bytes.len() as u64, out);
    out.extend_from_slice(bytes);
}

fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

#[test]
fn mvt_decoder_handles_polygon_close_path_without_parameters() {
    // Handcrafted MVT layer with one POLYGON feature:
    // MoveTo(1) (10,20), LineTo(2) (+10,0) (+0,+10), ClosePath(1) with no
    // parameters. A decoder that reads dx/dy for ClosePath would truncate or
    // panic at the end of the geometry stream.
    let mut geometry = Vec::new();
    put_varint((1 << 3) | 1, &mut geometry);
    put_varint(zigzag(10), &mut geometry);
    put_varint(zigzag(20), &mut geometry);
    put_varint((2 << 3) | 2, &mut geometry);
    put_varint(zigzag(10), &mut geometry);
    put_varint(zigzag(0), &mut geometry);
    put_varint(zigzag(0), &mut geometry);
    put_varint(zigzag(10), &mut geometry);
    put_varint((1 << 3) | 7, &mut geometry);

    let mut feature = Vec::new();
    put_tag(3, 0, &mut feature); // feature type
    put_varint(3, &mut feature); // POLYGON
    put_bytes_field(4, &geometry, &mut feature);

    let mut layer = Vec::new();
    put_bytes_field(1, b"poly", &mut layer);
    put_bytes_field(2, &feature, &mut layer);

    let mut tile = Vec::new();
    put_bytes_field(3, &layer, &mut tile);

    let layers = mvt_layers(&tile);
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].name, "poly");
    assert_eq!(layers[0].features.len(), 1);
    assert_eq!(
        layers[0].geometries[0],
        vec![(10, 20), (20, 20), (20, 30)],
        "polygon vertices decode and ClosePath carries no coordinate pairs"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_cross_tile_cell_keeps_full_count_without_split(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CROSS_TILE,
        "bts-cluster-cross-tile-admin",
        "bts cluster cross tile password",
    )
    .await;
    bts::set_bts_gate(&state.db, true, "approved").await;

    // z=5 uses 0.5° cells; tile boundary lon=11.25 falls inside cell 22
    // [11.0,11.5). Two sites on opposite sides of the boundary share that
    // cell; the centroid at lon=11.2 belongs to tile x=16. Both derive from
    // visible active OpenCelliD members.
    sqlx::query(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, location,
              fetched_at, active, license, attribution, raw)
         VALUES
             ('OPENCELLID', 'BTS-CROSS-TILE-1', 'LTE', 260, 3, 100, 90001,
              ST_SetSRID(ST_MakePoint(11.1, 52.1), 4326)::geography,
              now(), true, 'CC BY-SA 4.0', 'OpenCelliD test', '{}'::jsonb),
             ('OPENCELLID', 'BTS-CROSS-TILE-2', 'LTE', 260, 3, 100, 90002,
              ST_SetSRID(ST_MakePoint(11.3, 52.1), 4326)::geography,
              now(), true, 'CC BY-SA 4.0', 'OpenCelliD test', '{}'::jsonb)",
    )
    .execute(&state.db)
    .await
    .expect("cross-tile cluster cells");

    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location, location_precision, match_state,
              confidence, refreshed_at)
         SELECT 'cell:' || c.id, 'cross', c.location,
                'ESTIMATED', 'OPENCELLID_ONLY', 0, now()
         FROM cell_sites c
         WHERE c.external_id IN ('BTS-CROSS-TILE-1', 'BTS-CROSS-TILE-2')",
    )
    .execute(&state.db)
    .await
    .expect("cross-tile cluster sites");

    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, cell_site_id, confidence, match_method)
         SELECT 'cell:' || c.id, 'OPENCELLID', c.id, 0, 'test'
         FROM cell_sites c
         WHERE c.external_id IN ('BTS-CROSS-TILE-1', 'BTS-CROSS-TILE-2')",
    )
    .execute(&state.db)
    .await
    .expect("cross-tile cluster members");
    let (_, y) = tile_for(11.2, 52.1, 5);
    let left_uri = tile_uri(5, 16, y);
    let right_uri = tile_uri(5, 17, y);

    let left = get(&app, &left_uri, &jar, IP_CROSS_TILE).await;
    assert_eq!(left.status(), StatusCode::OK);
    let left_bytes = body_bytes(left).await;
    let left_layers = mvt_layers(&left_bytes);
    let left_clusters = layer(&left_layers, "bts_clusters");
    assert_eq!(
        left_clusters.features.len(),
        1,
        "the cell spanning the tile boundary renders once"
    );
    let count_index = cluster_by_count(left_clusters, 2);
    assert_property_keys(
        left_clusters,
        &left_clusters.features[count_index],
        &["count"],
    );
    assert_feature_point(left_clusters, count_index, 11.2, 52.1, 5, 16, y);

    // The adjacent tile must not emit the same cell with a partial count=1.
    let right = get(&app, &right_uri, &jar, IP_CROSS_TILE).await;
    assert_eq!(right.status(), StatusCode::OK);
    let right_bytes = body_bytes(right).await;
    assert!(
        right_bytes.is_empty(),
        "cluster cell centroid belongs to the left tile, not the right one"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_uses_half_degree_grid_at_z5_and_z6_and_tenth_at_z8(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ZOOMS,
        "bts-cluster-zooms-admin",
        "bts cluster zooms password",
    )
    .await;
    bts::seed(&state.db).await;

    let (_, cell_only_lat) = offset_point(PLUS_LON, PLUS_LAT, 0.0, 700.0);
    let expected_lon = (21.0 + 21.05 + 21.05) / 3.0;
    let expected_lat = (52.2 + 52.25 + cell_only_lat) / 3.0;

    for z in [5u32, 6u32, 8u32] {
        let (x, y) = tile_for(PLUS_LON, PLUS_LAT, z);
        let uri = tile_uri(z, x, y);
        let response = get(&app, &uri, &jar, IP_ZOOMS).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let bytes = body_bytes(response).await;
        assert_no_sentinel(&bytes);
        let layers = mvt_layers(&bytes);
        let clusters = layer(&layers, "bts_clusters");
        assert!(
            !clusters.features.is_empty(),
            "z{z} must render the Warsaw cluster"
        );
        let count_index = cluster_by_count(clusters, 3);
        assert_property_keys(clusters, &clusters.features[count_index], &["count"]);
        assert_feature_point(clusters, count_index, expected_lon, expected_lat, z, x, y);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_cluster_tile_hides_cell_only_sites_when_opencellid_is_gated(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CLUSTER_GATE,
        "bts-cluster-source-gate-admin",
        "bts cluster source gate password",
    )
    .await;
    bts::seed(&state.db).await;

    let uri = tile_uri(LOW_TILE_Z, LOW_TILE_X, LOW_TILE_Y);
    let baseline = get(&app, &uri, &jar, IP_CLUSTER_GATE).await;
    assert_eq!(baseline.status(), StatusCode::OK);
    let baseline_bytes = body_bytes(baseline).await;
    assert_no_sentinel(&baseline_bytes);
    let baseline_layers = mvt_layers(&baseline_bytes);
    let baseline_clusters = layer(&baseline_layers, "bts_clusters");
    assert_eq!(
        baseline_clusters.features.len(),
        2,
        "approved fixture renders the Warsaw clusters"
    );
    cluster_by_count(baseline_clusters, 2);

    for (enabled, status) in [(false, "approved"), (true, "pending"), (true, "rejected")] {
        bts::set_opencellid_gate(&state.db, enabled, status).await;
        let response = get(&app, &uri, &jar, IP_CLUSTER_GATE).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = body_bytes(response).await;
        assert_no_sentinel(&bytes);
        let layers = mvt_layers(&bytes);
        let clusters = layer(&layers, "bts_clusters");
        assert_eq!(
            clusters.features.len(),
            2,
            "enabled={enabled} status={status}: both UKE sites still cluster"
        );
        for tags in &clusters.features {
            assert_property_keys(clusters, tags, &["count"]);
            let props = properties(clusters, tags);
            assert_eq!(
                value(&props, "count").and_then(MvtValue::as_i64),
                Some(1),
                "enabled={enabled} status={status}: the cell-only site must disappear, leaving each UKE site alone in its z9 cell"
            );
        }

        let (z7_x, z7_y) = tile_for(PLUS_LON, PLUS_LAT, 7);
        let z7 = get(&app, &tile_uri(7, z7_x, z7_y), &jar, IP_CLUSTER_GATE).await;
        assert_eq!(z7.status(), StatusCode::OK);
        let z7_bytes = body_bytes(z7).await;
        assert_no_sentinel(&z7_bytes);
        let z7_layers = mvt_layers(&z7_bytes);
        let z7_clusters = layer(&z7_layers, "bts_clusters");
        assert_eq!(
            z7_clusters.features.len(),
            1,
            "enabled={enabled} status={status}: one z7 Warsaw cluster"
        );
        let count_index = cluster_by_count(z7_clusters, 2);
        assert_property_keys(z7_clusters, &z7_clusters.features[count_index], &["count"]);
    }

    bts::set_opencellid_gate(&state.db, true, "approved").await;
    let restored = get(&app, &uri, &jar, IP_CLUSTER_GATE).await;
    assert_eq!(restored.status(), StatusCode::OK);
    let restored_bytes = body_bytes(restored).await;
    assert_no_sentinel(&restored_bytes);
    let restored_layers = mvt_layers(&restored_bytes);
    let restored_clusters = layer(&restored_layers, "bts_clusters");
    assert_eq!(restored_clusters.features.len(), 2);
    cluster_by_count(restored_clusters, 2);
}
