//! Wave 7 multi-hop network graph source-gate and consent-gate tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_graph_gate -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_graph::{
    PATHS, PATHS_NOTICE, RESILIENCE, RESILIENCE_NOTICE, assert_no_graph_forbidden,
    complete_source_consent, ensure_graph_source, get_error, get_json, insert_route,
    insert_route_landing, insert_segment, logged_in, seed, set_source_gate,
};

const IP: &str = "198.51.100.231";
const ADMIN_PASSWORD: &str = "network graph gate password";

fn paths_uri(from: i64, to: i64, extra: &str) -> String {
    if extra.is_empty() {
        format!("{PATHS}?from_city_id={from}&to_city_id={to}")
    } else {
        format!("{PATHS}?from_city_id={from}&to_city_id={to}&{extra}")
    }
}

fn resilience_uri(query: &str) -> String {
    format!("{RESILIENCE}?{query}")
}

fn paths(body: &Value) -> &[Value] {
    body["paths"].as_array().expect("paths")
}

fn route_ids(path: &Value) -> Vec<i64> {
    path["segments"]
        .as_array()
        .expect("segments")
        .iter()
        .map(|segment| segment["route_id"].as_i64().expect("route_id"))
        .collect()
}

fn segment_ids(path: &Value) -> Vec<i64> {
    path["segments"]
        .as_array()
        .expect("segments")
        .iter()
        .map(|segment| segment["segment_id"].as_i64().expect("segment_id"))
        .collect()
}

