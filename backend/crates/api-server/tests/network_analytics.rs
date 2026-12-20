//! Wave 6 network analytics endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_analytics -- --ignored`
//!
//! The endpoint is authenticated, current-only, and source-gated. It reuses
//! the shared `common::network::seed` fixture and asserts the exact response
//! contract, ordering, country filtering, all-sources-gated behavior, and the
//! absence of raw/contact fields.

mod common;

use axum::http::StatusCode;
use serde_json::Value;
use sqlx::PgPool;

use common::network::{
    approx, assert_no_forbidden_keys, get, get_error, get_json, logged_in, seed,
};
use common::{CookieJar, body_json};

const ANALYTICS: &str = "/api/v1/analytics/network";
const IP_AUTH: &str = "198.51.100.180";
const IP_CONTRACT: &str = "198.51.100.181";
const IP_FILTERS: &str = "198.51.100.182";
const IP_GATED: &str = "198.51.100.183";
const IP_TRAFFIC: &str = "198.51.100.184";
const ADMIN_USERNAME: &str = "network-analytics-admin";
const ADMIN_PASSWORD: &str = "network analytics password";

const DATA_SOURCES: [&str; 6] = [
    "GEONAMES",
    "GHSL_UCDB",
    "OSM",
    "PEERINGDB",
    "EUROSTAT_GISCO",
    "WIKIDATA",
];

fn by_source<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .find(|source| source["source_key"] == key)
        .unwrap_or_else(|| panic!("missing by_source {key}: {body}"))
}

