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
use common::network_routes::set_source_gate;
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

async fn expected_source_keys(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT key FROM source_catalog
         WHERE category = 'NETWORK_INFRA' OR key IN ('OSM', 'EMODNET_HA')
         ORDER BY key ASC",
    )
    .fetch_all(pool)
    .await
    .expect("expected source keys")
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
    let expected_keys = expected_source_keys(&pool).await;
    assert_eq!(
        by_source_keys,
        expected_keys.iter().map(String::as_str).collect::<Vec<_>>(),
        "by_source must list every seeded network catalog source in key order"
    );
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

    // `traffic_class` is additive: it narrows only traffic_classes, leaving
    // totals, by_country and top_cities unchanged.
    let filtered = get_json(
        &app,
        &format!("{ANALYTICS}?traffic_class=1-5Gbps"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(
        filtered["traffic_classes"],
        serde_json::json!([{"info_traffic": "1-5Gbps", "networks": 1}])
    );
    assert_eq!(filtered["totals"]["cities"], 2);
    assert_eq!(filtered["totals"]["facilities"], 3);
    assert_eq!(
        filtered["by_country"].as_array().expect("by_country").len(),
        2
    );
    assert_eq!(
        filtered["top_cities"].as_array().expect("top_cities").len(),
        2
    );
    let filtered_empty = get_json(
        &app,
        &format!("{ANALYTICS}?traffic_class=10-20Gbps"),
        &jar,
        IP_FILTERS,
    )
    .await;
    assert_eq!(filtered_empty["traffic_classes"], serde_json::json!([]));
    assert_eq!(filtered_empty["totals"]["cities"], 2);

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
    let freshness_keys: Vec<String> = gated["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .map(|row| row["key"].as_str().expect("key").to_string())
        .collect();
    assert_eq!(
        freshness_keys,
        expected_source_keys(&pool).await,
        "all NETWORK_INFRA + OSM/EMODNET_HA sources stay listed in key order"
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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_analytics_traffic_classes_and_top_cities_cover_full_allowlist_and_limit(
    pool: PgPool,
) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP_TRAFFIC,
        "network-analytics-overflow-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;

    // Seed one NETWORK operator for every valid PeeringDB traffic class. The
    // schema allowlist caps distinct classes at 18 (< the query LIMIT 20), so
    // this exercises full-allowlist coverage and ordering over >20 seeded
    // operators/classes instead of triggering a synthetic overflow class.
    let traffic_classes = [
        "0-20Mbps",
        "20-100Mbps",
        "100-1000Mbps",
        "1-5Gbps",
        "5-10Gbps",
        "10-20Gbps",
        "20-50Gbps",
        "50-100Gbps",
        "100-200Gbps",
        "200-300Gbps",
        "300-500Gbps",
        "500-1000Gbps",
        "1-5Tbps",
        "5-10Tbps",
        "10-20Tbps",
        "20-50Tbps",
        "50-100Tbps",
        "100+Tbps",
    ];
    for (index, traffic) in traffic_classes.iter().enumerate() {
        sqlx::query(
            "INSERT INTO network_operators (
                 source_key, external_id, name, normalized_name, operator_type,
                 country_code, info_traffic, info_types, active
             ) VALUES (
                 'GEONAMES', $1, $2, lower($2), 'NETWORK', 'PL', $3, '{}', true
             )",
        )
        .bind(format!("analytics:class:{index}"))
        .bind(format!("Analytics Class Network {index}"))
        .bind(*traffic)
        .execute(&pool)
        .await
        .expect("insert traffic class operator");
    }

    // Seed 25 extra cities whose facility counts are strictly unique and high
    // enough that the deterministic top-20 limit excludes the base cities.
    let mut extra_city_ids = Vec::new();
    for g in 1..=25 {
        let city_id: i64 = sqlx::query_scalar(
            "INSERT INTO network_cities (
                 country_code, city_key, name, normalized_name, location,
                 population, population_year, timezone, source_key, external_id, active
             ) VALUES (
                 'PL', $1, $2, lower($2),
                 ST_SetSRID(ST_MakePoint(20.0 + $3, 51.0), 4326)::geography,
                 100000, 2021, 'Europe/Warsaw', 'GEONAMES', $4, true
             ) RETURNING id",
        )
        .bind(format!("overflow:city:{g}"))
        .bind(format!("Overflow City {g}"))
        .bind(f64::from(g) * 0.001)
        .bind(format!("overflow-city-{g}"))
        .fetch_one(&pool)
        .await
        .expect("insert overflow city");
        sqlx::query(
            "INSERT INTO network_facilities (
                 source_key, external_id, name, city_id, city_name, country_code,
                 facility_type, location_precision, status, active
             )
             SELECT 'OSM', 'overflow:fac:' || $1 || ':' || f,
                    'Overflow Facility ' || $1 || '-' || f, $1, 'Overflow', 'PL',
                    'DATACENTER', 'UNKNOWN', 'ACTIVE', true
             FROM generate_series(1, $2) AS f",
        )
        .bind(city_id)
        .bind(g + 5)
        .execute(&pool)
        .await
        .expect("insert overflow city facilities");
        extra_city_ids.push(city_id);
    }

    let body = get_json(&app, ANALYTICS, &jar, IP_TRAFFIC).await;
    assert_no_forbidden_keys(&body);
    let traffic = body["traffic_classes"].as_array().expect("traffic_classes");
    assert_eq!(traffic.len(), 18, "all valid classes fit within LIMIT 20");
    assert_eq!(traffic[0]["info_traffic"], "1-5Gbps");
    assert_eq!(traffic[0]["networks"], 2);
    let returned_classes: Vec<&str> = traffic
        .iter()
        .map(|row| row["info_traffic"].as_str().expect("class"))
        .collect();
    let mut returned_set = returned_classes.clone();
    returned_set.sort_unstable();
    let mut expected_set = traffic_classes.to_vec();
    expected_set.sort_unstable();
    assert_eq!(
        returned_set, expected_set,
        "every valid traffic class returned"
    );
    assert!(
        traffic[1..].iter().all(|row| row["networks"] == 1),
        "tied classes have one network each"
    );
    // Ordering under the DB collation matches the analytics query ordering.
    let expected_order: Vec<String> = sqlx::query_scalar(
        "SELECT info_traffic
         FROM network_operators
         WHERE source_key IN ('GEONAMES', 'PEERINGDB') AND active
           AND operator_type = 'NETWORK'
           AND info_traffic IS NOT NULL AND btrim(info_traffic) <> ''
         GROUP BY info_traffic
         ORDER BY count(*) DESC, info_traffic ASC
         LIMIT 20",
    )
    .fetch_all(&pool)
    .await
    .expect("expected traffic class order");
    assert_eq!(
        returned_classes,
        expected_order
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );

    let top_cities = body["top_cities"].as_array().expect("top_cities");
    assert_eq!(top_cities.len(), 20, "top_cities LIMIT 20");
    let expected_ids: Vec<i64> = (1..=25)
        .rev()
        .take(20)
        .map(|g| extra_city_ids[g - 1])
        .collect();
    let returned_ids: Vec<i64> = top_cities
        .iter()
        .map(|city| city["id"].as_i64().expect("city id"))
        .collect();
    assert_eq!(returned_ids, expected_ids);
}
