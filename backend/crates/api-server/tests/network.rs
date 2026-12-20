//! Wave 6 network read API tests (sources, cities, detail, facilities, IXPs,
//! operators).
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network -- --ignored`
//!
//! All fixtures come from `common::network::seed`; every row is inserted with
//! SQL and no upstream network is contacted. The tests cover the read
//! contracts, filters/validation, pagination, city detail lists, and gated
//! declared IXP capacity aggregates.

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network::{
    CITIES, FACILITIES, IXPS, OPERATORS, SOURCES, approx, assert_no_forbidden_keys, get_error,
    get_json, ids, logged_in, seed,
};

const IP_NETWORK: &str = "198.51.100.210";
const ADMIN_USERNAME: &str = "network-functional-admin";
const ADMIN_PASSWORD: &str = "network functional password";

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_sources_list_approved_and_pending_with_counts(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let body = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert!(body["generated_at"].as_str().is_some());

    let keys: Vec<&str> = body["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .map(|source| source["key"].as_str().expect("key"))
        .collect();
    let unique: std::collections::BTreeSet<&str> = keys.iter().copied().collect();
    assert_eq!(unique.len(), keys.len(), "sources have no duplicates");
    let expected_keys: Vec<String> = sqlx::query_scalar(
        "SELECT key FROM source_catalog
         WHERE category = 'NETWORK_INFRA' OR key IN ('OSM', 'EMODNET_HA')
         ORDER BY key ASC",
    )
    .fetch_all(&pool)
    .await
    .expect("expected source keys");
    assert_eq!(
        keys,
        expected_keys.iter().map(String::as_str).collect::<Vec<_>>(),
        "sources list must equal the seeded catalog in key order"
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
        "WORLD_BANK_BANDWIDTH",
    ] {
        assert!(keys.contains(&key), "missing source {key}");
    }

    let source = |key: &str| {
        body["sources"]
            .as_array()
            .expect("sources")
            .iter()
            .find(|source| source["key"] == key)
            .unwrap_or_else(|| panic!("missing source {key}: {body}"))
    };

    let gisco = source("EUROSTAT_GISCO");
    assert_eq!(gisco["category"], "NETWORK_INFRA");
    assert_eq!(gisco["enabled"], true);
    assert_eq!(gisco["license_status"], "approved");
    assert_eq!(gisco["consent_required"], false);
    assert_eq!(gisco["record_count"], 1);
    assert_eq!(gisco["data_available"], true);
    assert_eq!(gisco["data_freshness"], "YEARLY");
    assert!(gisco["license"].as_str().is_some());
    assert!(gisco["attribution"].as_str().is_some());
    assert!(gisco["terms_url"].as_str().is_some());

    let geonames = source("GEONAMES");
    assert_eq!(geonames["record_count"], 2);
    assert_eq!(geonames["data_available"], true);
    assert_eq!(geonames["stale"], false);
    assert!(geonames["last_success_at"].as_str().is_some());

    let osm = source("OSM");
    assert_eq!(osm["category"], "GEOSPATIAL");
    // one boundary, two facilities, one IXP, one operator
    assert_eq!(osm["record_count"], 5);
    assert_eq!(osm["data_available"], true);
    assert_eq!(osm["stale"], false);

    let peeringdb = source("PEERINGDB");
    // one facility, one IXP, two operators
    assert_eq!(peeringdb["record_count"], 4);
    assert_eq!(peeringdb["data_available"], true);
    assert_eq!(peeringdb["stale"], true);
    assert_eq!(
        peeringdb["license"],
        "PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)"
    );

    let pending = source("TEST_PENDING");
    assert_eq!(pending["enabled"], true);
    assert_eq!(pending["license_status"], "pending");
    assert_eq!(pending["record_count"], 5);
    assert_eq!(pending["data_available"], false);
    assert_eq!(pending["stale"], true);

    let ghsl = source("GHSL_UCDB");
    assert_eq!(ghsl["record_count"], 0);
    assert_eq!(ghsl["data_available"], false);
    let wikidata = source("WIKIDATA");
    assert_eq!(wikidata["record_count"], 0);
    assert_eq!(wikidata["data_available"], false);

    let (status, error) = get_error(
        &app,
        &format!("{SOURCES}?as_of=2026-01-01"),
        &jar,
        IP_NETWORK,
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
async fn network_cities_list_filters_pagination_and_validation(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 2, "default Europe active gated cities");
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert_eq!(ids(&body), vec![fixtures.de_city, fixtures.pl_city]);

    let pl = &body["items"][1];
    assert_eq!(pl["id"], fixtures.pl_city);
    assert_eq!(pl["city_key"], "pl:warszawa");
    assert_eq!(pl["name"], "Warszawa");
    assert_eq!(pl["country_code"], "PL");
    assert!(approx(&pl["lat"], 52.2297));
    assert!(approx(&pl["lon"], 21.0122));
    assert_eq!(pl["population"], 1_790_651);
    assert_eq!(pl["population_year"], 2021);
    assert_eq!(pl["timezone"], "Europe/Warsaw");
    assert_eq!(pl["facility_count"], 2);
    assert_eq!(pl["ixp_count"], 2);
    assert_eq!(pl["operator_count"], 3);
    assert_eq!(pl["boundary_count"], 2);
    assert_eq!(pl["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(pl["declared_ixp_port_count"], 2);
    assert_eq!(
        pl["sources"],
        json!(["EUROSTAT_GISCO", "GEONAMES", "OSM", "PEERINGDB"])
    );
    assert_eq!(pl["active"], true);

    let de = &body["items"][0];
    assert_eq!(de["id"], fixtures.de_city);
    assert_eq!(de["country_code"], "DE");
    assert_eq!(de["facility_count"], 1);
    assert_eq!(de["ixp_count"], 0);
    assert_eq!(de["operator_count"], 0);
    assert_eq!(de["boundary_count"], 0);
    assert_eq!(de["declared_ixp_speed_mbps"], 0);
    assert_eq!(de["declared_ixp_port_count"], 0);
    assert_eq!(de["sources"], json!(["GEONAMES", "OSM"]));

    let country_pl = get_json(&app, &format!("{CITIES}?country=PL"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&country_pl), vec![fixtures.pl_city]);
    let country_lower = get_json(&app, &format!("{CITIES}?country=pl"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&country_lower), vec![fixtures.pl_city]);

    let q = get_json(&app, &format!("{CITIES}?q=Warsz"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&q), vec![fixtures.pl_city]);
    let q_escaped = get_json(&app, &format!("{CITIES}?q=%25"), &jar, IP_NETWORK).await;
    assert_eq!(q_escaped["total"], 0, "LIKE wildcards are escaped");

    let bbox = get_json(
        &app,
        &format!("{CITIES}?bbox=20.5,51.8,21.5,52.6"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&bbox), vec![fixtures.pl_city]);

    let has_ixps = get_json(&app, &format!("{CITIES}?has_ixps=true"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&has_ixps), vec![fixtures.pl_city]);
    let no_ixps = get_json(&app, &format!("{CITIES}?has_ixps=false"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&no_ixps), vec![fixtures.de_city]);
    let has_facilities = get_json(
        &app,
        &format!("{CITIES}?has_facilities=true"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(has_facilities["total"], 2);
    let no_facilities = get_json(
        &app,
        &format!("{CITIES}?has_facilities=false"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(no_facilities["total"], 0);

    let operator = get_json(
        &app,
        &format!("{CITIES}?operator=Test%20Network"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&operator), vec![fixtures.pl_city]);
    let osm_operator = get_json(
        &app,
        &format!("{CITIES}?operator=osm%20operator"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&osm_operator), vec![fixtures.pl_city]);

    let min_population = get_json(
        &app,
        &format!("{CITIES}?min_population=2000000"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&min_population), vec![fixtures.de_city]);
    let min_zero = get_json(
        &app,
        &format!("{CITIES}?min_population=0"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(min_zero["total"], 2);

    let traffic = get_json(
        &app,
        &format!("{CITIES}?traffic_class=1-5Gbps"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&traffic), vec![fixtures.pl_city]);
    let traffic_other = get_json(
        &app,
        &format!("{CITIES}?traffic_class=20-50Gbps"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        traffic_other["total"], 0,
        "pending operator is source-gated out"
    );

    let page = get_json(
        &app,
        &format!("{CITIES}?limit=1&offset=1"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![fixtures.pl_city]);

    let clamped_low = get_json(&app, &format!("{CITIES}?limit=0"), &jar, IP_NETWORK).await;
    assert_eq!(clamped_low["limit"], 1);
    let clamped_high = get_json(&app, &format!("{CITIES}?limit=500"), &jar, IP_NETWORK).await;
    assert_eq!(clamped_high["limit"], 200);

    for uri in [
        format!("{CITIES}?country=POL"),
        format!("{CITIES}?country=P1"),
        format!("{CITIES}?bbox=1,2,3"),
        format!("{CITIES}?min_population=-1"),
        format!("{CITIES}?traffic_class=bogus"),
        format!("{CITIES}?offset=-1"),
        format!("{CITIES}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
    }
    let (_, error) = get_error(
        &app,
        &format!("{CITIES}?traffic_class=bogus"),
        &jar,
        IP_NETWORK,
    )
    .await;
    let message = error["error"]["message"].as_str().expect("message");
    assert!(message.contains("1-5Gbps"), "{message}");
    let (_, as_of_error) = get_error(
        &app,
        &format!("{CITIES}?as_of=2026-01-01"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        as_of_error["error"]["message"],
        "as_of is not supported for current data"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_city_detail_lists_boundaries_network_objects_and_aggregates(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let detail = get_json(
        &app,
        &format!("{CITIES}/{}", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_no_forbidden_keys(&detail);

    let city = &detail["city"];
    assert_eq!(city["id"], fixtures.pl_city);
    assert_eq!(city["facility_count"], 2);
    assert_eq!(city["ixp_count"], 2);
    assert_eq!(city["operator_count"], 3);
    assert_eq!(city["boundary_count"], 2);
    assert_eq!(city["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(city["declared_ixp_port_count"], 2);
    assert_eq!(
        detail["sources"],
        json!(["EUROSTAT_GISCO", "GEONAMES", "OSM", "PEERINGDB"])
    );

    let boundaries = detail["boundaries"].as_array().expect("boundaries");
    assert_eq!(boundaries.len(), 2);
    assert_eq!(boundaries[0]["name"], "Warszawa GISCO");
    assert_eq!(boundaries[1]["name"], "Warszawa OSM");
    let gisco = &boundaries[0];
    assert_eq!(gisco["boundary_type"], "URBAN_AREA");
    assert_eq!(gisco["country_code"], "PL");
    assert_eq!(gisco["nuts_code"], "PL91");
    assert_eq!(gisco["lau_code"], "PL911");
    assert_eq!(gisco["teryt_code"], "1465011");
    assert_eq!(gisco["population"], 1_790_651);
    assert!(approx(&gisco["area_km2"], 517.03));
    assert_eq!(gisco["source_key"], "EUROSTAT_GISCO");
    assert!(gisco["id"].as_i64().is_some());
    let osm_boundary = &boundaries[1];
    assert_eq!(osm_boundary["boundary_type"], "ADMIN");
    assert_eq!(osm_boundary["admin_code"], "PL-MZ");
    assert_eq!(osm_boundary["source_key"], "OSM");

    let facilities = detail["facilities"].as_array().expect("facilities");
    assert_eq!(facilities.len(), 2);
    assert_eq!(facilities[0]["name"], "OSM Facility Alpha");
    assert_eq!(facilities[1]["name"], "PeeringDB Facility Beta");
    assert_eq!(facilities[0]["operator_name"], "OSM Operator");
    assert_eq!(facilities[0]["declared_ixp_speed_mbps"], 0);
    assert_eq!(facilities[0]["operational_ixp_speed_mbps"], 0);
    assert_eq!(facilities[0]["declared_ixp_port_count"], 0);
    assert_eq!(facilities[1]["operator_name"], "Test Org");
    assert_eq!(facilities[1]["city_id"], fixtures.pl_city);
    assert_eq!(facilities[1]["city_name"], "Warszawa");
    assert_eq!(facilities[1]["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(facilities[1]["operational_ixp_speed_mbps"], 100_000);
    assert_eq!(facilities[1]["declared_ixp_port_count"], 2);
    assert!(approx(&facilities[1]["lat"], 52.24));
    assert!(approx(&facilities[1]["lon"], 21.05));

    let ixps = detail["ixps"].as_array().expect("ixps");
    assert_eq!(ixps.len(), 2);
    assert_eq!(ixps[0]["name"], "OSM IXP Alpha");
    assert_eq!(ixps[1]["name"], "PeeringDB IXP Beta");
    for ixp in ixps {
        assert_eq!(ixp["location_precision"], "CITY");
        assert_eq!(ixp["city_id"], fixtures.pl_city);
        assert_eq!(ixp["city_name"], "Warszawa");
        assert!(approx(&ixp["lat"], 52.2297));
        assert!(approx(&ixp["lon"], 21.0122));
    }
    assert_eq!(ixps[0]["declared_speed_mbps"], 0);
    assert_eq!(ixps[0]["operational_speed_mbps"], 0);
    assert_eq!(ixps[0]["declared_port_count"], 0);
    assert_eq!(ixps[0]["operational_port_count"], 0);
    assert_eq!(ixps[0]["rs_peer_port_count"], 0);
    let peeringdb_ixp = &ixps[1];
    assert_eq!(peeringdb_ixp["operator_name"], "Test Org");
    assert_eq!(peeringdb_ixp["net_count"], 12);
    assert_eq!(peeringdb_ixp["fac_count"], 3);
    assert_eq!(peeringdb_ixp["declared_speed_mbps"], 140_000);
    assert_eq!(peeringdb_ixp["operational_speed_mbps"], 100_000);
    assert_eq!(peeringdb_ixp["declared_port_count"], 2);
    assert_eq!(peeringdb_ixp["operational_port_count"], 1);
    assert_eq!(peeringdb_ixp["rs_peer_port_count"], 1);

    let operators = detail["operators"].as_array().expect("operators");
    assert_eq!(operators.len(), 3);
    assert_eq!(operators[0]["name"], "OSM Operator");
    assert_eq!(operators[1]["name"], "Test Network");
    assert_eq!(operators[2]["name"], "Test Org");
    let net = &operators[1];
    assert_eq!(net["asn"], 64_500);
    assert_eq!(net["operator_type"], "NETWORK");
    assert_eq!(net["country_code"], "PL");
    assert_eq!(net["info_traffic"], "1-5Gbps");
    assert_eq!(net["info_scope"], "Europe");
    assert_eq!(net["info_types"], json!(["NSP", "Content"]));
    assert_eq!(net["info_prefixes4"], 100);
    assert_eq!(net["info_prefixes6"], 20);
    assert_eq!(net["facility_count"], 1);
    assert_eq!(net["ixp_count"], 1);
    assert_eq!(net["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(net["source_key"], "PEERINGDB");
    let org = &operators[2];
    assert_eq!(org["operator_type"], "OTHER");
    assert_eq!(org["facility_count"], 1);
    assert_eq!(org["ixp_count"], 1);
    assert_eq!(org["declared_ixp_speed_mbps"], 0, "inactive member ignored");
    assert_eq!(org["info_traffic"], Value::Null);
    assert_eq!(org["info_types"], json!([]));

    // Inactive, pending and unknown cities are 404 not_found.
    for id in [fixtures.inactive_city, fixtures.pending_city, 999_999] {
        let (status, error) = get_error(&app, &format!("{CITIES}/{id}"), &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "city {id}");
        assert_eq!(error["error"]["code"], "not_found");
    }

    let (status, error) = get_error(
        &app,
        &format!("{CITIES}/{}?as_of=2026-01-01", fixtures.pl_city),
        &jar,
        IP_NETWORK,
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
async fn network_facilities_filters_enums_pagination_and_aggregates(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    let names: Vec<&str> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name"))
        .collect();
    assert_eq!(
        names,
        vec![
            "No Location Facility",
            "OSM Facility Alpha",
            "PeeringDB Facility Beta"
        ]
    );

    let no_location = &body["items"][0];
    assert_eq!(no_location["country_code"], "DE");
    assert_eq!(no_location["status"], "PLANNED");
    assert_eq!(no_location["location_precision"], "UNKNOWN");
    assert_eq!(no_location["lat"], Value::Null);
    assert_eq!(no_location["lon"], Value::Null);
    assert_eq!(no_location["operator_name"], Value::Null);
    assert_eq!(no_location["city_name"], "Berlin");

    let osm_facility = &body["items"][1];
    assert_eq!(osm_facility["source_key"], "OSM");
    assert_eq!(osm_facility["operator_name"], "OSM Operator");
    assert_eq!(osm_facility["city_id"], fixtures.pl_city);
    assert_eq!(osm_facility["city_name"], "Warszawa");
    assert_eq!(osm_facility["country_code"], "PL");
    assert_eq!(osm_facility["facility_type"], "DATACENTER");
    assert_eq!(osm_facility["status"], "ACTIVE");
    assert_eq!(osm_facility["location_precision"], "EXACT_PUBLIC");
    assert!(approx(&osm_facility["lat"], 52.23));
    assert!(approx(&osm_facility["lon"], 21.02));
    assert_eq!(osm_facility["net_count"], 3);
    assert_eq!(osm_facility["ix_count"], 1);
    assert_eq!(osm_facility["carrier_count"], 2);
    assert_eq!(osm_facility["declared_ixp_speed_mbps"], 0);
    assert_eq!(osm_facility["operational_ixp_speed_mbps"], 0);
    assert_eq!(osm_facility["declared_ixp_port_count"], 0);
    assert!(osm_facility["fetched_at"].as_str().is_some());

    let peeringdb = &body["items"][2];
    assert_eq!(peeringdb["source_key"], "PEERINGDB");
    assert_eq!(peeringdb["operator_name"], "Test Org");
    assert_eq!(peeringdb["facility_type"], "COLOCATION");
    assert_eq!(peeringdb["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(peeringdb["operational_ixp_speed_mbps"], 100_000);
    assert_eq!(peeringdb["declared_ixp_port_count"], 2);

    let check_ids = |uri: String, expected: Vec<i64>| {
        let app = app.clone();
        let jar = jar.clone();
        async move {
            let body = get_json(&app, &uri, &jar, IP_NETWORK).await;
            assert_eq!(ids(&body), expected, "{uri}");
        }
    };
    check_ids(
        format!("{FACILITIES}?country=PL"),
        vec![
            body["items"][1]["id"].as_i64().unwrap(),
            body["items"][2]["id"].as_i64().unwrap(),
        ],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?city_id={}", fixtures.de_city),
        vec![body["items"][0]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?operator=test%20org"),
        vec![body["items"][2]["id"].as_i64().unwrap()],
    )
    .await;
    let relation_operator = get_json(
        &app,
        &format!("{FACILITIES}?operator=test%20network"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        ids(&relation_operator),
        vec![body["items"][2]["id"].as_i64().unwrap()],
        "relation operator filter matches the facility"
    );
    assert_eq!(
        relation_operator["items"][0]["operator_name"], "Test Org",
        "display keeps the direct owner while relation operator filtering is broader"
    );
    check_ids(
        format!("{FACILITIES}?type=DATACENTER"),
        vec![body["items"][1]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?status=PLANNED"),
        vec![body["items"][0]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?source=PEERINGDB"),
        vec![body["items"][2]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?q=alpha"),
        vec![body["items"][1]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?q=berlin"),
        vec![body["items"][0]["id"].as_i64().unwrap()],
    )
    .await;
    let bbox = get_json(
        &app,
        &format!("{FACILITIES}?bbox=20.5,51.8,21.5,52.6"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(bbox["total"], 2, "Berlin facility has no location");
    let empty_bbox = get_json(
        &app,
        &format!("{FACILITIES}?bbox=13.0,52.0,14.0,53.0"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        empty_bbox["total"], 0,
        "locationless facility never matches bbox"
    );

    let page = get_json(
        &app,
        &format!("{FACILITIES}?limit=1&offset=1"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![body["items"][1]["id"].as_i64().unwrap()]);

    for uri in [
        format!("{FACILITIES}?type=WAREHOUSE"),
        format!("{FACILITIES}?status=OFFLINE"),
        format!("{FACILITIES}?country=DEU"),
        format!("{FACILITIES}?bbox=1,2,3"),
        format!("{FACILITIES}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
    }
    let (_, error) = get_error(
        &app,
        &format!("{FACILITIES}?type=WAREHOUSE"),
        &jar,
        IP_NETWORK,
    )
    .await;
    let message = error["error"]["message"].as_str().expect("message");
    assert!(
        message.contains("DATACENTER") && message.contains("COLOCATION"),
        "{message}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_ixps_location_capacity_filters_and_validation(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 2);
    let names: Vec<&str> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["OSM IXP Alpha", "PeeringDB IXP Beta"]);

    let osm_ixp = &body["items"][0];
    assert_eq!(osm_ixp["operator_name"], "OSM Operator");
    assert_eq!(osm_ixp["city_id"], fixtures.pl_city);
    assert_eq!(osm_ixp["city_name"], "Warszawa");
    assert_eq!(osm_ixp["country_code"], "PL");
    assert_eq!(osm_ixp["status"], "ACTIVE");
    assert_eq!(osm_ixp["location_precision"], "CITY");
    assert!(approx(&osm_ixp["lat"], 52.2297));
    assert!(approx(&osm_ixp["lon"], 21.0122));
    assert_eq!(osm_ixp["declared_speed_mbps"], 0);
    assert_eq!(osm_ixp["operational_speed_mbps"], 0);
    assert_eq!(osm_ixp["declared_port_count"], 0);
    assert_eq!(osm_ixp["operational_port_count"], 0);
    assert_eq!(osm_ixp["rs_peer_port_count"], 0);

    let peeringdb = &body["items"][1];
    assert_eq!(peeringdb["source_key"], "PEERINGDB");
    assert_eq!(peeringdb["operator_name"], "Test Org");
    assert_eq!(peeringdb["location_precision"], "CITY");
    assert!(approx(&peeringdb["lat"], 52.2297));
    assert!(approx(&peeringdb["lon"], 21.0122));
    assert_eq!(peeringdb["net_count"], 12);
    assert_eq!(peeringdb["fac_count"], 3);
    assert_eq!(peeringdb["declared_speed_mbps"], 140_000);
    assert_eq!(peeringdb["operational_speed_mbps"], 100_000);
    assert_eq!(peeringdb["declared_port_count"], 2);
    assert_eq!(peeringdb["operational_port_count"], 1);
    assert_eq!(peeringdb["rs_peer_port_count"], 1);
    assert!(peeringdb["fetched_at"].as_str().is_some());

    let check_ids = |uri: String, expected: Vec<i64>| {
        let app = app.clone();
        let jar = jar.clone();
        async move {
            let body = get_json(&app, &uri, &jar, IP_NETWORK).await;
            assert_eq!(ids(&body), expected, "{uri}");
        }
    };
    let osm_id = osm_ixp["id"].as_i64().unwrap();
    let pd_id = peeringdb["id"].as_i64().unwrap();
    check_ids(format!("{IXPS}?country=PL"), vec![osm_id, pd_id]).await;
    check_ids(format!("{IXPS}?country=DE"), vec![]).await;
    check_ids(
        format!("{IXPS}?city_id={}", fixtures.pl_city),
        vec![osm_id, pd_id],
    )
    .await;
    check_ids(format!("{IXPS}?operator=test%20org"), vec![pd_id]).await;
    check_ids(format!("{IXPS}?operator=test%20network"), vec![pd_id]).await;
    let relation_operator = get_json(
        &app,
        &format!("{IXPS}?operator=test%20network"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        relation_operator["items"][0]["operator_name"], "Test Org",
        "IXP display keeps the direct owner while member-operator filtering is broader"
    );
    check_ids(format!("{IXPS}?operator=osm%20operator"), vec![osm_id]).await;
    check_ids(format!("{IXPS}?status=ACTIVE"), vec![osm_id, pd_id]).await;
    check_ids(format!("{IXPS}?status=PLANNED"), vec![]).await;
    check_ids(format!("{IXPS}?source=PEERINGDB"), vec![pd_id]).await;
    check_ids(format!("{IXPS}?source=OSM"), vec![osm_id]).await;
    check_ids(format!("{IXPS}?q=beta"), vec![pd_id]).await;
    let bbox = get_json(
        &app,
        &format!("{IXPS}?bbox=20.5,51.8,21.5,52.6"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        ids(&bbox),
        vec![osm_id, pd_id],
        "bbox matches city-derived IXP location"
    );
    let berlin_bbox = get_json(
        &app,
        &format!("{IXPS}?bbox=13.0,52.0,14.0,53.0"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(berlin_bbox["total"], 0);

    let page = get_json(&app, &format!("{IXPS}?limit=1&offset=1"), &jar, IP_NETWORK).await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![pd_id]);

    for uri in [
        format!("{IXPS}?status=OFFLINE"),
        format!("{IXPS}?country=P"),
        format!("{IXPS}?bbox=1,2,3"),
        format!("{IXPS}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
    }
    let (_, error) = get_error(&app, &format!("{IXPS}?status=OFFLINE"), &jar, IP_NETWORK).await;
    let message = error["error"]["message"].as_str().expect("message");
    assert!(
        message.contains("ACTIVE") && message.contains("DECOMMISSIONED"),
        "{message}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_operators_info_filters_and_validation(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP_NETWORK, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, OPERATORS, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 3);
    let names: Vec<&str> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["OSM Operator", "Test Network", "Test Org"]);

    let net = &body["items"][1];
    assert_eq!(net["asn"], 64_500);
    assert_eq!(net["operator_type"], "NETWORK");
    assert_eq!(net["country_code"], "PL");
    assert_eq!(net["info_traffic"], "1-5Gbps");
    assert_eq!(net["info_scope"], "Europe");
    assert_eq!(net["info_types"], json!(["NSP", "Content"]));
    assert_eq!(net["info_prefixes4"], 100);
    assert_eq!(net["info_prefixes6"], 20);
    assert_eq!(net["facility_count"], 1);
    assert_eq!(net["ixp_count"], 1);
    assert_eq!(net["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(net["source_key"], "PEERINGDB");

    let osm = &body["items"][0];
    assert_eq!(osm["asn"], 65_001);
    assert_eq!(osm["operator_type"], "ISP");
    assert_eq!(osm["info_traffic"], Value::Null);
    assert_eq!(osm["info_types"], json!([]));
    assert_eq!(osm["facility_count"], 1);
    assert_eq!(osm["ixp_count"], 1);
    assert_eq!(osm["declared_ixp_speed_mbps"], 0);

    let org = &body["items"][2];
    assert_eq!(org["asn"], Value::Null);
    assert_eq!(org["operator_type"], "OTHER");
    assert_eq!(org["facility_count"], 1);
    assert_eq!(org["ixp_count"], 1);
    assert_eq!(org["declared_ixp_speed_mbps"], 0);

    let check_ids = |uri: String, expected: Vec<i64>| {
        let app = app.clone();
        let jar = jar.clone();
        async move {
            let body = get_json(&app, &uri, &jar, IP_NETWORK).await;
            assert_eq!(ids(&body), expected, "{uri}");
        }
    };
    let osm_id = osm["id"].as_i64().unwrap();
    let net_id = net["id"].as_i64().unwrap();
    let org_id = org["id"].as_i64().unwrap();
    check_ids(
        format!("{OPERATORS}?country=PL"),
        vec![osm_id, net_id, org_id],
    )
    .await;
    check_ids(format!("{OPERATORS}?operator_type=NETWORK"), vec![net_id]).await;
    check_ids(format!("{OPERATORS}?operator_type=OTHER"), vec![org_id]).await;
    check_ids(format!("{OPERATORS}?traffic_class=1-5Gbps"), vec![net_id]).await;
    check_ids(format!("{OPERATORS}?scope=Europe"), vec![net_id]).await;
    check_ids(format!("{OPERATORS}?q=network"), vec![net_id]).await;
    check_ids(
        format!("{OPERATORS}?city_id={}", fixtures.pl_city),
        vec![osm_id, net_id, org_id],
    )
    .await;
    check_ids(format!("{OPERATORS}?city_id={}", fixtures.de_city), vec![]).await;

    let page = get_json(
        &app,
        &format!("{OPERATORS}?limit=1&offset=1"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![net_id]);

    for uri in [
        format!("{OPERATORS}?operator_type=BOGUS"),
        format!("{OPERATORS}?traffic_class=bogus"),
        format!("{OPERATORS}?scope=Mars"),
        format!("{OPERATORS}?country=PLX"),
        format!("{OPERATORS}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
    }
    let (_, error) = get_error(
        &app,
        &format!("{OPERATORS}?operator_type=BOGUS"),
        &jar,
        IP_NETWORK,
    )
    .await;
    let message = error["error"]["message"].as_str().expect("message");
    assert!(
        message.contains("FACILITY_OPERATOR") && message.contains("CARRIER"),
        "{message}"
    );
}