fn assert_hidden_names_absent(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize");
    for hidden in [
        "Pending Graph Route",
        "Pending Graph City",
        "Pending Graph Landing",
        "Inactive Graph Route",
        "Inactive Graph City",
        "Inactive Graph Landing",
        "OPEN_FIBRE_DATA",
        "9999",
    ] {
        assert!(
            !serialized.contains(hidden),
            "hidden content {hidden} leaked: {serialized}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pending_and_inactive_rows_are_hidden_and_pending_source_flip_restores_visibility(
    pool: PgPool,
) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-graph-gate-pending-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let body = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&body);
    assert_hidden_names_absent(&body);
    assert_eq!(paths(&body).len(), 3);
    for path in paths(&body) {
        assert!(!route_ids(path).contains(&fixtures.route_pending));
        assert!(!route_ids(path).contains(&fixtures.route_inactive));
        assert!(!segment_ids(path).contains(&fixtures.seg_pending));
        assert!(!segment_ids(path).contains(&fixtures.seg_inactive));
    }

    for query in [
        format!("fail_city_id={}", fixtures.pending_city),
        format!("fail_city_id={}", fixtures.inactive_city),
        format!("fail_landing_id={}", fixtures.pending_landing),
        format!("fail_landing_id={}", fixtures.inactive_landing),
        format!("fail_route_id={}", fixtures.route_pending),
        format!("fail_route_id={}", fixtures.route_inactive),
    ] {
        let uri = resilience_uri(&query);
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}: {error}");
        assert_eq!(error["error"]["code"], "not_found", "{uri}: {error}");
    }

    // Explicitly enabling the pending source exposes its synthetic rows.
    set_source_gate(&state.db, "OPEN_FIBRE_DATA", true, "approved").await;
    let enabled = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&enabled);
    assert_eq!(paths(&enabled).len(), 4, "{enabled}");
    let direct = &paths(&enabled)[0];
    assert_eq!(direct["hops"], 1);
    assert_eq!(segment_ids(direct), vec![fixtures.seg_pending]);
    assert_eq!(route_ids(direct), vec![fixtures.route_pending]);
    assert!(
        direct["total_length_km"]
            .as_f64()
            .is_some_and(|v| (v - 999.0).abs() < 1e-4)
    );
    assert!(
        direct["bottleneck_capacity_gbps"]
            .as_f64()
            .is_some_and(|v| (v - 9999.0).abs() < 1e-4)
    );
    assert_eq!(direct["complete_capacity"], true);
    assert_eq!(direct["has_approximate_segment"], true);
    assert_eq!(
        direct["source_keys"],
        json!(["GEONAMES", "OPEN_FIBRE_DATA"])
    );

    let enabled_pending_city = get_json(
        &app,
        &paths_uri(fixtures.pending_city, fixtures.city_a, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&enabled_pending_city);
    assert_eq!(enabled_pending_city["gated"], false);
    assert_eq!(paths(&enabled_pending_city).len(), 0);

    let enabled_resilience = get_json(
        &app,
        &resilience_uri(&format!("fail_route_id={}", fixtures.route_pending)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&enabled_resilience);
    assert_eq!(enabled_resilience["gated"], false);
    assert_eq!(enabled_resilience["removed"]["kind"], "ROUTE");
    assert_eq!(enabled_resilience["removed"]["name"], "Pending Graph Route");
    assert_eq!(
        enabled_resilience["affected_routes"]
            .as_array()
            .expect("affected")
            .len(),
        1
    );

    set_source_gate(&state.db, "OPEN_FIBRE_DATA", false, "pending").await;
    let hidden_again = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&hidden_again);
    assert_hidden_names_absent(&hidden_again);
    assert_eq!(paths(&hidden_again).len(), 3);
    let (status, error) = get_error(
        &app,
        &resilience_uri(&format!("fail_route_id={}", fixtures.route_pending)),
        &jar,
        IP,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "not_found");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_sources_removes_edges_and_all_disabled_product_is_gated(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-graph-gate-sources-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    // Disabling OSM hides routes R1/R3/R4 and their segments; the landing
    // route A->L->C via WIKIDATA/EMODNET remains.
    set_source_gate(&state.db, "OSM", false, "approved").await;
    let without_osm = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_c, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&without_osm);
    assert_hidden_names_absent(&without_osm);
    assert_eq!(paths(&without_osm).len(), 1, "{without_osm}");
    assert_eq!(
        segment_ids(&paths(&without_osm)[0]),
        vec![fixtures.seg_a_landing, fixtures.seg_landing_c]
    );
    assert_eq!(
        paths(&without_osm)[0]["source_keys"],
        json!(["EMODNET_HA", "GEONAMES", "WIKIDATA"])
    );
    let without_osm_d = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&without_osm_d);
    assert_eq!(without_osm_d["gated"], false);
    assert_eq!(paths(&without_osm_d).len(), 0);

    let (status, error) = get_error(
        &app,
        &resilience_uri(&format!("fail_route_id={}", fixtures.route_ab)),
        &jar,
        IP,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "not_found");

    // Disabling EMODNET_HA also hides route R2 and the landing point L, which
    // removes the remaining landing edges (endpoint source gate).
    set_source_gate(&state.db, "EMODNET_HA", false, "approved").await;
    let without_osm_emodnet = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_c, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&without_osm_emodnet);
    assert_eq!(without_osm_emodnet["gated"], false);
    assert_eq!(paths(&without_osm_emodnet).len(), 0);

    // Disabling WIKIDATA leaves no active gated route/landing/segment.
    set_source_gate(&state.db, "WIKIDATA", false, "approved").await;
    let gated_paths = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=3"),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&gated_paths);
    assert_hidden_names_absent(&gated_paths);
    assert_eq!(gated_paths["gated"], true);
    assert_eq!(gated_paths["paths"], json!([]));
    assert_eq!(gated_paths["from_city_id"], fixtures.city_a);
    assert_eq!(gated_paths["to_city_id"], fixtures.city_d);
    assert_eq!(gated_paths["max_hops"], 3);
    assert_eq!(gated_paths["logical_notice"], PATHS_NOTICE);

    let gated_country = get_json(&app, &resilience_uri("fail_country=FR"), &jar, IP).await;
    assert_no_graph_forbidden(&gated_country);
    assert_eq!(gated_country["gated"], true);
    assert_eq!(gated_country["removed"]["kind"], "COUNTRY");
    assert_eq!(gated_country["removed"]["id_code"], "FR");
    assert_eq!(gated_country["removed"]["name"], "Francja");
    assert_eq!(
        gated_country["before"],
        json!({"routes": 0, "landings": 0, "connected_pairs": 0})
    );
    assert_eq!(
        gated_country["after"],
        json!({"routes": 0, "landings": 0, "affected_routes": 0, "affected_landings": 0})
    );
    assert_eq!(gated_country["affected_routes"], json!([]));
    assert_eq!(gated_country["isolated_cities"], json!([]));
    assert_eq!(gated_country["logical_notice"], RESILIENCE_NOTICE);

    // City source GEONAMES is still enabled: city lookup resolves while the
    // graph is gated and returns an empty gated simulation.
    let gated_city = get_json(
        &app,
        &resilience_uri(&format!("fail_city_id={}", fixtures.city_a)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&gated_city);
    assert_eq!(gated_city["gated"], true);
    assert_eq!(gated_city["removed"]["kind"], "CITY");
    assert_eq!(gated_city["removed"]["name"], "Testowo PL");
    assert_eq!(gated_city["before"]["routes"], 0);
    assert_eq!(gated_city["affected_routes"], json!([]));

    // Disabling the city source hides cities too: path search still returns
    // gated=true (gating precedes endpoint validation), resilience city lookup
    // becomes 404, but country simulation remains gated 200.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    let all_disabled_paths = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&all_disabled_paths);
    assert_eq!(all_disabled_paths["gated"], true);
    assert_eq!(all_disabled_paths["paths"], json!([]));

    let (status, error) = get_error(
        &app,
        &resilience_uri(&format!("fail_city_id={}", fixtures.city_a)),
        &jar,
        IP,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "not_found");

    let gated_country_all = get_json(&app, &resilience_uri("fail_country=DE"), &jar, IP).await;
    assert_no_graph_forbidden(&gated_country_all);
    assert_eq!(gated_country_all["gated"], true);
    assert_eq!(gated_country_all["affected_routes"], json!([]));

    // Restoring the sources restores paths and resilience data.
    for key in ["OSM", "EMODNET_HA", "WIKIDATA", "GEONAMES"] {
        set_source_gate(&state.db, key, true, "approved").await;
    }
    let restored = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&restored);
    assert_eq!(restored["gated"], false);
    assert_eq!(paths(&restored).len(), 3);
    let restored_country = get_json(&app, &resilience_uri("fail_country=FR"), &jar, IP).await;
    assert_no_graph_forbidden(&restored_country);
    assert_eq!(restored_country["gated"], false);
    assert_eq!(restored_country["before"]["routes"], 6);
    assert_eq!(restored_country["before"]["landings"], 1);
    assert_eq!(restored_country["before"]["connected_pairs"], 6);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn consent_required_source_requires_reference_and_date_for_graph_data(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-graph-gate-consent-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let source_key = "TEST_GRAPH_CONSENT";
    ensure_graph_source(&pool, source_key, true).await;
    let route_id = insert_route(
        &pool,
        source_key,
        "consent:route:ad",
        "Consent Graph Route",
        "consent graph route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        true,
        &["Consent Operator"],
        Some(42.0),
        Some(77.0),
        Some(2),
        Some(2024),
        "MEDIUM",
        true,
    )
    .await;
    insert_segment(
        &pool,
        route_id,
        source_key,
        Some("consent:seg:ad"),
        Some(fixtures.city_a),
        Some(fixtures.city_d),
        None,
        None,
        "PL",
        "NL",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(10 50, 13 51.5)",
        "MEDIUM",
        true,
    )
    .await;

    // consent_required=true without consent_reference/consent_date hides data.
    let hidden = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&hidden);
    assert_eq!(paths(&hidden).len(), 3);
    let serialized = serde_json::to_string(&hidden).expect("serialize");
    assert!(!serialized.contains("Consent Graph Route"));
    assert!(!serialized.contains(source_key));
    let (status, error) = get_error(
        &app,
        &resilience_uri(&format!("fail_route_id={route_id}")),
        &jar,
        IP,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "not_found");

    complete_source_consent(&pool, source_key).await;
    set_source_gate(&state.db, source_key, true, "approved").await;
    let visible = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&visible);
    assert_eq!(paths(&visible).len(), 4, "{visible}");
    let direct = &paths(&visible)[0];
    assert_eq!(direct["hops"], 1);
    assert_eq!(route_ids(direct), vec![route_id]);
    assert_eq!(
        direct["source_keys"],
        json!(["GEONAMES", "TEST_GRAPH_CONSENT"])
    );
    assert!(
        direct["total_length_km"]
            .as_f64()
            .is_some_and(|v| (v - 42.0).abs() < 1e-4)
    );
    assert!(
        direct["bottleneck_capacity_gbps"]
            .as_f64()
            .is_some_and(|v| (v - 77.0).abs() < 1e-4)
    );
    assert_eq!(direct["complete_capacity"], true);

    let visible_resilience = get_json(
        &app,
        &resilience_uri(&format!("fail_route_id={route_id}")),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&visible_resilience);
    assert_eq!(visible_resilience["gated"], false);
    assert_eq!(visible_resilience["removed"]["kind"], "ROUTE");
    assert_eq!(visible_resilience["removed"]["name"], "Consent Graph Route");
    assert_eq!(
        visible_resilience["affected_routes"][0]["route_id"],
        route_id
    );
    assert_eq!(
        visible_resilience["affected_routes"][0]["reason"],
        "ROUTE_REMOVED"
    );

    // Disabling an approved+consented source hides it again.
    set_source_gate(&state.db, source_key, false, "approved").await;
    let hidden_again = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&hidden_again);
    assert_eq!(paths(&hidden_again).len(), 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pending_route_landing_relation_is_gated_in_resilience_and_restores_when_enabled(
    pool: PgPool,
) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-graph-gate-relation-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    insert_route_landing(
        &pool,
        fixtures.route_ab,
        fixtures.landing,
        "OPEN_FIBRE_DATA",
        4,
        true,
    )
    .await;

    let affected_landing_routes = |body: &Value| -> Vec<i64> {
        body["affected_routes"]
            .as_array()
            .expect("affected")
            .iter()
            .map(|row| row["route_id"].as_i64().expect("route_id"))
            .collect()
    };

    let hidden = get_json(
        &app,
        &resilience_uri(&format!("fail_landing_id={}", fixtures.landing)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&hidden);
    let hidden_routes = affected_landing_routes(&hidden);
    assert!(
        !hidden_routes.contains(&fixtures.route_ab),
        "pending route_landings relation must not couple route_ab to the landing: {hidden}"
    );

    set_source_gate(&state.db, "OPEN_FIBRE_DATA", true, "approved").await;
    let visible = get_json(
        &app,
        &resilience_uri(&format!("fail_landing_id={}", fixtures.landing)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&visible);
    assert!(
        affected_landing_routes(&visible).contains(&fixtures.route_ab),
        "approved route_landings relation couples route_ab to the landing: {visible}"
    );
}
