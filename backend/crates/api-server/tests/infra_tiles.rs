//! Phase C13a RIPE Atlas MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test infra_tiles -- --ignored`
//!
//! The `atlas_probes` layer is current-only and gated on RIPE_ATLAS being
//! enabled with an approved licence. It renders every active Polish probe with
//! a non-null geometry (list defaults are connected-only, but the map keeps all
//! statuses so the UI can colour them). The exact property set is
//! `probe_id`, `status`, `asn_v4`, `is_anchor`, comma-joined `tags`,
//! `country_code`, `first_connected`, `last_connected`, and `total_uptime`;
//! owner text and null geometry never reach a tile. No live network is used.

mod common;

use axum::Router;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use sqlx::PgPool;

use api_server::app;

use common::infra::{
    self, ABANDONED_ID, CONNECTED_ANCHOR_ID, CONNECTED_SLUG_TAG_ID, DESCRIPTION_SENTINEL,
    DISCONNECTED_ID, DISCONNECTED_OTHER_ID, FOREIGN_ID, INACTIVE_ID, NULL_GEOMETRY_ID,
    TAG_SENTINEL,
};
use common::mvt::{MvtLayer, MvtValue, mvt_layers};
use common::{CookieJar, body_bytes, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.255";
const IP_RENDER: &str = "203.0.113.10";
const IP_GATES: &str = "203.0.113.11";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const TILE: &str = "/api/v1/map/tiles/atlas_probes/0/0/0.mvt";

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

fn feature_by_probe(layer: &MvtLayer, probe_id: i64) -> (&[u32], Vec<(&str, &MvtValue)>) {
    layer
        .features
        .iter()
        .find_map(|tags| {
            let properties = properties(layer, tags);
            (value(&properties, "probe_id").and_then(MvtValue::as_i64) == Some(probe_id))
                .then_some((tags.as_slice(), properties))
        })
        .unwrap_or_else(|| panic!("missing feature with probe_id={probe_id}"))
}

fn assert_no_sentinels(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    for sentinel in [DESCRIPTION_SENTINEL, TAG_SENTINEL, "PRIVATE_ADDRESS"] {
        assert!(
            !text.contains(sentinel),
            "sentinel {sentinel} must never reach a tile"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn infra_tiles_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, TILE, &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn atlas_probe_tile_renders_active_mapped_probes_with_exact_properties(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "infra-tile-admin",
        "infra tile password",
    )
    .await;
    let fixtures = infra::seed(&state.db).await;

    // One mapped probe deliberately lacks optional popup metadata; those
    // properties must be omitted from the tile rather than rendered empty.
    sqlx::query(
        "UPDATE infra_atlas_probe
         SET first_connected = NULL, last_connected = NULL, total_uptime = NULL
         WHERE probe_id = $1",
    )
    .bind(DISCONNECTED_OTHER_ID)
    .execute(&state.db)
    .await
    .expect("clear optional metadata");

    let response = get(&app, TILE, &jar, IP_RENDER).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(MVT_CONTENT_TYPE)
    );
    let bytes = body_bytes(response).await;
    assert_no_sentinels(&bytes);

    let layers = mvt_layers(&bytes);
    let atlas = layer(&layers, "atlas_probes");
    assert_eq!(
        atlas.features.len() as i64,
        fixtures.mapped_rows,
        "all active Polish probes with geometry render, including disconnected/abandoned"
    );

    let (anchor_tags, anchor) = feature_by_probe(atlas, CONNECTED_ANCHOR_ID);
    assert_eq!(
        value(&anchor, "status").and_then(MvtValue::as_str),
        Some("Connected")
    );
    assert_eq!(
        value(&anchor, "asn_v4").and_then(MvtValue::as_i64),
        Some(5617)
    );
    assert_eq!(
        value(&anchor, "is_anchor").and_then(MvtValue::as_bool),
        Some(true)
    );
    assert_eq!(
        value(&anchor, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert_eq!(
        value(&anchor, "first_connected").and_then(MvtValue::as_str),
        Some("2015-01-01T00:00:00Z")
    );
    assert_eq!(
        value(&anchor, "last_connected").and_then(MvtValue::as_str),
        Some("2026-12-01T00:00:00Z")
    );
    assert_eq!(
        value(&anchor, "total_uptime").and_then(MvtValue::as_str),
        Some("100000")
    );
    assert_eq!(
        value(&anchor, "tags").and_then(MvtValue::as_str),
        Some("Anchor,IPv4")
    );
    assert_property_keys(
        atlas,
        anchor_tags,
        &[
            "probe_id",
            "status",
            "asn_v4",
            "asn",
            "is_anchor",
            "country_code",
            "first_connected",
            "last_connected",
            "total_uptime",
            "tags",
        ],
    );

    let (slug_tags, slug) = feature_by_probe(atlas, CONNECTED_SLUG_TAG_ID);
    assert_eq!(
        value(&slug, "status").and_then(MvtValue::as_str),
        Some("Connected")
    );
    assert_eq!(
        value(&slug, "tags").and_then(MvtValue::as_str),
        Some("Anycast,blank-name,slug-only"),
        "slug-only and blank/whitespace names fall back to the slug; extra members are dropped"
    );
    assert_eq!(
        value(&slug, "is_anchor").and_then(MvtValue::as_bool),
        Some(false)
    );
    assert_property_keys(
        atlas,
        slug_tags,
        &[
            "probe_id",
            "status",
            "asn_v4",
            "asn",
            "is_anchor",
            "country_code",
            "first_connected",
            "last_connected",
            "total_uptime",
            "tags",
        ],
    );

    let (_, disconnected) = feature_by_probe(atlas, DISCONNECTED_ID);
    assert_eq!(
        value(&disconnected, "status").and_then(MvtValue::as_str),
        Some("Disconnected")
    );
    let (_, abandoned) = feature_by_probe(atlas, ABANDONED_ID);
    assert_eq!(
        value(&abandoned, "status").and_then(MvtValue::as_str),
        Some("Abandoned")
    );
    assert_eq!(
        value(&abandoned, "asn").and_then(MvtValue::as_i64),
        Some(2_000_000_000_i64),
        "the coalesced ASN covers IPv6-only probes"
    );

    // Optional popup metadata is omitted when the source did not provide it.
    let (partial_tags, partial) = feature_by_probe(atlas, DISCONNECTED_OTHER_ID);
    assert_eq!(
        value(&partial, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    for key in ["first_connected", "last_connected", "total_uptime"] {
        assert!(
            value(&partial, key).is_none(),
            "{key} must be omitted when absent"
        );
    }
    assert_property_keys(
        atlas,
        partial_tags,
        &[
            "probe_id",
            "status",
            "asn_v4",
            "asn",
            "is_anchor",
            "country_code",
            "tags",
        ],
    );

    // Inactive, foreign-country, and null-geometry rows are never mapped.
    for probe_id in [INACTIVE_ID, NULL_GEOMETRY_ID, FOREIGN_ID] {
        assert!(
            !atlas
                .features
                .iter()
                .any(
                    |tags| value(&properties(atlas, tags), "probe_id").and_then(MvtValue::as_i64)
                        == Some(probe_id)
                ),
            "probe {probe_id} must be absent from the tile"
        );
    }

    assert!(
        !atlas
            .keys
            .iter()
            .any(|key| key == "description" || key == "address"),
        "owner text columns are never selected"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn atlas_probe_tile_is_current_only_source_gated_and_rejects_filters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATES,
        "infra-tile-gate-admin",
        "infra tile gate password",
    )
    .await;
    let fixtures = infra::seed(&state.db).await;

    for query in ["as_of=2026-01-01", "category=HOTSPOT", "source=RIPE_ATLAS"] {
        let response = get(&app, &format!("{TILE}?{query}"), &jar, IP_GATES).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }

    let rendered = get(&app, TILE, &jar, IP_GATES).await;
    assert_eq!(rendered.status(), StatusCode::OK);
    let bytes = body_bytes(rendered).await;
    let layers = mvt_layers(&bytes);
    assert_eq!(
        layer(&layers, "atlas_probes").features.len() as i64,
        fixtures.mapped_rows
    );

    infra::set_source_gate(&state.db, "RIPE_ATLAS", false, "approved").await;
    let disabled = get(&app, TILE, &jar, IP_GATES).await;
    assert_eq!(disabled.status(), StatusCode::OK);
    assert!(
        body_bytes(disabled).await.is_empty(),
        "a disabled RIPE_ATLAS renders no probes"
    );

    infra::set_source_gate(&state.db, "RIPE_ATLAS", true, "pending").await;
    let pending = get(&app, TILE, &jar, IP_GATES).await;
    assert_eq!(pending.status(), StatusCode::OK);
    assert!(
        body_bytes(pending).await.is_empty(),
        "a pending RIPE_ATLAS licence renders no probes"
    );

    infra::set_source_gate(&state.db, "RIPE_ATLAS", true, "approved").await;
    let restored = get(&app, TILE, &jar, IP_GATES).await;
    assert_eq!(restored.status(), StatusCode::OK);
    let restored_bytes = body_bytes(restored).await;
    let restored_layers = mvt_layers(&restored_bytes);
    assert_eq!(
        layer(&restored_layers, "atlas_probes").features.len() as i64,
        fixtures.mapped_rows
    );
}
