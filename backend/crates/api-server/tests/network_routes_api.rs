//! Wave 7 current-only gated network route, landing point and city
//! connectivity read API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_routes_api -- --ignored`
//!
//! Fixtures come from `common::network_routes::seed`; every row is inserted
//! with SQL and no upstream network is contacted.

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_routes::{
    LANDINGS, ROUTES, approx, assert_no_forbidden_keys, get, get_error, get_json, ids, item_named,
    logged_in, names, seed,
};
use common::{CookieJar, body_json};

const IP: &str = "198.51.100.220";
const ADMIN_USERNAME: &str = "network-routes-admin";
const ADMIN_PASSWORD: &str = "network routes password";

fn route_names(body: &Value) -> Vec<String> {
    names(body)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_routes_require_auth_reject_as_of_and_are_no_store(pool: PgPool) {
    let state = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = CookieJar::default();
    for uri in [
        ROUTES.to_string(),
        format!("{ROUTES}/1"),
        LANDINGS.to_string(),
        "/api/infra/v1/network/cities/1/connectivity".to_string(),
    ] {
        let response = get(&app, &uri, &anonymous, IP).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }

    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    for uri in [
        ROUTES.to_string(),
        format!("{ROUTES}/{}", fixtures.route_a),
        LANDINGS.to_string(),
        format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
    ] {
        let response = get(&app, &uri, &jar, IP).await;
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
        format!("{ROUTES}?as_of=2026-01-01"),
        format!("{ROUTES}/{}?as_of=2026-01-01", fixtures.route_a),
        format!("{LANDINGS}?as_of=2026-01-01"),
        format!(
            "/api/infra/v1/network/cities/{}/connectivity?as_of=2026-01-01",
            fixtures.pl_city
        ),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{uri}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_routes_list_contract_filters_pagination_and_validation(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, ROUTES, &jar, IP).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 3, "active gated routes only: {body}");
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert_eq!(
        ids(&body),
        vec![fixtures.route_a, fixtures.route_b, fixtures.route_e]
    );
    assert_eq!(
        route_names(&body),
        vec!["Alpha Fiber", "Beta Cable", "Delta Metadata Route"]
    );

    let alpha = item_named(&body, "Alpha Fiber");
    assert_eq!(alpha["id"], fixtures.route_a);
    assert_eq!(alpha["source_key"], "OSM");
    assert_eq!(alpha["external_id"], "osm:route:1");
    assert_eq!(alpha["route_type"], "TERRESTRIAL_FIBER");
    assert_eq!(alpha["status"], "ACTIVE");
    assert_eq!(alpha["cross_border"], true);
    assert_eq!(alpha["owners"], json!(["Operator A", "Operator B"]));
    assert!(approx(&alpha["length_km"], 120.5));
    assert!(approx(&alpha["capacity_gbps"], 400.0));
    assert_eq!(alpha["fiber_pairs"], 12);
    assert_eq!(alpha["rfs_year"], 2020);
    assert_eq!(alpha["confidence"], "HIGH");
    assert_eq!(alpha["has_approximate_segments"], false);
    assert_eq!(alpha["segment_count"], 1);
    assert_eq!(alpha["landing_count"], 2);
    assert_eq!(alpha["active"], true);

    let beta = item_named(&body, "Beta Cable");
    assert_eq!(beta["route_type"], "SUBMARINE_CABLE");
    assert_eq!(beta["status"], "PLANNED");
    assert_eq!(beta["owners"], json!(["Operator B"]));
    assert_eq!(beta["length_km"], Value::Null);
    assert_eq!(beta["capacity_gbps"], Value::Null);
    assert_eq!(beta["fiber_pairs"], Value::Null);
    assert_eq!(beta["has_approximate_segments"], true);
    assert_eq!(beta["segment_count"], 1);
    assert_eq!(beta["landing_count"], 2);

    let delta = item_named(&body, "Delta Metadata Route");
    assert_eq!(delta["owners"], json!([]));
    assert_eq!(delta["length_km"], Value::Null);
    assert_eq!(delta["segment_count"], 0);
    assert_eq!(delta["landing_count"], 1);
    assert_eq!(delta["has_approximate_segments"], false);

    let by_country_pl = get_json(&app, &format!("{ROUTES}?country=pl"), &jar, IP).await;
    assert_eq!(
        ids(&by_country_pl),
        vec![fixtures.route_a, fixtures.route_b, fixtures.route_e],
        "route_e matches via its gated landing in PL"
    );
    let by_country_de = get_json(&app, &format!("{ROUTES}?country=DE"), &jar, IP).await;
    assert_eq!(
        ids(&by_country_de),
        vec![fixtures.route_a, fixtures.route_b]
    );

    let by_type = get_json(
        &app,
        &format!("{ROUTES}?route_type=SUBMARINE_CABLE"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ids(&by_type), vec![fixtures.route_b]);

    let by_status = get_json(&app, &format!("{ROUTES}?status=PLANNED"), &jar, IP).await;
    assert_eq!(ids(&by_status), vec![fixtures.route_b]);
    let unknown_status = get_json(&app, &format!("{ROUTES}?status=UNKNOWN"), &jar, IP).await;
    assert_eq!(ids(&unknown_status), vec![fixtures.route_e]);

    let cross_true = get_json(&app, &format!("{ROUTES}?cross_border=true"), &jar, IP).await;
    assert_eq!(ids(&cross_true), vec![fixtures.route_a, fixtures.route_b]);
    let cross_false = get_json(&app, &format!("{ROUTES}?cross_border=false"), &jar, IP).await;
    assert_eq!(ids(&cross_false), vec![fixtures.route_e]);

    let by_year = get_json(&app, &format!("{ROUTES}?year=2020"), &jar, IP).await;
    assert_eq!(ids(&by_year), vec![fixtures.route_a]);

    let by_owner = get_json(&app, &format!("{ROUTES}?owner=operator%20a"), &jar, IP).await;
    assert_eq!(ids(&by_owner), vec![fixtures.route_a]);
    let owner_b = get_json(&app, &format!("{ROUTES}?owner=Operator%20B"), &jar, IP).await;
    assert_eq!(ids(&owner_b), vec![fixtures.route_a, fixtures.route_b]);

    let by_source = get_json(&app, &format!("{ROUTES}?source=osm"), &jar, IP).await;
    assert_eq!(ids(&by_source), vec![fixtures.route_a]);
    let by_source_emodnet = get_json(&app, &format!("{ROUTES}?source=EMODNET_HA"), &jar, IP).await;
    assert_eq!(ids(&by_source_emodnet), vec![fixtures.route_b]);

    let by_bbox = get_json(
        &app,
        &format!("{ROUTES}?bbox=13.2,52.4,13.6,52.6"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ids(&by_bbox), vec![fixtures.route_a, fixtures.route_b]);
    let empty_bbox = get_json(&app, &format!("{ROUTES}?bbox=0,0,1,1"), &jar, IP).await;
    assert_eq!(empty_bbox["total"], 0);

    let by_q = get_json(&app, &format!("{ROUTES}?q=alpha"), &jar, IP).await;
    assert_eq!(ids(&by_q), vec![fixtures.route_a]);
    let escaped_q = get_json(&app, &format!("{ROUTES}?q=%25"), &jar, IP).await;
    assert_eq!(escaped_q["total"], 0);

    let combined = get_json(
        &app,
        &format!("{ROUTES}?route_type=SUBMARINE_CABLE&country=DE&owner=operator%20b"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ids(&combined), vec![fixtures.route_b]);

    let page = get_json(&app, &format!("{ROUTES}?limit=1&offset=1"), &jar, IP).await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![fixtures.route_b]);

    let clamped = get_json(&app, &format!("{ROUTES}?limit=999"), &jar, IP).await;
    assert_eq!(clamped["limit"], 200);
    let clamped_low = get_json(&app, &format!("{ROUTES}?limit=0"), &jar, IP).await;
    assert_eq!(clamped_low["limit"], 1);

    let long_text = "x".repeat(121);
    let long_source = "S".repeat(41);
    let invalid = [
        format!("{ROUTES}?country=POL"),
        format!("{ROUTES}?country=P1"),
        format!("{ROUTES}?route_type=BOGUS"),
        format!("{ROUTES}?status=BOGUS"),
        format!("{ROUTES}?cross_border=maybe"),
        format!("{ROUTES}?year=1949"),
        format!("{ROUTES}?year=2101"),
        format!("{ROUTES}?year=abc"),
        format!("{ROUTES}?source={long_source}"),
        format!("{ROUTES}?bbox=1,2,3"),
        format!("{ROUTES}?bbox=10,20,5,30"),
        format!("{ROUTES}?q={long_text}"),
        format!("{ROUTES}?owner={long_text}"),
        format!("{ROUTES}?limit=-1"),
        format!("{ROUTES}?offset=-1"),
    ];
    for uri in invalid {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        let message = error["error"]["message"].as_str().unwrap_or_default();
        if uri.contains("route_type") {
            assert!(message.contains("TERRESTRIAL_FIBER"), "{message}");
            assert!(message.contains("SUBMARINE_CABLE"), "{message}");
        }
        if uri.contains("status") {
            assert!(message.contains("UNDER_CONSTRUCTION"), "{message}");
        }
        if uri.contains("country") {
            assert!(message.contains("two-letter"), "{message}");
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_route_detail_segments_landings_attribution_and_not_found(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let detail = get_json(&app, &format!("{ROUTES}/{}", fixtures.route_a), &jar, IP).await;
    assert_no_forbidden_keys(&detail);
    assert_eq!(detail["route"]["id"], fixtures.route_a);
    assert_eq!(detail["route"]["name"], "Alpha Fiber");
    assert_eq!(detail["route"]["segment_count"], 1);
    assert_eq!(detail["route"]["landing_count"], 2);
    assert_eq!(detail["attribution"]["source_key"], "OSM");
    assert!(detail["attribution"]["license"].as_str().is_some());
    assert!(detail["attribution"]["attribution"].as_str().is_some());
    assert!(detail["attribution"]["terms_url"].as_str().is_some());

    let segments = detail["segments"].as_array().expect("segments");
    assert_eq!(segments.len(), 1);
    let segment = &segments[0];
    assert_eq!(segment["id"], fixtures.seg_exact);
    assert_eq!(segment["external_id"], "osm:seg:1");
    assert_eq!(segment["from_city_id"], fixtures.pl_city);
    assert_eq!(segment["from_city_name"], "Warszawa");
    assert_eq!(segment["to_city_id"], fixtures.de_city);
    assert_eq!(segment["to_city_name"], "Berlin");
    assert_eq!(segment["from_landing_id"], Value::Null);
    assert_eq!(segment["from_landing_name"], Value::Null);
    assert_eq!(segment["to_landing_id"], Value::Null);
    assert_eq!(segment["to_landing_name"], Value::Null);
    assert_eq!(segment["from_country_code"], "PL");
    assert_eq!(segment["to_country_code"], "DE");
    assert_eq!(segment["geometry_kind"], "SOURCE_GEOMETRY");
    assert_eq!(segment["is_approximate"], false);
    assert_eq!(segment["confidence"], "HIGH");
    assert_eq!(segment["geometry"]["type"], "LineString");
    assert_eq!(
        segment["geometry"]["coordinates"],
        json!([[21.0122, 52.2297], [13.405, 52.52]])
    );

    let landings = detail["landings"].as_array().expect("landings");
    assert_eq!(landings.len(), 2);
    assert_eq!(landings[0]["name"], "Berlin Landing");
    assert_eq!(landings[0]["source_key"], "EMODNET_HA");
    assert_eq!(landings[0]["city_name"], "Berlin");
    assert_eq!(landings[0]["status"], "PLANNED");
    assert_eq!(landings[1]["name"], "Warszawa Landing");
    assert_eq!(landings[1]["id"], fixtures.pl_landing);
    assert!(approx(&landings[1]["lat"], 52.23));
    assert!(approx(&landings[1]["lon"], 21.02));

    let beta_detail = get_json(&app, &format!("{ROUTES}/{}", fixtures.route_b), &jar, IP).await;
    assert_no_forbidden_keys(&beta_detail);
    assert_eq!(beta_detail["route"]["has_approximate_segments"], true);
    assert_eq!(beta_detail["attribution"]["source_key"], "EMODNET_HA");
    let beta_segments = beta_detail["segments"].as_array().expect("segments");
    assert_eq!(beta_segments.len(), 1);
    assert_eq!(beta_segments[0]["id"], fixtures.seg_approx);
    assert_eq!(beta_segments[0]["is_approximate"], true);
    assert_eq!(beta_segments[0]["geometry_kind"], "CURVED_APPROX");
    assert_eq!(beta_segments[0]["from_city_id"], Value::Null);
    assert_eq!(beta_segments[0]["from_landing_id"], fixtures.pl_landing);
    assert_eq!(beta_segments[0]["from_landing_name"], "Warszawa Landing");
    assert_eq!(beta_segments[0]["to_city_id"], fixtures.de_city);
    assert_eq!(beta_segments[0]["to_city_name"], "Berlin");

    let beta_landings = beta_detail["landings"].as_array().expect("landings");
    assert_eq!(beta_landings.len(), 2);
    assert_eq!(beta_landings[0]["name"], "Gdynia Unknown Landing");
    assert_eq!(beta_landings[0]["id"], fixtures.no_location_landing);
    assert_eq!(beta_landings[0]["lat"], Value::Null);
    assert_eq!(beta_landings[0]["lon"], Value::Null);
    assert_eq!(beta_landings[0]["location_precision"], "UNKNOWN");
    assert_eq!(beta_landings[1]["name"], "Warszawa Landing");

    for missing in [fixtures.route_c, fixtures.route_d, 9_999_999] {
        let (status, error) = get_error(&app, &format!("{ROUTES}/{missing}"), &jar, IP).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "route {missing}");
        assert_eq!(error["error"]["code"], "not_found");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_landings_scope_filters_validation_and_external_fields(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let europe = get_json(&app, LANDINGS, &jar, IP).await;
    assert_no_forbidden_keys(&europe);
    assert_eq!(
        europe["total"], 3,
        "default scope EUROPE hides external/pending/inactive: {europe}"
    );
    assert_eq!(europe["limit"], 50);
    assert_eq!(europe["offset"], 0);
    assert_eq!(
        route_names(&europe),
        vec![
            "Berlin Landing",
            "Gdynia Unknown Landing",
            "Warszawa Landing"
        ]
    );

    let berlin = item_named(&europe, "Berlin Landing");
    assert_eq!(berlin["id"], fixtures.de_landing);
    assert_eq!(berlin["scope"], "EUROPE");
    assert_eq!(berlin["city_id"], fixtures.de_city);
    assert_eq!(berlin["city_name"], "Berlin");
    assert_eq!(berlin["country_code"], "DE");
    assert_eq!(berlin["external_country_code"], Value::Null);
    assert_eq!(berlin["external_country_name"], Value::Null);
    assert_eq!(berlin["location_precision"], "APPROXIMATE");
    assert_eq!(berlin["status"], "PLANNED");
    assert_eq!(berlin["source_key"], "EMODNET_HA");
    assert!(approx(&berlin["lat"], 52.5));
    assert!(approx(&berlin["lon"], 13.4));

    let gdynia = item_named(&europe, "Gdynia Unknown Landing");
    assert_eq!(gdynia["id"], fixtures.no_location_landing);
    assert_eq!(gdynia["lat"], Value::Null);
    assert_eq!(gdynia["lon"], Value::Null);
    assert_eq!(gdynia["city_id"], Value::Null);
    assert_eq!(gdynia["city_name"], Value::Null);
    assert_eq!(gdynia["country_code"], "PL");

    let all = get_json(&app, &format!("{LANDINGS}?scope=ALL"), &jar, IP).await;
    assert_no_forbidden_keys(&all);
    assert_eq!(all["total"], 4);
    assert_eq!(
        route_names(&all),
        vec![
            "Berlin Landing",
            "External Landing US",
            "Gdynia Unknown Landing",
            "Warszawa Landing"
        ]
    );
    let external = item_named(&all, "External Landing US");
    assert_eq!(external["id"], fixtures.external_landing);
    assert_eq!(external["scope"], "EXTERNAL");
    assert_eq!(external["country_code"], Value::Null);
    assert_eq!(external["external_country_code"], "US");
    assert_eq!(external["external_country_name"], "United States");
    assert_eq!(external["city_id"], Value::Null);
    assert_eq!(external["city_name"], Value::Null);
    assert!(approx(&external["lat"], 40.0));
    assert!(approx(&external["lon"], -70.0));

    let external_only = get_json(&app, &format!("{LANDINGS}?scope=EXTERNAL"), &jar, IP).await;
    assert_eq!(ids(&external_only), vec![fixtures.external_landing]);

    let external_country = get_json(
        &app,
        &format!("{LANDINGS}?scope=EXTERNAL&external_country=us"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ids(&external_country), vec![fixtures.external_landing]);
    let external_country_all = get_json(
        &app,
        &format!("{LANDINGS}?scope=ALL&external_country=US"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ids(&external_country_all), vec![fixtures.external_landing]);

    let by_country = get_json(&app, &format!("{LANDINGS}?country=de"), &jar, IP).await;
    assert_eq!(ids(&by_country), vec![fixtures.de_landing]);

    let by_city = get_json(
        &app,
        &format!("{LANDINGS}?city_id={}", fixtures.pl_city),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ids(&by_city), vec![fixtures.pl_landing]);

    let by_status = get_json(&app, &format!("{LANDINGS}?status=PLANNED"), &jar, IP).await;
    assert_eq!(ids(&by_status), vec![fixtures.de_landing]);
    let by_source = get_json(&app, &format!("{LANDINGS}?source=osm"), &jar, IP).await;
    assert_eq!(ids(&by_source), vec![fixtures.pl_landing]);

    let by_bbox = get_json(
        &app,
        &format!("{LANDINGS}?bbox=20.9,52.1,21.2,52.4"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ids(&by_bbox), vec![fixtures.pl_landing]);
    let external_bbox = get_json(
        &app,
        &format!("{LANDINGS}?scope=ALL&bbox=-71,39,-69,41"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ids(&external_bbox), vec![fixtures.external_landing]);

    let by_q = get_json(&app, &format!("{LANDINGS}?q=GDYNIA"), &jar, IP).await;
    assert_eq!(ids(&by_q), vec![fixtures.no_location_landing]);
    let escaped_q = get_json(&app, &format!("{LANDINGS}?q=%25"), &jar, IP).await;
    assert_eq!(escaped_q["total"], 0);

    let page = get_json(&app, &format!("{LANDINGS}?limit=1&offset=1"), &jar, IP).await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![fixtures.no_location_landing]);

    let clamped = get_json(&app, &format!("{LANDINGS}?limit=500"), &jar, IP).await;
    assert_eq!(clamped["limit"], 200);

    let long_text = "x".repeat(121);
    let long_source = "S".repeat(41);
    let invalid = [
        format!("{LANDINGS}?scope=BOGUS"),
        format!("{LANDINGS}?country=POL"),
        format!("{LANDINGS}?external_country=P1"),
        format!("{LANDINGS}?status=BOGUS"),
        format!("{LANDINGS}?source={long_source}"),
        format!("{LANDINGS}?bbox=1,2,3"),
        format!("{LANDINGS}?q={long_text}"),
        format!("{LANDINGS}?limit=-1"),
        format!("{LANDINGS}?offset=-1"),
        format!("{LANDINGS}?scope=EXTERNAL&city_id=1"),
        format!("{LANDINGS}?city_id=0"),
        format!("{LANDINGS}?city_id=-1"),
        format!("{LANDINGS}?scope=EUROPE&external_country=US"),
    ];
    for uri in invalid {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        let message = error["error"]["message"].as_str().unwrap_or_default();
        if uri.contains("scope=BOGUS") {
            assert!(message.contains("EUROPE"), "{message}");
            assert!(message.contains("EXTERNAL"), "{message}");
            assert!(message.contains("ALL"), "{message}");
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_connectivity_direct_routes_exact_approx_limit_and_gating(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let pl = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
        &jar,
        IP,
    )
    .await;
    assert_no_forbidden_keys(&pl);
    assert_eq!(pl["city_id"], fixtures.pl_city);
    let routes = pl["routes"].as_array().expect("routes");
    assert_eq!(
        routes.len(),
        2,
        "exact + landing/approx, pending hidden: {pl}"
    );
    assert_eq!(routes[0]["route_name"], "Alpha Fiber");
    assert_eq!(routes[0]["segment_id"], fixtures.seg_exact);
    assert_eq!(routes[0]["route_id"], fixtures.route_a);
    assert_eq!(routes[0]["route_type"], "TERRESTRIAL_FIBER");
    assert_eq!(routes[0]["status"], "ACTIVE");
    assert_eq!(routes[0]["cross_border"], true);
    assert_eq!(routes[0]["is_approximate"], false);
    assert_eq!(routes[0]["geometry_kind"], "SOURCE_GEOMETRY");
    assert_eq!(routes[0]["confidence"], "HIGH");
    assert_eq!(routes[0]["other_city_id"], fixtures.de_city);
    assert_eq!(routes[0]["other_city_name"], "Berlin");
    assert_eq!(routes[0]["other_country_code"], "DE");
    assert_eq!(routes[0]["other_landing_id"], Value::Null);
    assert_eq!(routes[0]["other_landing_name"], Value::Null);

    assert_eq!(routes[1]["route_name"], "Beta Cable");
    assert_eq!(routes[1]["segment_id"], fixtures.seg_approx);
    assert_eq!(routes[1]["route_id"], fixtures.route_b);
    assert_eq!(routes[1]["route_type"], "SUBMARINE_CABLE");
    assert_eq!(routes[1]["status"], "PLANNED");
    assert_eq!(routes[1]["is_approximate"], true);
    assert_eq!(routes[1]["geometry_kind"], "CURVED_APPROX");
    assert_eq!(routes[1]["other_city_id"], fixtures.de_city);
    assert_eq!(routes[1]["other_city_name"], "Berlin");
    assert_eq!(routes[1]["other_country_code"], "DE");
    assert_eq!(routes[1]["other_landing_id"], Value::Null);

    let de = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.de_city
        ),
        &jar,
        IP,
    )
    .await;
    assert_no_forbidden_keys(&de);
    let de_routes = de["routes"].as_array().expect("routes");
    assert_eq!(de_routes.len(), 2);
    assert_eq!(de_routes[0]["route_name"], "Alpha Fiber");
    assert_eq!(de_routes[0]["other_city_id"], fixtures.pl_city);
    assert_eq!(de_routes[0]["other_city_name"], "Warszawa");
    assert_eq!(de_routes[0]["other_country_code"], "PL");
    assert_eq!(de_routes[1]["route_name"], "Beta Cable");
    assert_eq!(de_routes[1]["other_city_id"], Value::Null);
    assert_eq!(de_routes[1]["other_city_name"], Value::Null);
    assert_eq!(de_routes[1]["other_country_code"], "PL");
    assert_eq!(de_routes[1]["other_landing_id"], fixtures.pl_landing);
    assert_eq!(de_routes[1]["other_landing_name"], "Warszawa Landing");

    for missing in [fixtures.inactive_city, fixtures.pending_city, 9_999_999] {
        let (status, error) = get_error(
            &app,
            &format!("/api/infra/v1/network/cities/{missing}/connectivity"),
            &jar,
            IP,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "city {missing}");
        assert_eq!(error["error"]["code"], "not_found");
    }

    sqlx::query(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_city_id, to_city_id,
             from_country_code, to_country_code, geometry_kind, is_approximate,
             geom, confidence, active
         )
         SELECT $1, 'WIKIDATA', 'wikidata:seg:' || g, $2, $3, 'PL', 'DE',
                'STRAIGHT_APPROX', true,
                ST_GeomFromText('LINESTRING(21.0122 52.2297, 13.405 52.52)', 4326),
                'UNKNOWN', true
         FROM generate_series(1, 205) AS g",
    )
    .bind(fixtures.route_e)
    .bind(fixtures.pl_city)
    .bind(fixtures.de_city)
    .execute(&pool)
    .await
    .expect("insert extra connectivity segments");

    let limited = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
        &jar,
        IP,
    )
    .await;
    let limited_routes = limited["routes"].as_array().expect("routes");
    assert_eq!(limited_routes.len(), 200);
    assert_eq!(limited_routes[0]["route_name"], "Alpha Fiber");
    assert_eq!(limited_routes[1]["route_name"], "Beta Cable");
    assert_eq!(limited_routes[2]["route_name"], "Delta Metadata Route");
    assert_eq!(
        limited_routes[199]["route_name"], "Delta Metadata Route",
        "sorted by route_name, route_id, segment_id with limit 200"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_route_detail_caps_segments_and_landings_at_100(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    sqlx::query(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_city_id, to_city_id,
             from_country_code, to_country_code, geometry_kind, is_approximate,
             geom, confidence, active
         )
         SELECT $1, 'OSM', 'cap-seg:' || g, $2, $3, 'PL', 'DE', 'SOURCE_GEOMETRY',
                false,
                ST_SetSRID(
                    ST_MakeLine(ST_MakePoint(21.0, 52.0), ST_MakePoint(21.1, 52.1)),
                    4326
                ),
                'HIGH', true
         FROM generate_series(1, 105) AS g",
    )
    .bind(fixtures.route_a)
    .bind(fixtures.pl_city)
    .bind(fixtures.de_city)
    .execute(&pool)
    .await
    .expect("insert 105 extra segments");

    sqlx::query(
        "WITH inserted AS (
             INSERT INTO network_landing_points (
                 source_key, external_id, name, country_code, scope, location,
                 location_precision, status, active
             )
             SELECT 'OSM', 'cap-landing:' || g, 'Cap Landing ' || g, 'PL', 'EUROPE',
                    ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
                    'APPROXIMATE', 'ACTIVE', true
             FROM generate_series(1, 105) AS g
             RETURNING id
         )
         INSERT INTO network_route_landings (
             route_id, landing_id, source_key, sequence, active
         )
         SELECT $1, id, 'OSM', (100 + row_number() OVER (ORDER BY id))::smallint, true
         FROM inserted",
    )
    .bind(fixtures.route_a)
    .execute(&pool)
    .await
    .expect("insert 105 extra route landings");

    let detail = get_json(&app, &format!("{ROUTES}/{}", fixtures.route_a), &jar, IP).await;
    assert_no_forbidden_keys(&detail);
    assert_eq!(
        detail["segments"].as_array().expect("segments").len(),
        100,
        "route detail segments cap"
    );
    assert_eq!(
        detail["landings"].as_array().expect("landings").len(),
        100,
        "route detail landings cap"
    );
}
