//! Wave 6 network source-gate and access-control tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_gate -- --ignored`
//!
//! Uses the shared `common::network::seed` fixture and asserts 401/400/404
//! behavior, pending-source hiding, source disabling semantics, city-derived
//! IXP location gating, declared capacity zeroing, CSRF-free GET, and no-store
//! headers.

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::app;

use common::network::{
    CITIES, FACILITIES, IXPS, OPERATORS, SOURCES, approx, assert_no_forbidden_keys, get, get_error,
    get_json, ids, logged_in, seed,
};
use common::{CookieJar, body_json, state};

const IP_NETWORK: &str = "198.51.100.211";
const ADMIN_USERNAME: &str = "network-gate-admin";
const ADMIN_PASSWORD: &str = "network gate password";

async fn set_source_gate(pool: &PgPool, key: &str, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $2, license_status = $3
         WHERE key = $1",
    )
    .bind(key)
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("set source gate");
}

fn item_names(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name").to_string())
        .collect()
}
#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_endpoints_require_auth_reject_as_of_and_skip_csrf_for_get(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let anonymous = CookieJar::default();
    let unauthenticated = [
        SOURCES.to_string(),
        CITIES.to_string(),
        format!("{CITIES}/1"),
        FACILITIES.to_string(),
        IXPS.to_string(),
        OPERATORS.to_string(),
    ];
    for uri in &unauthenticated {
        let response = get(&app, uri, &anonymous, IP_NETWORK).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }

    let (_state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    // GET must not require a CSRF header and JSON responses are no-store.
    for uri in [
        SOURCES.to_string(),
        CITIES.to_string(),
        format!("{CITIES}/{}", fixtures.pl_city),
        FACILITIES.to_string(),
        IXPS.to_string(),
        OPERATORS.to_string(),
    ] {
        let response = get(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            response
                .headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "{uri}"
        );
        let body = body_json(response).await;
        assert_no_forbidden_keys(&body);
    }

    for uri in [
        format!("{SOURCES}?as_of=2026-01-01"),
        format!("{CITIES}?as_of=2026-01-01"),
        format!("{CITIES}/{}?as_of=2026-01-01", fixtures.pl_city),
        format!("{FACILITIES}?as_of=2026-01-01"),
        format!("{IXPS}?as_of=2026-01-01"),
        format!("{OPERATORS}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{uri}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_pending_source_and_rows_are_hidden_and_peeringdb_gate_zeroes_aggregates(
    pool: PgPool,
) {
    let (state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    // Pending source is visible as catalog status in /sources, but all its rows
    // are source-gated out of every data endpoint and city counters.
    let sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&sources);
    let pending = sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "TEST_PENDING")
        .expect("TEST_PENDING catalog entry");
    assert_eq!(pending["enabled"], true);
    assert_eq!(pending["license_status"], "pending");
    assert_eq!(pending["data_available"], false);
    assert_eq!(pending["record_count"], 5);

    let cities = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_eq!(cities["total"], 2);
    assert!(!ids(&cities).contains(&fixtures.pending_city));
    let facilities = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_eq!(facilities["total"], 3);
    assert!(
        item_names(&facilities)
            .iter()
            .all(|name| !name.starts_with("Pending"))
    );
    let ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_eq!(ixps["total"], 2);
    assert!(
        item_names(&ixps)
            .iter()
            .all(|name| !name.starts_with("Pending"))
    );
    let operators = get_json(&app, OPERATORS, &jar, IP_NETWORK).await;
    assert_eq!(operators["total"], 3);
    assert!(
        item_names(&operators)
            .iter()
            .all(|name| !name.starts_with("Pending"))
    );

    let pl = get_json(&app, &format!("{CITIES}?country=PL"), &jar, IP_NETWORK).await;
    let pl_item = &pl["items"][0];
    assert_eq!(pl_item["facility_count"], 2);
    assert_eq!(pl_item["ixp_count"], 2);
    assert_eq!(pl_item["operator_count"], 3);
    assert_eq!(pl_item["boundary_count"], 2);
    assert_eq!(pl_item["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(pl_item["declared_ixp_port_count"], 2);

    let pending_detail = get_error(
        &app,
        &format!("{CITIES}/{}", fixtures.pending_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(pending_detail.0, StatusCode::NOT_FOUND);

    // Disabling PEERINGDB removes its rows everywhere and zeroes all sums,
    // including the facility declared-capacity lateral over IXP facilities.
    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    let gated_sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    let peeringdb = gated_sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "PEERINGDB")
        .expect("PEERINGDB source");
    assert_eq!(peeringdb["enabled"], false);
    assert_eq!(peeringdb["record_count"], 4);
    assert_eq!(peeringdb["data_available"], false);

    let gated_pl = get_json(&app, &format!("{CITIES}?country=PL"), &jar, IP_NETWORK).await;
    let gated_pl_item = &gated_pl["items"][0];
    assert_eq!(gated_pl_item["facility_count"], 1);
    assert_eq!(gated_pl_item["ixp_count"], 1);
    assert_eq!(gated_pl_item["operator_count"], 1);
    assert_eq!(gated_pl_item["boundary_count"], 2);
    assert_eq!(gated_pl_item["declared_ixp_speed_mbps"], 0);
    assert_eq!(gated_pl_item["declared_ixp_port_count"], 0);
    assert_eq!(
        gated_pl_item["sources"],
        json!(["EUROSTAT_GISCO", "GEONAMES", "OSM"])
    );

    let gated_facilities = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_eq!(gated_facilities["total"], 2);
    assert!(
        item_names(&gated_facilities)
            .iter()
            .all(|name| !name.contains("PeeringDB"))
    );
    for item in gated_facilities["items"].as_array().expect("items") {
        assert_eq!(item["declared_ixp_speed_mbps"], 0);
        assert_eq!(item["operational_ixp_speed_mbps"], 0);
        assert_eq!(item["declared_ixp_port_count"], 0);
    }
    let gated_ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_eq!(
        ids(&gated_ixps),
        vec![ixps["items"][0]["id"].as_i64().unwrap()]
    );
    assert_eq!(gated_ixps["items"][0]["declared_speed_mbps"], 0);
    assert_eq!(gated_ixps["items"][0]["operational_speed_mbps"], 0);
    assert_eq!(gated_ixps["items"][0]["declared_port_count"], 0);
    let gated_operators = get_json(&app, OPERATORS, &jar, IP_NETWORK).await;
    assert_eq!(gated_operators["total"], 1);
    assert_eq!(item_names(&gated_operators), vec!["OSM Operator"]);
    assert_eq!(gated_operators["items"][0]["declared_ixp_speed_mbps"], 0);
    assert_eq!(gated_operators["items"][0]["ixp_count"], 1);

    let detail = get_json(
        &app,
        &format!("{CITIES}/{}", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        detail["facilities"].as_array().expect("facilities").len(),
        1
    );
    assert_eq!(detail["ixps"].as_array().expect("ixps").len(), 1);
    assert_eq!(detail["operators"].as_array().expect("operators").len(), 1);
    assert_eq!(detail["city"]["declared_ixp_speed_mbps"], 0);
    assert_eq!(detail["city"]["declared_ixp_port_count"], 0);

    // A non-approved license status hides rows exactly like disabled.
    set_source_gate(&state.db, "PEERINGDB", true, "pending").await;
    let pending_facilities = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_eq!(pending_facilities["total"], 2);
    let pending_sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    let peeringdb_pending = pending_sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "PEERINGDB")
        .expect("PEERINGDB source");
    assert_eq!(peeringdb_pending["license_status"], "pending");
    assert_eq!(peeringdb_pending["data_available"], false);

    // Restoring approval brings the rows and declared aggregates back.
    set_source_gate(&state.db, "PEERINGDB", true, "approved").await;
    let restored = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_eq!(restored["total"], 3);
    assert_eq!(restored["items"][2]["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(restored["items"][2]["operational_ixp_speed_mbps"], 100_000);
    assert_eq!(restored["items"][2]["declared_ixp_port_count"], 2);
    let restored_operators = get_json(&app, OPERATORS, &jar, IP_NETWORK).await;
    assert_eq!(
        restored_operators["items"][1]["declared_ixp_speed_mbps"],
        140_000
    );

    // Disabling OSM hides OSM boundaries/facilities/IXP/operator too.
    set_source_gate(&state.db, "OSM", false, "approved").await;
    let osm_off_detail = get_json(
        &app,
        &format!("{CITIES}/{}", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        osm_off_detail["boundaries"]
            .as_array()
            .expect("boundaries")
            .len(),
        1
    );
    assert_eq!(
        osm_off_detail["boundaries"][0]["source_key"],
        "EUROSTAT_GISCO"
    );
    assert_eq!(
        osm_off_detail["facilities"]
            .as_array()
            .expect("facilities")
            .len(),
        1
    );
    assert_eq!(osm_off_detail["ixps"].as_array().expect("ixps").len(), 1);
    assert_eq!(
        osm_off_detail["operators"]
            .as_array()
            .expect("operators")
            .len(),
        2
    );
    assert_eq!(
        osm_off_detail["city"]["sources"],
        json!(["EUROSTAT_GISCO", "GEONAMES", "PEERINGDB"])
    );
    let osm_off_sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    let osm_source = osm_off_sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "OSM")
        .expect("OSM source");
    assert_eq!(osm_source["enabled"], false);
    assert_eq!(osm_source["data_available"], false);
    set_source_gate(&state.db, "OSM", true, "approved").await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_city_source_gate_removes_city_derived_ixp_location(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let baseline = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_eq!(baseline["total"], 2);
    for item in baseline["items"].as_array().expect("items") {
        assert_eq!(item["location_precision"], "CITY");
        assert!(approx(&item["lat"], 52.2297));
        assert!(approx(&item["lon"], 21.0122));
    }

    // With GEONAMES disabled, cities disappear and PEERINGDB/OSM IXPs with
    // location=NULL must not inherit the city location or CITY precision.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    let cities = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_eq!(cities["total"], 0);
    let detail = get_error(
        &app,
        &format!("{CITIES}/{}", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(detail.0, StatusCode::NOT_FOUND);
    assert_eq!(detail.1["error"]["code"], "not_found");

    let ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_eq!(ixps["total"], 2);
    for item in ixps["items"].as_array().expect("items") {
        assert_eq!(item["lat"], Value::Null);
        assert_eq!(item["lon"], Value::Null);
        assert_eq!(
            item["location_precision"], "UNKNOWN",
            "stored IXP precision is used when city location is gated"
        );
    }
    let bbox = get_json(
        &app,
        &format!("{IXPS}?bbox=20.5,51.8,21.5,52.6"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(bbox["total"], 0, "hidden city cannot supply bbox location");

    let sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    let geonames = sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "GEONAMES")
        .expect("GEONAMES source");
    assert_eq!(geonames["enabled"], false);
    assert_eq!(geonames["data_available"], false);

    // Pending city source behaves the same.
    set_source_gate(&state.db, "GEONAMES", true, "pending").await;
    let pending_cities = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_eq!(pending_cities["total"], 0);
    let pending_ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    for item in pending_ixps["items"].as_array().expect("items") {
        assert_eq!(item["lat"], Value::Null);
        assert_eq!(item["location_precision"], "UNKNOWN");
    }

    set_source_gate(&state.db, "GEONAMES", true, "approved").await;
    let restored_cities = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_eq!(restored_cities["total"], 2);
    let restored_ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    for item in restored_ixps["items"].as_array().expect("items") {
        assert_eq!(item["location_precision"], "CITY");
        assert!(approx(&item["lat"], 52.2297));
    }
}
