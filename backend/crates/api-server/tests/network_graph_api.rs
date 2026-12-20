//! Wave 7 multi-hop network graph path search and resilience simulation API
//! tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_graph_api -- --ignored`

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_graph::{
    PATHS, PATHS_NOTICE, RESILIENCE, RESILIENCE_NOTICE, assert_no_graph_forbidden, get, get_error,
    get_json, insert_city, insert_route, insert_segment, logged_in, seed,
};
use common::{CookieJar, body_json};

const IP: &str = "198.51.100.230";
const ADMIN_PASSWORD: &str = "network graph api password";

const SEARCH_KEYS: [&str; 7] = [
    "from_city_id",
    "gated",
    "generated_at",
    "logical_notice",
    "max_hops",
    "paths",
    "to_city_id",
];

const PATH_KEYS: [&str; 7] = [
    "bottleneck_capacity_gbps",
    "complete_capacity",
    "has_approximate_segment",
    "hops",
    "segments",
    "source_keys",
    "total_length_km",
];

const SEGMENT_KEYS: [&str; 18] = [
    "capacity_gbps",
    "fiber_pairs",
    "from_city_id",
    "from_country_code",
    "from_landing_id",
    "from_name",
    "geometry",
    "geometry_kind",
    "is_approximate",
    "length_km",
    "route_id",
    "route_name",
    "route_type",
    "segment_id",
    "to_city_id",
    "to_country_code",
    "to_landing_id",
    "to_name",
];

const RESILIENCE_KEYS: [&str; 8] = [
    "affected_routes",
    "after",
    "before",
    "gated",
    "generated_at",
    "isolated_cities",
    "logical_notice",
    "removed",
];

const REMOVED_KEYS: [&str; 3] = ["id_code", "kind", "name"];
const BEFORE_KEYS: [&str; 3] = ["connected_pairs", "landings", "routes"];
const AFTER_KEYS: [&str; 4] = ["affected_landings", "affected_routes", "landings", "routes"];
const AFFECTED_ROUTE_KEYS: [&str; 3] = ["name", "reason", "route_id"];
const ISOLATED_CITY_KEYS: [&str; 3] = ["city_id", "city_name", "country_code"];

fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-4)
}

fn assert_keys(value: &Value, expected: &[&str]) {
    let mut actual: Vec<&str> = value
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    actual.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected, "unexpected keys in {value}");
}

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

fn paths_array(body: &Value) -> &[Value] {
    body["paths"].as_array().expect("paths array")
}

fn path_segment_ids(path: &Value) -> Vec<i64> {
    path["segments"]
        .as_array()
        .expect("segments")
        .iter()
        .map(|segment| segment["segment_id"].as_i64().expect("segment_id"))
        .collect()
}

fn path_route_ids(path: &Value) -> Vec<i64> {
    path["segments"]
        .as_array()
        .expect("segments")
        .iter()
        .map(|segment| segment["route_id"].as_i64().expect("route_id"))
        .collect()
}

fn assert_path_shape(path: &Value) {
    assert_keys(path, &PATH_KEYS);
    let segments = path["segments"].as_array().expect("segments");
    assert_eq!(path["hops"].as_i64(), Some(segments.len() as i64));
    assert!(!segments.is_empty());
    for segment in segments {
        assert_keys(segment, &SEGMENT_KEYS);
        let geometry = &segment["geometry"];
        assert_eq!(geometry["type"], "LineString", "{segment}");
        let coordinates = geometry["coordinates"].as_array().expect("coordinates");
        assert!(coordinates.len() >= 2, "{segment}");
        for point in coordinates {
            let pair = point.as_array().expect("coordinate pair");
            assert_eq!(pair.len(), 2);
            assert!(pair[0].as_f64().is_some());
            assert!(pair[1].as_f64().is_some());
        }
    }
    let source_keys = path["source_keys"].as_array().expect("source_keys");
    let strings: Vec<&str> = source_keys
        .iter()
        .map(|value| value.as_str().expect("source key"))
        .collect();
    let mut sorted = strings.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(strings, sorted, "source_keys must be sorted distinct");
    assert!(!strings.is_empty());
}