fn freshness<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .find(|source| source["key"] == key)
        .unwrap_or_else(|| panic!("missing freshness {key}: {body}"))
}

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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_analytics_requires_auth_and_rejects_as_of(pool: PgPool) {
    let (_state, app, _jar) = logged_in(&pool, IP_AUTH, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let anonymous = CookieJar::default();

    let response = get(&app, ANALYTICS, &anonymous, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "unauthorized");

    let (_state, app, jar) = logged_in(
        &pool,
        IP_AUTH,
        "network-analytics-asof-admin",
        "network analytics asof password",
    )
    .await;
    let (status, error) = get_error(
        &app,
        &format!("{ANALYTICS}?as_of=2026-01-01"),
        &jar,
        IP_AUTH,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error["error"]["message"],
        "as_of is not supported for current data"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_analytics_returns_contract_totals_countries_cities_sources_and_freshness(
    pool: PgPool,
) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP_CONTRACT,
        "network-analytics-contract-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let response = get(&app, ANALYTICS, &jar, IP_CONTRACT).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = body_json(response).await;
    assert_no_forbidden_keys(&body);
    assert!(body["generated_at"].as_str().is_some());
    assert_eq!(body["gated"], false);

    let totals = &body["totals"];
    assert_eq!(totals["cities"], 2);
    assert_eq!(totals["boundaries"], 2);
    assert_eq!(totals["facilities"], 3);
    assert_eq!(totals["ixps"], 2);
    assert_eq!(totals["operators"], 3);
    assert_eq!(totals["facility_operators"], 1);
    assert_eq!(totals["ixp_members"], 1);
    assert_eq!(totals["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(totals["operational_ixp_speed_mbps"], 100_000);
    assert_eq!(totals["declared_ixp_port_count"], 2);

    assert_eq!(
        body["traffic_classes"],
        serde_json::json!([{"info_traffic": "1-5Gbps", "networks": 1}])
    );

    let countries = body["by_country"].as_array().expect("by_country");
    assert_eq!(countries.len(), 2);
    assert_eq!(countries[0]["country_code"], "PL");
    assert_eq!(countries[0]["country_name_pl"], "Polska");
    assert_eq!(countries[0]["cities"], 1);
    assert_eq!(countries[0]["boundaries"], 2);
    assert_eq!(countries[0]["facilities"], 2);
    assert_eq!(countries[0]["ixps"], 2);
    assert_eq!(countries[0]["operators"], 3);
    assert_eq!(countries[0]["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(countries[1]["country_code"], "DE");
    assert_eq!(countries[1]["country_name_pl"], "Niemcy");
    assert_eq!(countries[1]["cities"], 1);
    assert_eq!(countries[1]["boundaries"], 0);
    assert_eq!(countries[1]["facilities"], 1);
    assert_eq!(countries[1]["ixps"], 0);
    assert_eq!(countries[1]["operators"], 0);
    assert_eq!(countries[1]["declared_ixp_speed_mbps"], 0);

    let cities = body["top_cities"].as_array().expect("top_cities");
    assert_eq!(cities.len(), 2);
    assert_eq!(cities[0]["id"], fixtures.pl_city);
    assert_eq!(cities[0]["city_key"], "pl:warszawa");
    assert_eq!(cities[0]["name"], "Warszawa");
    assert_eq!(cities[0]["country_code"], "PL");
    assert!(approx(&cities[0]["lat"], 52.2297));
    assert!(approx(&cities[0]["lon"], 21.0122));
    assert_eq!(cities[0]["population"], 1_790_651);
    assert_eq!(cities[0]["population_year"], 2021);
    assert_eq!(cities[0]["timezone"], "Europe/Warsaw");
    assert_eq!(cities[0]["facility_count"], 2);
    assert_eq!(cities[0]["ixp_count"], 2);
    assert_eq!(cities[0]["operator_count"], 3);
    assert_eq!(cities[0]["boundary_count"], 2);
    assert_eq!(cities[0]["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(cities[0]["declared_ixp_port_count"], 2);
    assert_eq!(
        cities[0]["sources"],
        serde_json::json!(["EUROSTAT_GISCO", "GEONAMES", "OSM", "PEERINGDB"])
    );
    assert_eq!(cities[0]["active"], true);
    assert_eq!(cities[1]["id"], fixtures.de_city);
    assert_eq!(cities[1]["name"], "Berlin");
    assert_eq!(cities[1]["facility_count"], 1);
    assert_eq!(cities[1]["ixp_count"], 0);

    let by_source_keys: Vec<&str> = body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .map(|row| row["source_key"].as_str().expect("source_key"))
        .collect();
    let unique_sources: std::collections::BTreeSet<&str> = by_source_keys.iter().copied().collect();
    assert_eq!(unique_sources.len(), by_source_keys.len());
    assert!(by_source_keys.len() >= 68);
    for key in [
        "EMODNET_HA",
        "EUROSTAT_GISCO",
        "GEONAMES",
        "GHSL_UCDB",
        "OPEN_FIBRE_DATA",
        "OSM",
        "PEERINGDB",
        "TEST_PENDING",
        "WIKIDATA",
    ] {
        assert!(by_source_keys.contains(&key), "missing source {key}");
    }
    assert_eq!(by_source(&body, "GEONAMES")["record_count"], 2);
    assert_eq!(by_source(&body, "GEONAMES")["data_available"], true);
    assert_eq!(by_source(&body, "GEONAMES")["stale"], false);
    assert_eq!(by_source(&body, "OSM")["record_count"], 5);
    assert_eq!(by_source(&body, "PEERINGDB")["record_count"], 4);
    assert_eq!(by_source(&body, "PEERINGDB")["data_available"], true);
    assert_eq!(by_source(&body, "PEERINGDB")["stale"], true);
    assert_eq!(by_source(&body, "TEST_PENDING")["record_count"], 5);
    assert_eq!(by_source(&body, "TEST_PENDING")["data_available"], false);
    assert_eq!(by_source(&body, "GHSL_UCDB")["record_count"], 0);
    assert_eq!(by_source(&body, "GHSL_UCDB")["data_available"], false);
    assert!(by_source(&body, "EUROSTAT_GISCO").get("license").is_none());

    let freshness_keys: Vec<&str> = body["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .map(|row| row["key"].as_str().expect("key"))
        .collect();
    assert_eq!(freshness_keys, by_source_keys);
    let pending = freshness(&body, "TEST_PENDING");
    assert_eq!(pending["enabled"], true);
    assert_eq!(pending["license_status"], "pending");
    assert_eq!(pending["data_available"], false);
    assert_eq!(pending["consent_required"], false);
    assert!(pending.get("consent_reference").is_none());
    assert!(pending.get("email").is_none());
    assert!(pending.get("raw").is_none());

    let serialized = serde_json::to_string(&body).expect("serialize");
    for needle in [
        "\"raw\"",
        "\"email\"",
        "\"phone\"",
        "\"notes\"",
        "\"ipaddr4\"",
        "\"ipaddr6\"",
        "\"consent_reference\"",
        "\"consent_date\"",
    ] {
        assert!(
            !serialized.contains(needle),
            "leaked {needle}: {serialized}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_analytics_filters_by_country_and_validates_country(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP_FILTERS,
        "network-analytics-filters-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let pl = get_json(&app, &format!("{ANALYTICS}?country=pl"), &jar, IP_FILTERS).await;
    assert_no_forbidden_keys(&pl);
    assert_eq!(pl["gated"], false);
    assert_eq!(pl["totals"]["cities"], 1);
    assert_eq!(pl["totals"]["boundaries"], 2);
    assert_eq!(pl["totals"]["facilities"], 2);
    assert_eq!(pl["totals"]["ixps"], 2);
    assert_eq!(pl["totals"]["operators"], 3);
    assert_eq!(pl["totals"]["facility_operators"], 1);
    assert_eq!(pl["totals"]["ixp_members"], 1);
    assert_eq!(pl["totals"]["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(pl["totals"]["operational_ixp_speed_mbps"], 100_000);
    assert_eq!(pl["totals"]["declared_ixp_port_count"], 2);
    assert_eq!(pl["by_country"].as_array().expect("by_country").len(), 1);
    assert_eq!(pl["by_country"][0]["country_code"], "PL");
    assert_eq!(pl["by_country"][0]["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(pl["top_cities"].as_array().expect("top_cities").len(), 1);
    assert_eq!(pl["top_cities"][0]["id"], fixtures.pl_city);
    assert_eq!(
        pl["traffic_classes"],
        serde_json::json!([{"info_traffic": "1-5Gbps", "networks": 1}])
    );

    let de = get_json(&app, &format!("{ANALYTICS}?country=DE"), &jar, IP_FILTERS).await;
    assert_eq!(de["totals"]["cities"], 1);
    assert_eq!(de["totals"]["boundaries"], 0);
    assert_eq!(de["totals"]["facilities"], 1);
    assert_eq!(de["totals"]["ixps"], 0);
    assert_eq!(de["totals"]["operators"], 0);
    assert_eq!(de["totals"]["facility_operators"], 0);
    assert_eq!(de["totals"]["ixp_members"], 0);
    assert_eq!(de["totals"]["declared_ixp_speed_mbps"], 0);
    assert_eq!(de["totals"]["operational_ixp_speed_mbps"], 0);
    assert_eq!(de["totals"]["declared_ixp_port_count"], 0);
    assert_eq!(de["by_country"].as_array().expect("by_country").len(), 1);
    assert_eq!(de["by_country"][0]["country_code"], "DE");
    assert_eq!(de["by_country"][0]["country_name_pl"], "Niemcy");
    assert_eq!(de["top_cities"][0]["id"], fixtures.de_city);
    assert_eq!(de["traffic_classes"], serde_json::json!([]));

    let fr = get_json(&app, &format!("{ANALYTICS}?country=FR"), &jar, IP_FILTERS).await;
    assert_eq!(fr["gated"], false);
    assert_eq!(fr["totals"]["cities"], 0);
    assert_eq!(fr["by_country"], serde_json::json!([]));
    assert_eq!(fr["top_cities"], serde_json::json!([]));
    assert_eq!(fr["traffic_classes"], serde_json::json!([]));

    for uri in [
        format!("{ANALYTICS}?country=POL"),
        format!("{ANALYTICS}?country=P1"),
        format!("{ANALYTICS}?traffic_class=bogus"),
    ] {
        let (status, _error) = get_error(&app, &uri, &jar, IP_FILTERS).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_analytics_gated_true_only_when_all_sources_unavailable(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        IP_GATED,
        "network-analytics-gated-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;

    for key in DATA_SOURCES {
        set_source_gate(&state.db, key, false, "approved").await;
    }
    let gated = get_json(&app, ANALYTICS, &jar, IP_GATED).await;
    assert_no_forbidden_keys(&gated);
    assert_eq!(gated["gated"], true);
    for field in [
        "cities",
        "boundaries",
        "facilities",
        "ixps",
        "operators",
        "facility_operators",
        "ixp_members",
        "declared_ixp_speed_mbps",
        "operational_ixp_speed_mbps",
        "declared_ixp_port_count",
    ] {
        assert_eq!(gated["totals"][field], 0, "{field}");
    }
    assert_eq!(gated["traffic_classes"], serde_json::json!([]));
    assert_eq!(gated["by_country"], serde_json::json!([]));
    assert_eq!(gated["top_cities"], serde_json::json!([]));
    // Source metadata and freshness remain visible with the gate state.
    assert!(
        gated["freshness"].as_array().expect("freshness").len() >= 68,
        "all NETWORK_INFRA + OSM/EMODNET_HA sources stay listed"
    );
    assert_eq!(freshness(&gated, "PEERINGDB")["enabled"], false);
    assert_eq!(freshness(&gated, "PEERINGDB")["data_available"], false);
    assert_eq!(
        freshness(&gated, "TEST_PENDING")["license_status"],
        "pending"
    );
    assert_eq!(by_source(&gated, "GEONAMES")["data_available"], false);

    // An enabled but pending source is still unavailable: gated remains true.
    set_source_gate(&state.db, "GEONAMES", true, "pending").await;
    let pending = get_json(&app, ANALYTICS, &jar, IP_GATED).await;
    assert_eq!(pending["gated"], true);
    assert_eq!(pending["totals"]["cities"], 0);

    // Any approved+enabled source flips gated to false even with no data.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    set_source_gate(&state.db, "WIKIDATA", true, "approved").await;
    let ungated_empty = get_json(&app, ANALYTICS, &jar, IP_GATED).await;
    assert_eq!(ungated_empty["gated"], false);
    assert_eq!(ungated_empty["totals"]["cities"], 0);
    assert_eq!(ungated_empty["totals"]["facilities"], 0);
    assert_eq!(ungated_empty["traffic_classes"], serde_json::json!([]));
    assert_eq!(ungated_empty["by_country"], serde_json::json!([]));
    assert_eq!(ungated_empty["top_cities"], serde_json::json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_analytics_traffic_classes_top_twenty_ordering_and_operator_type_gate(
    pool: PgPool,
) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP_TRAFFIC,
        "network-analytics-traffic-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;

    // Two extra gated NETWORK operators: one raises 1-5Gbps to 2, one adds
    // 100-1000Mbps with 1 network. Non-NETWORK, empty, and pending rows are
    // excluded from the aggregate.
    for (external_id, name, operator_type, traffic, source, active) in [
        (
            "analytics:net:2",
            "Analytics Network Two",
            "NETWORK",
            Some("100-1000Mbps"),
            "GEONAMES",
            true,
        ),
        (
            "analytics:net:3",
            "Analytics Network Three",
            "NETWORK",
            Some("1-5Gbps"),
            "GEONAMES",
            true,
        ),
        (
            "analytics:isp",
            "Analytics ISP",
            "ISP",
            Some("10-20Gbps"),
            "GEONAMES",
            true,
        ),
        (
            "analytics:empty",
            "Analytics Empty Class",
            "NETWORK",
            None,
            "GEONAMES",
            true,
        ),
        (
            "analytics:pending",
            "Analytics Pending Network",
            "NETWORK",
            Some("20-50Gbps"),
            "TEST_PENDING",
            true,
        ),
        (
            "analytics:inactive",
            "Analytics Inactive Network",
            "NETWORK",
            Some("50-100Gbps"),
            "GEONAMES",
            false,
        ),
    ] {
        sqlx::query(
            "INSERT INTO network_operators (
                 source_key, external_id, name, normalized_name, operator_type,
                 country_code, info_traffic, info_types, active
             ) VALUES ($1, $2, $3, lower($3), $4, 'PL', $5, '{}', $6)",
        )
        .bind(source)
        .bind(external_id)
        .bind(name)
        .bind(operator_type)
        .bind(traffic)
        .bind(active)
        .execute(&pool)
        .await
        .expect("insert analytics operator");
    }

    let body = get_json(&app, ANALYTICS, &jar, IP_TRAFFIC).await;
    assert_eq!(
        body["traffic_classes"],
        serde_json::json!([
            {"info_traffic": "1-5Gbps", "networks": 2},
            {"info_traffic": "100-1000Mbps", "networks": 1}
        ])
    );
    assert!(
        body["traffic_classes"]
            .as_array()
            .expect("traffic_classes")
            .len()
            <= 20
    );
    let serialized = serde_json::to_string(&body).expect("serialize");
    for forbidden in ["10-20Gbps", "20-50Gbps", "50-100Gbps"] {
        assert!(
            !serialized.contains(forbidden),
            "excluded class {forbidden} leaked: {serialized}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_analytics_requires_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent_keys, set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.249",
        "network-analytics-consent-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.249";
    let _fixtures = seed(&pool).await;
    set_complete_consent_keys(&state.db, &DATA_SOURCES).await;

    let body = get_json(&app, ANALYTICS, &jar, ip).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["gated"], false);
    assert_eq!(body["totals"]["cities"], 2);
    assert_eq!(body["totals"]["facilities"], 3);
    assert_eq!(body["totals"]["ixps"], 2);
    assert_eq!(body["totals"]["operators"], 3);
    assert_eq!(body["totals"]["declared_ixp_speed_mbps"], 140_000);

    drop_consent_constraint(&state.db).await;
    for variant in 0..3 {
        for key in DATA_SOURCES {
            set_incomplete_consent_variant(&state.db, key, variant).await;
        }
        let body = get_json(&app, ANALYTICS, &jar, ip).await;
        assert_no_forbidden_keys(&body);
        assert_eq!(body["gated"], true, "variant {variant}");
        for field in [
            "cities",
            "boundaries",
            "facilities",
            "ixps",
            "operators",
            "facility_operators",
            "ixp_members",
            "declared_ixp_speed_mbps",
            "operational_ixp_speed_mbps",
            "declared_ixp_port_count",
        ] {
            assert_eq!(body["totals"][field], 0, "{field} variant {variant}");
        }
        assert_eq!(body["traffic_classes"], serde_json::json!([]));
        assert_eq!(body["by_country"], serde_json::json!([]));
        assert_eq!(body["top_cities"], serde_json::json!([]));
        for key in ["GEONAMES", "OSM", "PEERINGDB"] {
            assert_eq!(by_source(&body, key)["data_available"], false, "{key}");
            assert_eq!(freshness(&body, key)["data_available"], false, "{key}");
        }
    }
}