fn assert_no_hidden_graph_content(body: &Value) {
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
            "hidden graph content {hidden} leaked: {serialized}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn graph_endpoints_require_auth_reject_as_of_and_validate_inputs(pool: PgPool) {
    let state = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = CookieJar::default();

    let fixtures = seed(&pool).await;
    let valid_paths = paths_uri(fixtures.city_a, fixtures.city_d, "");
    let gated_uri = resilience_uri("fail_country=PL");

    for uri in [valid_paths.as_str(), gated_uri.as_str()] {
        let response = get(&app, uri, &anonymous, IP).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }

    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-graph-api-validate-admin",
        ADMIN_PASSWORD,
    )
    .await;

    for uri in [valid_paths.as_str(), gated_uri.as_str()] {
        let response = get(&app, uri, &jar, IP).await;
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
        assert_no_graph_forbidden(&body);
        if uri == valid_paths {
            assert_keys(&body, &SEARCH_KEYS);
            assert_eq!(body["logical_notice"], PATHS_NOTICE);
            for path in paths_array(&body) {
                assert_path_shape(path);
            }
        } else {
            assert_keys(&body, &RESILIENCE_KEYS);
            assert_keys(&body["removed"], &REMOVED_KEYS);
            assert_keys(&body["before"], &BEFORE_KEYS);
            assert_keys(&body["after"], &AFTER_KEYS);
            assert_eq!(body["logical_notice"], RESILIENCE_NOTICE);
            for route in body["affected_routes"].as_array().expect("affected") {
                assert_keys(route, &AFFECTED_ROUTE_KEYS);
            }
            for city in body["isolated_cities"].as_array().expect("isolated") {
                assert_keys(city, &ISOLATED_CITY_KEYS);
            }
        }
    }

    for uri in [
        format!("{valid_paths}&as_of=2026-12-01"),
        format!("{gated_uri}&as_of=2026-12-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{uri}"
        );
    }

    let repeated_20 = vec!["PL"; 21].join(",");
    let repeated_countries = vec!["PL"; 21].join("&avoid_country=");
    let mut invalid_path_uris = vec![
        format!("{PATHS}?to_city_id={}", fixtures.city_d),
        format!("{PATHS}?from_city_id={}", fixtures.city_a),
        paths_uri(0, fixtures.city_d, ""),
        paths_uri(-1, fixtures.city_d, ""),
        format!("{PATHS}?from_city_id=x&to_city_id={}", fixtures.city_d),
        paths_uri(fixtures.city_a, 0, ""),
        paths_uri(fixtures.city_a, fixtures.city_a, ""),
        paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=0"),
        paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=7"),
        paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=abc"),
        paths_uri(fixtures.city_a, fixtures.city_d, "limit=0"),
        paths_uri(fixtures.city_a, fixtures.city_d, "limit=11"),
        paths_uri(fixtures.city_a, fixtures.city_d, "offset=-1"),
        paths_uri(fixtures.city_a, fixtures.city_d, "offset=abc"),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_country=P"),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_country=POL"),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_country=P1"),
        paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!("avoid_country={repeated_20}"),
        ),
        paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!("avoid_country={repeated_countries}"),
        ),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_route_id=0"),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_route_id=-1"),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_route_id=abc"),
        paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!(
                "avoid_route_id={}",
                (1..=21)
                    .map(|id| id.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        ),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_landing_id=0"),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_landing_id=-1"),
        paths_uri(fixtures.city_a, fixtures.city_d, "avoid_landing_id=abc"),
        paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!(
                "avoid_landing_id={}",
                (1..=21)
                    .map(|id| id.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        ),
        paths_uri(fixtures.pending_city, fixtures.city_a, ""),
        paths_uri(fixtures.city_a, fixtures.pending_city, ""),
        paths_uri(fixtures.inactive_city, fixtures.city_a, ""),
        paths_uri(fixtures.city_a, 999_999, ""),
    ];
    invalid_path_uris.retain(|uri| !uri.is_empty());

    for uri in invalid_path_uris {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        assert_eq!(error["error"]["code"], "bad_request", "{uri}: {error}");
    }

    for query in [
        "",
        "fail_city_id=1&fail_route_id=1",
        "fail_city_id=0",
        "fail_city_id=-1",
        "fail_city_id=abc",
        "fail_city_id=1&fail_city_id=2",
        "fail_landing_id=0",
        "fail_route_id=0",
        "fail_country=",
        "fail_country=P",
        "fail_country=POL",
        "fail_country=P1",
    ] {
        let uri = if query.is_empty() {
            RESILIENCE.to_string()
        } else {
            resilience_uri(query)
        };
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        assert_eq!(error["error"]["code"], "bad_request", "{uri}: {error}");
    }

    for query in [
        "fail_city_id=999999",
        "fail_landing_id=999999",
        "fail_route_id=999999",
        "fail_country=XX",
    ] {
        let uri = resilience_uri(query);
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}: {error}");
        assert_eq!(error["error"]["code"], "not_found", "{uri}: {error}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn paths_returns_sorted_multihop_paths_with_complete_metrics_and_geometry(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-graph-api-paths-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&body);
    assert_no_hidden_graph_content(&body);
    assert_keys(&body, &SEARCH_KEYS);
    assert_eq!(body["gated"], false);
    assert_eq!(body["from_city_id"], fixtures.city_a);
    assert_eq!(body["to_city_id"], fixtures.city_d);
    assert_eq!(body["max_hops"], 4);
    assert_eq!(body["logical_notice"], PATHS_NOTICE);
    assert!(body["generated_at"].as_str().is_some_and(|s| !s.is_empty()));

    let paths = paths_array(&body);
    assert_eq!(paths.len(), 3, "{body}");
    for path in paths {
        assert_path_shape(path);
    }

    // 2-hop path A-C-D first (hops ASC dominates despite NULL metrics).
    let direct = &paths[0];
    assert_eq!(direct["hops"], 2);
    assert_eq!(
        path_segment_ids(direct),
        vec![fixtures.seg_ac, fixtures.seg_cd]
    );
    assert_eq!(
        path_route_ids(direct),
        vec![fixtures.route_ac, fixtures.route_cd]
    );
    assert_eq!(direct["total_length_km"], Value::Null);
    assert_eq!(direct["bottleneck_capacity_gbps"], Value::Null);
    assert_eq!(direct["complete_capacity"], false);
    assert_eq!(direct["has_approximate_segment"], false);
    assert_eq!(direct["source_keys"], json!(["GEONAMES", "OSM"]));

    let first_segment = &direct["segments"][0];
    assert_eq!(first_segment["segment_id"], fixtures.seg_ac);
    assert_eq!(first_segment["route_id"], fixtures.route_ac);
    assert_eq!(first_segment["route_name"], "Graph Delta");
    assert_eq!(first_segment["route_type"], "TERRESTRIAL_FIBER");
    assert_eq!(first_segment["from_city_id"], fixtures.city_a);
    assert_eq!(first_segment["from_landing_id"], Value::Null);
    assert_eq!(first_segment["from_name"], "Testowo PL");
    assert_eq!(first_segment["to_city_id"], fixtures.city_c);
    assert_eq!(first_segment["to_landing_id"], Value::Null);
    assert_eq!(first_segment["to_name"], "Testville FR");
    assert_eq!(first_segment["from_country_code"], "PL");
    assert_eq!(first_segment["to_country_code"], "FR");
    assert_eq!(first_segment["length_km"], Value::Null);
    assert!(approx(&first_segment["capacity_gbps"], 500.0));
    assert_eq!(first_segment["fiber_pairs"], Value::Null);
    assert_eq!(first_segment["is_approximate"], false);
    assert_eq!(first_segment["geometry_kind"], "SOURCE_GEOMETRY");
    assert_eq!(first_segment["geometry"]["type"], "LineString");

    let second_segment = &direct["segments"][1];
    assert_eq!(second_segment["segment_id"], fixtures.seg_cd);
    assert_eq!(second_segment["route_id"], fixtures.route_cd);
    assert_eq!(second_segment["from_city_id"], fixtures.city_c);
    assert_eq!(second_segment["to_city_id"], fixtures.city_d);
    assert_eq!(second_segment["to_name"], "Teststad NL");
    assert_eq!(second_segment["from_country_code"], "FR");
    assert_eq!(second_segment["to_country_code"], "NL");
    assert!(approx(&second_segment["length_km"], 150.0));
    assert_eq!(second_segment["capacity_gbps"], Value::Null);
    assert_eq!(second_segment["fiber_pairs"], 6);

    // 3-hop paths sorted by total length ASC (260 before 450).
    let via_landing = &paths[1];
    assert_eq!(via_landing["hops"], 3);
    assert_eq!(
        path_segment_ids(via_landing),
        vec![
            fixtures.seg_a_landing,
            fixtures.seg_landing_c,
            fixtures.seg_cd
        ]
    );
    assert_eq!(
        path_route_ids(via_landing),
        vec![
            fixtures.route_a_landing,
            fixtures.route_landing_c,
            fixtures.route_cd
        ]
    );
    assert!(approx(&via_landing["total_length_km"], 260.0));
    assert_eq!(via_landing["bottleneck_capacity_gbps"], Value::Null);
    assert_eq!(via_landing["complete_capacity"], false);
    assert_eq!(via_landing["has_approximate_segment"], false);
    assert_eq!(
        via_landing["source_keys"],
        json!(["EMODNET_HA", "GEONAMES", "OSM", "WIKIDATA"])
    );
    let landing_segment = &via_landing["segments"][1];
    assert_eq!(landing_segment["segment_id"], fixtures.seg_landing_c);
    assert_eq!(landing_segment["from_city_id"], Value::Null);
    assert_eq!(landing_segment["from_landing_id"], fixtures.landing);
    assert_eq!(landing_segment["from_name"], "Graph Landing L");
    assert_eq!(landing_segment["to_city_id"], fixtures.city_c);
    assert_eq!(landing_segment["to_landing_id"], Value::Null);
    assert_eq!(landing_segment["to_name"], "Testville FR");
    assert!(approx(&landing_segment["length_km"], 60.0));
    assert!(approx(&landing_segment["capacity_gbps"], 250.0));
    assert_eq!(landing_segment["fiber_pairs"], 16);

    let via_berlin = &paths[2];
    assert_eq!(via_berlin["hops"], 3);
    assert_eq!(
        path_segment_ids(via_berlin),
        vec![fixtures.seg_ab, fixtures.seg_bc, fixtures.seg_cd]
    );
    assert_eq!(
        path_route_ids(via_berlin),
        vec![fixtures.route_ab, fixtures.route_bc, fixtures.route_cd]
    );
    assert!(approx(&via_berlin["total_length_km"], 450.0));
    assert_eq!(via_berlin["bottleneck_capacity_gbps"], Value::Null);
    assert_eq!(via_berlin["complete_capacity"], false);
    assert_eq!(via_berlin["has_approximate_segment"], true);
    assert_eq!(
        via_berlin["source_keys"],
        json!(["EMODNET_HA", "GEONAMES", "OSM", "WIKIDATA"])
    );
    let approx_segment = &via_berlin["segments"][1];
    assert_eq!(approx_segment["segment_id"], fixtures.seg_bc);
    assert_eq!(approx_segment["route_id"], fixtures.route_bc);
    assert_eq!(approx_segment["is_approximate"], true);
    assert_eq!(approx_segment["geometry_kind"], "CURVED_APPROX");
    assert_eq!(approx_segment["from_country_code"], "DE");
    assert_eq!(approx_segment["to_country_code"], "FR");
    let ab_geometry = via_berlin["segments"][0]["geometry"]["coordinates"]
        .as_array()
        .expect("coordinates");
    assert!(
        (2..=3).contains(&ab_geometry.len()),
        "ST_SimplifyPreserveTopology should simplify the collinear fixture line: {ab_geometry:?}"
    );

    // A -> C exposes 1-hop plus 2-hop length/bottleneck sorting.
    let to_c = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_c, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&to_c);
    let to_c_paths = paths_array(&to_c);
    assert_eq!(to_c_paths.len(), 3, "{to_c}");
    assert_eq!(to_c_paths[0]["hops"], 1);
    assert_eq!(path_segment_ids(&to_c_paths[0]), vec![fixtures.seg_ac]);
    assert_eq!(to_c_paths[0]["total_length_km"], Value::Null);
    assert!(approx(&to_c_paths[0]["bottleneck_capacity_gbps"], 500.0));
    assert_eq!(to_c_paths[0]["complete_capacity"], true);
    assert_eq!(to_c_paths[0]["has_approximate_segment"], false);

    assert_eq!(to_c_paths[1]["hops"], 2);
    assert_eq!(
        path_segment_ids(&to_c_paths[1]),
        vec![fixtures.seg_a_landing, fixtures.seg_landing_c]
    );
    assert!(approx(&to_c_paths[1]["total_length_km"], 110.0));
    assert!(approx(&to_c_paths[1]["bottleneck_capacity_gbps"], 250.0));
    assert_eq!(to_c_paths[1]["complete_capacity"], true);
    assert_eq!(to_c_paths[1]["has_approximate_segment"], false);
    assert_eq!(
        to_c_paths[1]["source_keys"],
        json!(["EMODNET_HA", "GEONAMES", "WIKIDATA"])
    );

    assert_eq!(to_c_paths[2]["hops"], 2);
    assert_eq!(
        path_segment_ids(&to_c_paths[2]),
        vec![fixtures.seg_ab, fixtures.seg_bc]
    );
    assert!(approx(&to_c_paths[2]["total_length_km"], 300.0));
    assert!(approx(&to_c_paths[2]["bottleneck_capacity_gbps"], 100.0));
    assert_eq!(to_c_paths[2]["complete_capacity"], true);
    assert_eq!(to_c_paths[2]["has_approximate_segment"], true);

    // A -> B exposes 1/2/3-hop paths; reverse traversal keeps stored segment
    // orientation fields while segments stay ordered along the path.
    let to_b = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_b, ""),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&to_b);
    let to_b_paths = paths_array(&to_b);
    assert_eq!(to_b_paths.len(), 3, "{to_b}");
    assert_eq!(to_b_paths[0]["hops"], 1);
    assert_eq!(path_segment_ids(&to_b_paths[0]), vec![fixtures.seg_ab]);
    assert!(approx(&to_b_paths[0]["total_length_km"], 100.0));
    assert!(approx(&to_b_paths[0]["bottleneck_capacity_gbps"], 400.0));
    assert_eq!(to_b_paths[0]["complete_capacity"], true);
    assert_eq!(to_b_paths[0]["has_approximate_segment"], false);

    assert_eq!(to_b_paths[1]["hops"], 2);
    assert_eq!(
        path_segment_ids(&to_b_paths[1]),
        vec![fixtures.seg_ac, fixtures.seg_bc]
    );
    assert_eq!(to_b_paths[1]["total_length_km"], Value::Null);
    assert!(approx(&to_b_paths[1]["bottleneck_capacity_gbps"], 100.0));
    assert_eq!(to_b_paths[1]["complete_capacity"], true);
    assert_eq!(to_b_paths[1]["has_approximate_segment"], true);
    assert_eq!(
        to_b_paths[1]["segments"][1]["from_city_id"],
        fixtures.city_b
    );
    assert_eq!(to_b_paths[1]["segments"][1]["to_city_id"], fixtures.city_c);

    assert_eq!(to_b_paths[2]["hops"], 3);
    assert_eq!(
        path_segment_ids(&to_b_paths[2]),
        vec![
            fixtures.seg_a_landing,
            fixtures.seg_landing_c,
            fixtures.seg_bc
        ]
    );
    assert!(approx(&to_b_paths[2]["total_length_km"], 310.0));
    assert!(approx(&to_b_paths[2]["bottleneck_capacity_gbps"], 100.0));
    assert_eq!(to_b_paths[2]["complete_capacity"], true);
    assert_eq!(to_b_paths[2]["has_approximate_segment"], true);

    // max_hops bounds.
    let one_hop = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=1"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(one_hop["max_hops"], 1);
    assert_eq!(paths_array(&one_hop).len(), 0);

    let two_hops = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=2"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(two_hops["max_hops"], 2);
    assert_eq!(paths_array(&two_hops).len(), 1);
    assert_eq!(paths_array(&two_hops)[0]["hops"], 2);

    let three_hops = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=3"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(three_hops["max_hops"], 3);
    assert_eq!(paths_array(&three_hops).len(), 3);

    let six_hops = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=6"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(six_hops["max_hops"], 6);
    assert_eq!(paths_array(&six_hops).len(), 3);

    // limit/offset pagination after deterministic sort.
    let limited = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "limit=1"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&limited).len(), 1);
    assert_eq!(
        path_segment_ids(&paths_array(&limited)[0]),
        vec![fixtures.seg_ac, fixtures.seg_cd]
    );

    let offset_limited = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "limit=1&offset=1"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&offset_limited).len(), 1);
    assert_eq!(
        path_segment_ids(&paths_array(&offset_limited)[0]),
        vec![
            fixtures.seg_a_landing,
            fixtures.seg_landing_c,
            fixtures.seg_cd
        ]
    );

    let offset_two = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "limit=10&offset=2"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&offset_two).len(), 1);
    assert_eq!(
        path_segment_ids(&paths_array(&offset_two)[0]),
        vec![fixtures.seg_ab, fixtures.seg_bc, fixtures.seg_cd]
    );

    let offset_past = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "offset=10"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&offset_past).len(), 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn paths_avoid_filters_skip_countries_routes_landings_and_support_csv_repeats(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-graph-api-avoid-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let avoid_de = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "avoid_country=de"),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&avoid_de);
    let avoid_de_paths = paths_array(&avoid_de);
    assert_eq!(avoid_de_paths.len(), 2, "{avoid_de}");
    for path in avoid_de_paths {
        assert!(!path_route_ids(path).contains(&fixtures.route_ab));
        assert!(!path_route_ids(path).contains(&fixtures.route_bc));
    }

    let avoid_fr = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "avoid_country=FR"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&avoid_fr).len(), 0);

    let avoid_repeated_country = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            "avoid_country=DE&avoid_country=NL",
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&avoid_repeated_country).len(), 0);

    let avoid_csv_country = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "avoid_country=DE,NL"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&avoid_csv_country).len(), 0);

    let avoid_landing_route = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!("avoid_route_id={}", fixtures.route_a_landing),
        ),
        &jar,
        IP,
    )
    .await;
    let avoid_landing_route_paths = paths_array(&avoid_landing_route);
    assert_eq!(avoid_landing_route_paths.len(), 2);
    assert!(
        avoid_landing_route_paths
            .iter()
            .all(|path| !path_route_ids(path).contains(&fixtures.route_a_landing))
    );

    let avoid_csv_routes = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!(
                "avoid_route_id={},{}",
                fixtures.route_a_landing, fixtures.route_landing_c
            ),
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&avoid_csv_routes).len(), 2);

    let avoid_repeated_routes = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!(
                "avoid_route_id={}&avoid_route_id={}",
                fixtures.route_a_landing, fixtures.route_landing_c
            ),
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&avoid_repeated_routes).len(), 2);

    let avoid_landing = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!("avoid_landing_id={}", fixtures.landing),
        ),
        &jar,
        IP,
    )
    .await;
    let avoid_landing_paths = paths_array(&avoid_landing);
    assert_eq!(avoid_landing_paths.len(), 1, "{avoid_landing}");
    assert_eq!(
        path_segment_ids(&avoid_landing_paths[0]),
        vec![fixtures.seg_ac, fixtures.seg_cd]
    );

    let avoid_repeated_landing = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!(
                "avoid_landing_id={}&avoid_landing_id={}",
                fixtures.landing, fixtures.landing
            ),
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&avoid_repeated_landing).len(), 1);

    let avoid_direct_route = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!("avoid_route_id={}", fixtures.route_ac),
        ),
        &jar,
        IP,
    )
    .await;
    let avoid_direct_paths = paths_array(&avoid_direct_route);
    assert_eq!(avoid_direct_paths.len(), 2);
    assert_eq!(
        path_segment_ids(&avoid_direct_paths[0]),
        vec![
            fixtures.seg_a_landing,
            fixtures.seg_landing_c,
            fixtures.seg_cd
        ]
    );
    assert_eq!(
        path_segment_ids(&avoid_direct_paths[1]),
        vec![fixtures.seg_ab, fixtures.seg_bc, fixtures.seg_cd]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn paths_limit_is_capped_at_ten_on_dense_graph(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-graph-api-limit-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    // Complete K5 over A, B, C, D and the landing L: 16 simple A->D paths
    // within 4 hops.
    let existing = [(0, 1), (1, 2), (2, 3), (0, 2), (0, 4), (4, 2)];
    let nodes = [
        ("city", fixtures.city_a, "PL"),
        ("city", fixtures.city_b, "DE"),
        ("city", fixtures.city_c, "FR"),
        ("city", fixtures.city_d, "NL"),
        ("landing", fixtures.landing, "PL"),
    ];
    let mut suffix = 0;
    for (i, (kind_a, id_a, country_a)) in nodes.iter().enumerate() {
        for (j, (kind_b, id_b, country_b)) in nodes.iter().enumerate().skip(i + 1) {
            if existing.contains(&(i, j)) || existing.contains(&(j, i)) {
                continue;
            }
            suffix += 1;
            let route_id = insert_route(
                &pool,
                "OSM",
                &format!("graph:k5:route:{suffix}"),
                &format!("Graph K5 Route {suffix}"),
                &format!("graph k5 route {suffix}"),
                "TERRESTRIAL_FIBER",
                "ACTIVE",
                true,
                &["Graph K5 Operator"],
                Some(10.0 + suffix as f64),
                Some(50.0 + suffix as f64),
                Some(4),
                Some(2024),
                "MEDIUM",
                true,
            )
            .await;
            let (from_city, to_city, from_landing, to_landing) = match (*kind_a, *kind_b) {
                ("city", "city") => (Some(*id_a), Some(*id_b), None, None),
                ("city", "landing") => (Some(*id_a), None, None, Some(*id_b)),
                ("landing", "city") => (None, Some(*id_b), Some(*id_a), None),
                _ => unreachable!(),
            };
            insert_segment(
                &pool,
                route_id,
                "OSM",
                Some(&format!("graph:k5:seg:{suffix}")),
                from_city,
                to_city,
                from_landing,
                to_landing,
                country_a,
                country_b,
                "SOURCE_GEOMETRY",
                false,
                &format!(
                    "LINESTRING(10 50, {} {})",
                    10.0 + suffix as f64 * 0.01,
                    50.0 + suffix as f64 * 0.01
                ),
                "MEDIUM",
                true,
            )
            .await;
        }
    }

    let default_body = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=4"),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&default_body);
    assert_keys(&default_body, &SEARCH_KEYS);
    let default_paths = paths_array(&default_body);
    assert_eq!(default_paths.len(), 10, "default limit must cap at 10");
    for path in default_paths {
        assert_path_shape(path);
        assert!(path["hops"].as_i64().is_some_and(|hops| hops <= 4));
    }
    let hops: Vec<i64> = default_paths
        .iter()
        .map(|path| path["hops"].as_i64().expect("hops"))
        .collect();
    let mut sorted_hops = hops.clone();
    sorted_hops.sort_unstable();
    assert_eq!(hops, sorted_hops);
    assert_eq!(default_paths[0]["hops"], 1);

    let limit_ten = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=4&limit=10"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&limit_ten).len(), 10);

    let limit_one = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=4&limit=1"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&limit_one).len(), 1);

    let offset_five = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            "max_hops=4&limit=10&offset=5",
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&offset_five).len(), 10);

    let offset_ten = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=4&offset=10"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&offset_ten).len(), 6);

    let offset_past = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "offset=20"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(paths_array(&offset_past).len(), 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn paths_exploration_is_bounded_on_dense_graph(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-graph-api-dense-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    // 13-node clique: 8 extra cities + 4 base cities + landing. A->D paths up
    // to 6 hops far exceed the 50k exploration cap; request must still complete.
    let mut nodes: Vec<(Option<i64>, Option<i64>, &'static str)> = vec![
        (None, Some(fixtures.city_a), "PL"),
        (None, Some(fixtures.city_b), "DE"),
        (None, Some(fixtures.city_c), "FR"),
        (None, Some(fixtures.city_d), "NL"),
        (Some(fixtures.landing), None, "PL"),
    ];
    let countries = ["PL", "DE", "FR", "NL"];
    for index in 0..8 {
        let country = countries[index % countries.len()];
        let city_id = insert_city(
            &pool,
            country,
            &format!("graph:dense:{index}"),
            &format!("Dense Test City {index}"),
            &format!("dense test city {index}"),
            10.0 + index as f64 * 0.2,
            50.0 + index as f64 * 0.2,
            "GEONAMES",
            &format!("graph-dense-city-{index}"),
            true,
        )
        .await;
        nodes.push((None, Some(city_id), country));
    }

    let existing_pairs = [(0, 1), (1, 2), (2, 3), (0, 2), (0, 4), (4, 2)];
    let mut suffix = 0;
    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            if existing_pairs.contains(&(i, j)) || existing_pairs.contains(&(j, i)) {
                continue;
            }
            let (landing_a, city_a, country_a) = nodes[i];
            let (landing_b, city_b, country_b) = nodes[j];
            suffix += 1;
            let route_id = insert_route(
                &pool,
                "OSM",
                &format!("graph:dense:route:{suffix}"),
                &format!("Dense Graph Route {suffix}"),
                &format!("dense graph route {suffix}"),
                "TERRESTRIAL_FIBER",
                "ACTIVE",
                country_a != country_b,
                &["Dense Graph Operator"],
                Some(5.0 + suffix as f64 * 0.1),
                Some(20.0 + suffix as f64),
                Some(2),
                Some(2024),
                "LOW",
                true,
            )
            .await;
            insert_segment(
                &pool,
                route_id,
                "OSM",
                Some(&format!("graph:dense:seg:{suffix}")),
                city_a,
                city_b,
                landing_a,
                landing_b,
                country_a,
                country_b,
                "SOURCE_GEOMETRY",
                false,
                &format!(
                    "LINESTRING(10 50, {} {})",
                    10.0 + suffix as f64 * 0.005,
                    50.0 + suffix as f64 * 0.005
                ),
                "LOW",
                true,
            )
            .await;
        }
    }

    let uri = paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=6");
    let body = tokio::time::timeout(Duration::from_secs(5), get_json(&app, &uri, &jar, IP))
        .await
        .expect("dense graph exploration must be bounded by the exploration cap");
    assert_no_graph_forbidden(&body);
    assert_eq!(body["gated"], false);
    let paths = paths_array(&body);
    assert!(!paths.is_empty());
    assert!(paths.len() <= 10);
    for path in paths {
        assert_path_shape(path);
        assert!(path["hops"].as_i64().is_some_and(|hops| hops <= 6));
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn resilience_simulates_city_landing_route_and_country_failures(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-graph-api-resilience-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let before = |body: &Value| {
        assert_eq!(body["before"]["routes"], 6);
        assert_eq!(body["before"]["landings"], 1);
        assert_eq!(body["before"]["connected_pairs"], 6);
    };

    // Route failure: leaf city D is isolated and only that route is affected.
    let fail_route = get_json(
        &app,
        &resilience_uri(&format!("fail_route_id={}", fixtures.route_cd)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&fail_route);
    assert_no_hidden_graph_content(&fail_route);
    assert_keys(&fail_route, &RESILIENCE_KEYS);
    assert_eq!(fail_route["gated"], false);
    assert_eq!(fail_route["logical_notice"], RESILIENCE_NOTICE);
    assert_keys(&fail_route["removed"], &REMOVED_KEYS);
    assert_eq!(fail_route["removed"]["kind"], "ROUTE");
    assert_eq!(
        fail_route["removed"]["id_code"],
        fixtures.route_cd.to_string()
    );
    assert_eq!(fail_route["removed"]["name"], "Graph Gamma");
    before(&fail_route);
    assert_keys(&fail_route["after"], &AFTER_KEYS);
    assert_eq!(fail_route["after"]["routes"], 5);
    assert_eq!(fail_route["after"]["landings"], 1);
    assert_eq!(fail_route["after"]["affected_routes"], 1);
    assert_eq!(fail_route["after"]["affected_landings"], 0);
    let affected = fail_route["affected_routes"].as_array().expect("affected");
    assert_eq!(affected.len(), 1);
    assert_keys(&affected[0], &AFFECTED_ROUTE_KEYS);
    assert_eq!(affected[0]["route_id"], fixtures.route_cd);
    assert_eq!(affected[0]["name"], "Graph Gamma");
    assert_eq!(affected[0]["reason"], "ROUTE_REMOVED");
    let isolated = fail_route["isolated_cities"].as_array().expect("isolated");
    assert_eq!(isolated.len(), 1);
    assert_keys(&isolated[0], &ISOLATED_CITY_KEYS);
    assert_eq!(isolated[0]["city_id"], fixtures.city_d);
    assert_eq!(isolated[0]["city_name"], "Teststad NL");
    assert_eq!(isolated[0]["country_code"], "NL");

    // City failure C removes its node, affected routes and isolates leaf D.
    let fail_city = get_json(
        &app,
        &resilience_uri(&format!("fail_city_id={}", fixtures.city_c)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&fail_city);
    assert_eq!(fail_city["removed"]["kind"], "CITY");
    assert_eq!(fail_city["removed"]["id_code"], fixtures.city_c.to_string());
    assert_eq!(fail_city["removed"]["name"], "Testville FR");
    before(&fail_city);
    assert_eq!(fail_city["after"]["routes"], 2);
    assert_eq!(fail_city["after"]["landings"], 0);
    assert_eq!(fail_city["after"]["affected_routes"], 4);
    assert_eq!(fail_city["after"]["affected_landings"], 1);
    let affected_city: Vec<i64> = fail_city["affected_routes"]
        .as_array()
        .expect("affected")
        .iter()
        .map(|row| row["route_id"].as_i64().expect("route_id"))
        .collect();
    assert_eq!(
        affected_city,
        vec![
            fixtures.route_bc,
            fixtures.route_cd,
            fixtures.route_ac,
            fixtures.route_landing_c
        ]
    );
    assert!(
        fail_city["affected_routes"]
            .as_array()
            .expect("affected")
            .iter()
            .all(|row| row["reason"] == "CITY_REMOVED")
    );
    let isolated_city: Vec<i64> = fail_city["isolated_cities"]
        .as_array()
        .expect("isolated")
        .iter()
        .map(|row| row["city_id"].as_i64().expect("city_id"))
        .collect();
    assert_eq!(isolated_city, vec![fixtures.city_d]);

    // Failing the leaf city itself removes it from isolated_cities.
    let fail_leaf = get_json(
        &app,
        &resilience_uri(&format!("fail_city_id={}", fixtures.city_d)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&fail_leaf);
    assert_eq!(fail_leaf["removed"]["kind"], "CITY");
    assert_eq!(fail_leaf["removed"]["name"], "Teststad NL");
    assert_eq!(fail_leaf["after"]["routes"], 5);
    assert_eq!(fail_leaf["after"]["affected_routes"], 1);
    assert_eq!(fail_leaf["after"]["affected_landings"], 0);
    assert_eq!(fail_leaf["isolated_cities"], json!([]));
    assert_eq!(
        fail_leaf["affected_routes"][0]["route_id"],
        fixtures.route_cd
    );

    // Landing failure removes the node, its segment edges and relation-touched route.
    let fail_landing = get_json(
        &app,
        &resilience_uri(&format!("fail_landing_id={}", fixtures.landing)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&fail_landing);
    assert_eq!(fail_landing["removed"]["kind"], "LANDING");
    assert_eq!(
        fail_landing["removed"]["id_code"],
        fixtures.landing.to_string()
    );
    assert_eq!(fail_landing["removed"]["name"], "Graph Landing L");
    before(&fail_landing);
    assert_eq!(fail_landing["after"]["routes"], 3);
    assert_eq!(fail_landing["after"]["landings"], 0);
    assert_eq!(fail_landing["after"]["affected_routes"], 3);
    assert_eq!(fail_landing["after"]["affected_landings"], 1);
    let affected_landing: Vec<i64> = fail_landing["affected_routes"]
        .as_array()
        .expect("affected")
        .iter()
        .map(|row| row["route_id"].as_i64().expect("route_id"))
        .collect();
    assert_eq!(
        affected_landing,
        vec![
            fixtures.route_bc,
            fixtures.route_a_landing,
            fixtures.route_landing_c
        ]
    );
    assert!(
        fail_landing["affected_routes"]
            .as_array()
            .expect("affected")
            .iter()
            .all(|row| row["reason"] == "LANDING_REMOVED")
    );
    assert_eq!(fail_landing["isolated_cities"], json!([]));

    // Country failure FR removes node C and routes touching FR; isolates D.
    let fail_fr = get_json(&app, &resilience_uri("fail_country=fr"), &jar, IP).await;
    assert_no_graph_forbidden(&fail_fr);
    assert_eq!(fail_fr["removed"]["kind"], "COUNTRY");
    assert_eq!(fail_fr["removed"]["id_code"], "FR");
    assert_eq!(fail_fr["removed"]["name"], "Francja");
    before(&fail_fr);
    assert_eq!(fail_fr["after"]["routes"], 2);
    assert_eq!(fail_fr["after"]["landings"], 0);
    assert_eq!(fail_fr["after"]["affected_routes"], 4);
    assert_eq!(fail_fr["after"]["affected_landings"], 1);
    let affected_fr: Vec<i64> = fail_fr["affected_routes"]
        .as_array()
        .expect("affected")
        .iter()
        .map(|row| row["route_id"].as_i64().expect("route_id"))
        .collect();
    assert_eq!(
        affected_fr,
        vec![
            fixtures.route_bc,
            fixtures.route_cd,
            fixtures.route_ac,
            fixtures.route_landing_c
        ]
    );
    assert!(
        fail_fr["affected_routes"]
            .as_array()
            .expect("affected")
            .iter()
            .all(|row| row["reason"] == "COUNTRY_REMOVED")
    );
    assert_eq!(
        fail_fr["isolated_cities"]
            .as_array()
            .expect("isolated")
            .len(),
        1
    );
    assert_eq!(fail_fr["isolated_cities"][0]["city_id"], fixtures.city_d);

    // Country failure DE affects routes touching DE without isolate.
    let fail_de = get_json(&app, &resilience_uri("fail_country=DE"), &jar, IP).await;
    assert_no_graph_forbidden(&fail_de);
    assert_eq!(fail_de["removed"]["name"], "Niemcy");
    assert_eq!(fail_de["after"]["routes"], 4);
    assert_eq!(fail_de["after"]["landings"], 0);
    assert_eq!(fail_de["after"]["affected_routes"], 2);
    assert_eq!(fail_de["after"]["affected_landings"], 1);
    let affected_de: Vec<i64> = fail_de["affected_routes"]
        .as_array()
        .expect("affected")
        .iter()
        .map(|row| row["route_id"].as_i64().expect("route_id"))
        .collect();
    assert_eq!(affected_de, vec![fixtures.route_ab, fixtures.route_bc]);
    assert_eq!(fail_de["isolated_cities"], json!([]));

    // Country failure PL removes city A, landing L and relation-touched route BC,
    // leaving B isolated.
    let fail_pl = get_json(&app, &resilience_uri("fail_country=PL"), &jar, IP).await;
    assert_no_graph_forbidden(&fail_pl);
    assert_eq!(fail_pl["removed"]["name"], "Polska");
    assert_eq!(fail_pl["after"]["routes"], 1);
    assert_eq!(fail_pl["after"]["landings"], 0);
    assert_eq!(fail_pl["after"]["affected_routes"], 5);
    assert_eq!(fail_pl["after"]["affected_landings"], 1);
    let isolated_pl: Vec<i64> = fail_pl["isolated_cities"]
        .as_array()
        .expect("isolated")
        .iter()
        .map(|row| row["city_id"].as_i64().expect("city_id"))
        .collect();
    assert_eq!(isolated_pl, vec![fixtures.city_b]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn paths_support_multi_segment_route_and_route_failure_keeps_landing_connected_elsewhere(
    pool: PgPool,
) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-graph-api-multiseg-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let multi_route = insert_route(
        &pool,
        "OSM",
        "graph:multi:route",
        "Multi Segment Route",
        "multi segment route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        true,
        &["Multi Owner"],
        Some(40.0),
        Some(300.0),
        Some(8),
        Some(2024),
        "HIGH",
        true,
    )
    .await;
    let seg_one = insert_segment(
        &pool,
        multi_route,
        "OSM",
        Some("graph:multi:seg:1"),
        Some(fixtures.city_a),
        Some(fixtures.city_b),
        None,
        None,
        "PL",
        "DE",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(10 50, 11 51)",
        "HIGH",
        true,
    )
    .await;
    let seg_two = insert_segment(
        &pool,
        multi_route,
        "OSM",
        Some("graph:multi:seg:2"),
        Some(fixtures.city_b),
        Some(fixtures.city_d),
        None,
        None,
        "DE",
        "NL",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(11 51, 13 51.5)",
        "HIGH",
        true,
    )
    .await;

    let body = get_json(
        &app,
        &paths_uri(fixtures.city_a, fixtures.city_d, "max_hops=2"),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&body);
    let multi_path = paths_array(&body)
        .iter()
        .find(|path| {
            let ids = path_segment_ids(path);
            ids.contains(&seg_one) && ids.contains(&seg_two)
        })
        .unwrap_or_else(|| panic!("multi-segment path missing: {body}"));
    assert_eq!(multi_path["hops"], 2);
    assert_eq!(path_route_ids(multi_path), vec![multi_route, multi_route]);
    assert_eq!(multi_path["complete_capacity"], true);
    assert!(multi_path["total_length_km"].as_f64().is_some());
    assert!(
        multi_path["source_keys"]
            .as_array()
            .expect("source_keys")
            .iter()
            .any(|key| key == "OSM")
    );

    let avoided = get_json(
        &app,
        &paths_uri(
            fixtures.city_a,
            fixtures.city_d,
            &format!("max_hops=2&avoid_route_id={multi_route}"),
        ),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&avoided);
    for path in paths_array(&avoided) {
        let ids = path_segment_ids(path);
        assert!(!ids.contains(&seg_one) && !ids.contains(&seg_two));
    }

    // Removing route A->landing leaves the landing connected through the
    // separate landing->C route, so it is not counted as an affected landing.
    let fail_route = get_json(
        &app,
        &resilience_uri(&format!("fail_route_id={}", fixtures.route_a_landing)),
        &jar,
        IP,
    )
    .await;
    assert_no_graph_forbidden(&fail_route);
    assert_eq!(fail_route["removed"]["kind"], "ROUTE");
    assert_eq!(fail_route["after"]["affected_routes"], 1);
    assert_eq!(fail_route["after"]["affected_landings"], 0);
    assert_eq!(fail_route["after"]["landings"], 1);
}
