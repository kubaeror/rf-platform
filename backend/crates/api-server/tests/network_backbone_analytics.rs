//! Wave 7 network backbone analytics endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_backbone_analytics -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_routes::{
    BACKBONE, SOURCES, approx, assert_no_forbidden_keys, get, get_error, get_json, logged_in, seed,
    set_source_gate,
};
use common::{CookieJar, body_json};

const IP: &str = "198.51.100.230";
const ADMIN_USERNAME: &str = "network-backbone-admin";
const ADMIN_PASSWORD: &str = "network backbone password";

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

fn by_source<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .find(|row| row["source_key"] == key)
        .unwrap_or_else(|| panic!("missing by_source {key}: {body}"))
}

fn freshness<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .find(|row| row["key"] == key)
        .unwrap_or_else(|| panic!("missing freshness {key}: {body}"))
}

fn source<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|row| row["key"] == key)
        .unwrap_or_else(|| panic!("missing source {key}: {body}"))
}

fn assert_zero_totals(body: &Value) {
    for field in [
        "routes",
        "active_routes",
        "cross_border_routes",
        "submarine_cables",
        "terrestrial_fiber",
        "landing_points",
        "segments",
        "approximate_segments",
    ] {
        assert_eq!(body["totals"][field], 0, "totals.{field}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backbone_analytics_requires_auth_rejects_as_of_and_validates_filters(pool: PgPool) {
    let state = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = CookieJar::default();
    let response = get(&app, BACKBONE, &anonymous, IP).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "unauthorized");

    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let response = get(&app, BACKBONE, &jar, IP).await;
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

    let (status, error) = get_error(&app, &format!("{BACKBONE}?as_of=2026-01-01"), &jar, IP).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error["error"]["message"],
        "as_of is not supported for current data"
    );

    for uri in [
        format!("{BACKBONE}?country=POL"),
        format!("{BACKBONE}?country=P1"),
        format!("{BACKBONE}?route_type=BOGUS"),
        format!("{BACKBONE}?status=BOGUS"),
    ] {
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
async fn backbone_analytics_totals_ordering_sources_and_freshness(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, BACKBONE, &jar, IP).await;
    assert_no_forbidden_keys(&body);
    assert!(body["generated_at"].as_str().is_some());
    assert_eq!(body["gated"], false);

    let totals = &body["totals"];
    assert_eq!(totals["routes"], 3);
    assert_eq!(totals["active_routes"], 1, "status ACTIVE only");
    assert_eq!(totals["cross_border_routes"], 2);
    assert_eq!(totals["submarine_cables"], 1);
    assert_eq!(totals["terrestrial_fiber"], 2);
    assert_eq!(totals["landing_points"], 4, "OSM + EMODNET_HA active only");
    assert_eq!(totals["segments"], 2);
    assert_eq!(totals["approximate_segments"], 1);
    assert!(approx(&body["known_length_km"], 120.5));

    assert_eq!(
        body["by_status"],
        json!([
            {"status": "ACTIVE", "routes": 1},
            {"status": "PLANNED", "routes": 1},
            {"status": "UNKNOWN", "routes": 1}
        ])
    );

    let by_type = body["by_type"].as_array().expect("by_type");
    assert_eq!(by_type.len(), 2);
    assert_eq!(by_type[0]["route_type"], "SUBMARINE_CABLE");
    assert_eq!(by_type[0]["routes"], 1);
    assert_eq!(by_type[0]["known_length_km"], Value::Null);
    assert_eq!(by_type[1]["route_type"], "TERRESTRIAL_FIBER");
    assert_eq!(by_type[1]["routes"], 2);
    assert!(approx(&by_type[1]["known_length_km"], 120.5));

    assert_eq!(
        body["top_owners"],
        json!([
            {"owner": "Operator B", "routes": 2},
            {"owner": "Operator A", "routes": 1}
        ])
    );

    let by_country = body["by_country"].as_array().expect("by_country");
    assert_eq!(by_country.len(), 2);
    assert_eq!(by_country[0]["country_code"], "PL");
    assert_eq!(by_country[0]["country_name_pl"], "Polska");
    assert_eq!(by_country[0]["routes"], 3);
    assert_eq!(by_country[0]["submarine_cables"], 1);
    assert_eq!(by_country[0]["cross_border_routes"], 2);
    assert_eq!(by_country[0]["landings"], 2);
    assert_eq!(by_country[1]["country_code"], "DE");
    assert_eq!(by_country[1]["country_name_pl"], "Niemcy");
    assert_eq!(by_country[1]["routes"], 2);
    assert_eq!(by_country[1]["submarine_cables"], 1);
    assert_eq!(by_country[1]["cross_border_routes"], 2);
    assert_eq!(by_country[1]["landings"], 1);

    let by_source_keys: Vec<&str> = body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .map(|row| row["source_key"].as_str().expect("source_key"))
        .collect();
    let freshness_keys: Vec<&str> = body["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .map(|row| row["key"].as_str().expect("key"))
        .collect();
    assert_eq!(by_source_keys, freshness_keys);
    assert_eq!(
        by_source_keys,
        expected_source_keys(&pool)
            .await
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        "by_source must list every seeded network catalog source in key order"
    );

    let osm = by_source(&body, "OSM");
    assert_eq!(osm["routes"], 1);
    assert_eq!(osm["landings"], 1);
    assert_eq!(osm["data_available"], true);
    let emodnet = by_source(&body, "EMODNET_HA");
    assert_eq!(emodnet["routes"], 1);
    assert_eq!(emodnet["landings"], 3);
    assert_eq!(emodnet["data_available"], true);
    let wikidata = by_source(&body, "WIKIDATA");
    assert_eq!(wikidata["routes"], 1);
    assert_eq!(wikidata["landings"], 0);
    assert_eq!(wikidata["data_available"], true);
    let ofds = by_source(&body, "OPEN_FIBRE_DATA");
    assert_eq!(ofds["routes"], 0, "pending source rows hidden");
    assert_eq!(ofds["landings"], 0);
    assert_eq!(ofds["data_available"], false);
    let pending = by_source(&body, "TEST_PENDING");
    assert_eq!(pending["routes"], 0);
    assert_eq!(pending["landings"], 0);
    assert_eq!(pending["data_available"], false);

    assert_eq!(freshness(&body, "OSM")["enabled"], true);
    assert_eq!(freshness(&body, "OSM")["license_status"], "approved");
    assert_eq!(freshness(&body, "OSM")["record_count"], 2);
    assert_eq!(freshness(&body, "OSM")["data_available"], true);
    let emodnet_source = freshness(&body, "EMODNET_HA");
    assert_eq!(emodnet_source["record_count"], 4);
    assert_eq!(emodnet_source["data_available"], true);
    let wikidata_source = freshness(&body, "WIKIDATA");
    assert_eq!(wikidata_source["record_count"], 1);
    assert_eq!(wikidata_source["data_available"], true);
    let ofds_source = freshness(&body, "OPEN_FIBRE_DATA");
    assert_eq!(ofds_source["license_status"], "pending");
    assert_eq!(ofds_source["data_available"], false);
    assert_eq!(ofds_source["record_count"], 2);
    assert!(ofds_source.get("consent_reference").is_none());
    assert!(ofds_source.get("raw").is_none());

    let serialized = serde_json::to_string(&body).expect("serialize");
    for forbidden in [
        "known_capacity_gbps",
        "capacity_gbps",
        "latency",
        "\"raw\"",
        "\"email\"",
        "\"phone\"",
        "\"notes\"",
        "\"consent_reference\"",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "forbidden field {forbidden} leaked: {serialized}"
        );
    }

    // Duplicate owners within one route must not inflate the distinct-route
    // owner count.
    sqlx::query(
        "UPDATE network_routes SET owners = ARRAY['Operator B', 'Operator B'] WHERE id = $1",
    )
    .bind(fixtures.route_b)
    .execute(&pool)
    .await
    .expect("duplicate owners");
    let deduped = get_json(&app, BACKBONE, &jar, IP).await;
    assert_eq!(
        deduped["top_owners"],
        json!([
            {"owner": "Operator B", "routes": 2},
            {"owner": "Operator A", "routes": 1}
        ])
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backbone_analytics_country_type_and_status_filters(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let pl = get_json(&app, &format!("{BACKBONE}?country=pl"), &jar, IP).await;
    assert_no_forbidden_keys(&pl);
    assert_eq!(pl["gated"], false);
    assert_eq!(pl["totals"]["routes"], 3);
    assert_eq!(pl["totals"]["active_routes"], 1);
    assert_eq!(pl["totals"]["cross_border_routes"], 2);
    assert_eq!(pl["totals"]["submarine_cables"], 1);
    assert_eq!(pl["totals"]["terrestrial_fiber"], 2);
    assert_eq!(pl["totals"]["landing_points"], 2);
    assert_eq!(pl["totals"]["segments"], 2);
    assert_eq!(pl["totals"]["approximate_segments"], 1);
    assert!(approx(&pl["known_length_km"], 120.5));
    assert_eq!(pl["by_country"].as_array().expect("by_country").len(), 1);
    assert_eq!(pl["by_country"][0]["country_code"], "PL");
    assert_eq!(pl["by_country"][0]["routes"], 3);
    assert_eq!(pl["by_country"][0]["landings"], 2);
    assert_eq!(pl["top_owners"].as_array().expect("owners").len(), 2);
    assert_eq!(by_source(&pl, "OSM")["routes"], 1);
    assert_eq!(by_source(&pl, "OSM")["landings"], 1);
    assert_eq!(by_source(&pl, "EMODNET_HA")["routes"], 1);
    assert_eq!(by_source(&pl, "EMODNET_HA")["landings"], 1);
    assert_eq!(by_source(&pl, "WIKIDATA")["routes"], 1);
    assert_eq!(by_source(&pl, "WIKIDATA")["landings"], 0);

    let de = get_json(&app, &format!("{BACKBONE}?country=DE"), &jar, IP).await;
    assert_eq!(de["totals"]["routes"], 2);
    assert_eq!(de["totals"]["active_routes"], 1);
    assert_eq!(de["totals"]["cross_border_routes"], 2);
    assert_eq!(de["totals"]["submarine_cables"], 1);
    assert_eq!(de["totals"]["terrestrial_fiber"], 1);
    assert_eq!(de["totals"]["landing_points"], 1);
    assert_eq!(de["totals"]["segments"], 2);
    assert_eq!(de["totals"]["approximate_segments"], 1);
    assert!(approx(&de["known_length_km"], 120.5));
    assert_eq!(de["by_country"].as_array().expect("by_country").len(), 1);
    assert_eq!(de["by_country"][0]["country_code"], "DE");
    assert_eq!(de["by_country"][0]["routes"], 2);
    assert_eq!(de["by_country"][0]["landings"], 1);
    assert_eq!(
        de["by_status"],
        json!([
            {"status": "ACTIVE", "routes": 1},
            {"status": "PLANNED", "routes": 1}
        ])
    );
    let de_types = de["by_type"].as_array().expect("by_type");
    assert_eq!(de_types.len(), 2);
    assert_eq!(de_types[0]["route_type"], "SUBMARINE_CABLE");
    assert_eq!(de_types[0]["routes"], 1);
    assert_eq!(de_types[0]["known_length_km"], Value::Null);
    assert_eq!(de_types[1]["route_type"], "TERRESTRIAL_FIBER");
    assert_eq!(de_types[1]["routes"], 1);
    assert!(approx(&de_types[1]["known_length_km"], 120.5));
    assert_eq!(by_source(&de, "OSM")["landings"], 0);
    assert_eq!(by_source(&de, "EMODNET_HA")["landings"], 1);

    let fr = get_json(&app, &format!("{BACKBONE}?country=FR"), &jar, IP).await;
    assert_eq!(fr["gated"], false);
    assert_zero_totals(&fr);
    assert_eq!(fr["known_length_km"], Value::Null);
    assert_eq!(fr["by_country"], json!([]));
    assert_eq!(fr["by_status"], json!([]));
    assert_eq!(fr["by_type"], json!([]));
    assert_eq!(fr["top_owners"], json!([]));
    assert_eq!(by_source(&fr, "OSM")["routes"], 0);
    assert_eq!(by_source(&fr, "OSM")["landings"], 0);
    assert_eq!(freshness(&fr, "OSM")["data_available"], true);

    let submarine = get_json(
        &app,
        &format!("{BACKBONE}?route_type=SUBMARINE_CABLE"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(submarine["totals"]["routes"], 1);
    assert_eq!(submarine["totals"]["active_routes"], 0);
    assert_eq!(submarine["totals"]["cross_border_routes"], 1);
    assert_eq!(submarine["totals"]["submarine_cables"], 1);
    assert_eq!(submarine["totals"]["terrestrial_fiber"], 0);
    assert_eq!(
        submarine["totals"]["landing_points"], 4,
        "landings ignore route type filter"
    );
    assert_eq!(submarine["totals"]["segments"], 1);
    assert_eq!(submarine["totals"]["approximate_segments"], 1);
    assert_eq!(submarine["known_length_km"], Value::Null);
    assert_eq!(
        submarine["by_status"],
        json!([{"status": "PLANNED", "routes": 1}])
    );
    assert_eq!(
        submarine["by_type"],
        json!([{
            "route_type": "SUBMARINE_CABLE",
            "routes": 1,
            "known_length_km": null
        }])
    );
    assert_eq!(
        submarine["top_owners"],
        json!([{"owner": "Operator B", "routes": 1}])
    );
    let submarine_countries = submarine["by_country"].as_array().expect("by_country");
    assert_eq!(submarine_countries.len(), 2);
    assert_eq!(submarine_countries[0]["country_code"], "PL");
    assert_eq!(submarine_countries[0]["routes"], 1);
    assert_eq!(submarine_countries[0]["submarine_cables"], 1);
    assert_eq!(submarine_countries[0]["cross_border_routes"], 1);
    assert_eq!(submarine_countries[0]["landings"], 2);
    assert_eq!(submarine_countries[1]["country_code"], "DE");
    assert_eq!(submarine_countries[1]["routes"], 1);
    assert_eq!(submarine_countries[1]["landings"], 1);
    assert_eq!(by_source(&submarine, "EMODNET_HA")["routes"], 1);
    assert_eq!(by_source(&submarine, "EMODNET_HA")["landings"], 3);
    assert_eq!(by_source(&submarine, "OSM")["routes"], 0);
    assert_eq!(by_source(&submarine, "OSM")["landings"], 1);

    let active = get_json(&app, &format!("{BACKBONE}?status=ACTIVE"), &jar, IP).await;
    assert_eq!(active["totals"]["routes"], 1);
    assert_eq!(active["totals"]["active_routes"], 1);
    assert_eq!(active["totals"]["cross_border_routes"], 1);
    assert_eq!(active["totals"]["submarine_cables"], 0);
    assert_eq!(active["totals"]["terrestrial_fiber"], 1);
    assert_eq!(active["totals"]["landing_points"], 4);
    assert_eq!(active["totals"]["segments"], 1);
    assert_eq!(active["totals"]["approximate_segments"], 0);
    assert!(approx(&active["known_length_km"], 120.5));
    assert_eq!(
        active["by_status"],
        json!([{"status": "ACTIVE", "routes": 1}])
    );
    assert_eq!(
        active["top_owners"],
        json!([
            {"owner": "Operator A", "routes": 1},
            {"owner": "Operator B", "routes": 1}
        ])
    );
    assert_eq!(
        active["by_type"],
        json!([{
            "route_type": "TERRESTRIAL_FIBER",
            "routes": 1,
            "known_length_km": 120.5
        }])
    );

    let planned = get_json(&app, &format!("{BACKBONE}?status=PLANNED"), &jar, IP).await;
    assert_eq!(planned["totals"]["routes"], 1);
    assert_eq!(planned["totals"]["active_routes"], 0);
    assert_eq!(planned["totals"]["submarine_cables"], 1);
    assert_eq!(planned["totals"]["landing_points"], 4);
    assert_eq!(planned["totals"]["segments"], 1);
    assert_eq!(planned["totals"]["approximate_segments"], 1);
    assert_eq!(planned["known_length_km"], Value::Null);
    assert_eq!(
        planned["by_status"],
        json!([{"status": "PLANNED", "routes": 1}])
    );
    assert_eq!(
        planned["by_type"],
        json!([{
            "route_type": "SUBMARINE_CABLE",
            "routes": 1,
            "known_length_km": null
        }])
    );

    let combined = get_json(
        &app,
        &format!("{BACKBONE}?country=DE&route_type=SUBMARINE_CABLE&status=PLANNED"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(combined["totals"]["routes"], 1);
    assert_eq!(combined["totals"]["landing_points"], 1);
    assert_eq!(combined["totals"]["segments"], 1);
    assert_eq!(
        combined["by_country"].as_array().expect("by_country").len(),
        1
    );
    assert_eq!(combined["by_country"][0]["country_code"], "DE");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backbone_analytics_gated_true_when_all_backbone_sources_unavailable(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    set_source_gate(&state.db, "OSM", false, "approved").await;
    set_source_gate(&state.db, "EMODNET_HA", false, "approved").await;
    set_source_gate(&state.db, "WIKIDATA", false, "approved").await;

    let gated = get_json(&app, BACKBONE, &jar, IP).await;
    assert_no_forbidden_keys(&gated);
    assert_eq!(gated["gated"], true);
    assert_zero_totals(&gated);
    assert_eq!(gated["known_length_km"], Value::Null);
    assert_eq!(gated["by_country"], json!([]));
    assert_eq!(gated["by_status"], json!([]));
    assert_eq!(gated["by_type"], json!([]));
    assert_eq!(gated["top_owners"], json!([]));
    for key in [
        "OSM",
        "EMODNET_HA",
        "WIKIDATA",
        "OPEN_FIBRE_DATA",
        "TEST_PENDING",
    ] {
        let row = by_source(&gated, key);
        assert_eq!(row["routes"], 0, "{key}");
        assert_eq!(row["landings"], 0, "{key}");
        assert_eq!(row["data_available"], false, "{key}");
    }
    let freshness_rows = gated["freshness"].as_array().expect("freshness");
    let freshness_keys: Vec<String> = freshness_rows
        .iter()
        .map(|row| row["key"].as_str().expect("key").to_string())
        .collect();
    assert_eq!(
        freshness_keys,
        expected_source_keys(&pool).await,
        "all NETWORK_INFRA + OSM/EMODNET_HA sources stay listed in key order"
    );
    assert_eq!(freshness(&gated, "OSM")["enabled"], false);
    assert_eq!(freshness(&gated, "OSM")["data_available"], false);
    assert_eq!(freshness(&gated, "OSM")["record_count"], 2);
    assert_eq!(freshness(&gated, "EMODNET_HA")["enabled"], false);
    assert_eq!(freshness(&gated, "EMODNET_HA")["data_available"], false);
    assert_eq!(freshness(&gated, "EMODNET_HA")["record_count"], 4);
    assert_eq!(freshness(&gated, "WIKIDATA")["enabled"], false);
    assert_eq!(freshness(&gated, "WIKIDATA")["data_available"], false);
    assert_eq!(
        freshness(&gated, "OPEN_FIBRE_DATA")["license_status"],
        "pending"
    );
    assert_eq!(
        freshness(&gated, "OPEN_FIBRE_DATA")["data_available"],
        false
    );

    // Any approved+enabled backbone source makes the response ungated even if
    // it only exposes routes without segments/landings.
    set_source_gate(&state.db, "WIKIDATA", true, "approved").await;
    let ungated = get_json(&app, BACKBONE, &jar, IP).await;
    assert_eq!(ungated["gated"], false);
    assert_eq!(ungated["totals"]["routes"], 1);
    assert_eq!(ungated["totals"]["active_routes"], 0);
    assert_eq!(ungated["totals"]["cross_border_routes"], 0);
    assert_eq!(ungated["totals"]["landing_points"], 0);
    assert_eq!(ungated["totals"]["segments"], 0);
    assert_eq!(ungated["known_length_km"], Value::Null);
    assert_eq!(ungated["by_country"], json!([]));
    assert_eq!(
        ungated["by_status"],
        json!([{"status": "UNKNOWN", "routes": 1}])
    );

    // Enabling the pending Open Fibre Data source exposes its rows.
    set_source_gate(&state.db, "OPEN_FIBRE_DATA", true, "approved").await;
    let with_ofds = get_json(&app, BACKBONE, &jar, IP).await;
    assert_eq!(with_ofds["gated"], false);
    assert_eq!(with_ofds["totals"]["routes"], 2);
    assert_eq!(with_ofds["totals"]["active_routes"], 1);
    assert_eq!(with_ofds["totals"]["terrestrial_fiber"], 2);
    assert_eq!(with_ofds["totals"]["segments"], 1);
    assert_eq!(with_ofds["totals"]["approximate_segments"], 1);
    assert!(approx(&with_ofds["known_length_km"], 999.0));
    assert_eq!(by_source(&with_ofds, "OPEN_FIBRE_DATA")["routes"], 1);
    assert_eq!(by_source(&with_ofds, "OPEN_FIBRE_DATA")["landings"], 0);
    assert_eq!(
        by_source(&with_ofds, "OPEN_FIBRE_DATA")["data_available"],
        true
    );

    set_source_gate(&state.db, "OPEN_FIBRE_DATA", false, "pending").await;
    set_source_gate(&state.db, "OSM", true, "approved").await;
    set_source_gate(&state.db, "EMODNET_HA", true, "approved").await;
    let restored = get_json(&app, BACKBONE, &jar, IP).await;
    assert_eq!(restored["gated"], false);
    assert_eq!(restored["totals"]["routes"], 3);
    assert_eq!(restored["totals"]["landing_points"], 4);

    // `/network/sources` stays source-gated and reports new route/landing
    // counts plus availability flags without leaking secrets.
    let sources = get_json(&app, SOURCES, &jar, IP).await;
    assert_no_forbidden_keys(&sources);
    let osm = source(&sources, "OSM");
    assert_eq!(osm["enabled"], true);
    assert_eq!(osm["record_count"], 2);
    assert_eq!(osm["data_available"], true);
    let emodnet = source(&sources, "EMODNET_HA");
    assert_eq!(emodnet["record_count"], 4);
    assert_eq!(emodnet["data_available"], true);
    let ofds = source(&sources, "OPEN_FIBRE_DATA");
    assert_eq!(ofds["license_status"], "pending");
    assert_eq!(ofds["record_count"], 2);
    assert_eq!(ofds["data_available"], false);

    set_source_gate(&state.db, "OSM", false, "approved").await;
    let gated_sources = get_json(&app, SOURCES, &jar, IP).await;
    let osm_off = source(&gated_sources, "OSM");
    assert_eq!(osm_off["enabled"], false);
    assert_eq!(osm_off["record_count"], 2);
    assert_eq!(osm_off["data_available"], false);
    assert_eq!(by_source(&restored, "OSM")["data_available"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backbone_analytics_requires_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent_keys, set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.250",
        "network-backbone-consent-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.250";
    let _fixtures = seed(&pool).await;
    let keys = ["OSM", "EMODNET_HA", "WIKIDATA"];
    set_complete_consent_keys(&state.db, &keys).await;

    let body = get_json(&app, BACKBONE, &jar, ip).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["gated"], false);
    assert_eq!(body["totals"]["routes"], 3);
    assert_eq!(body["totals"]["active_routes"], 1);
    assert_eq!(body["totals"]["landing_points"], 4);
    assert_eq!(body["totals"]["segments"], 2);
    assert!(approx(&body["known_length_km"], 120.5));
    assert_eq!(by_source(&body, "OSM")["routes"], 1);
    assert_eq!(by_source(&body, "OSM")["landings"], 1);
    assert_eq!(by_source(&body, "OSM")["data_available"], true);
    assert_eq!(by_source(&body, "EMODNET_HA")["routes"], 1);
    assert_eq!(by_source(&body, "EMODNET_HA")["landings"], 3);
    assert_eq!(by_source(&body, "EMODNET_HA")["data_available"], true);

    drop_consent_constraint(&state.db).await;
    for variant in 0..3 {
        for key in keys {
            set_incomplete_consent_variant(&state.db, key, variant).await;
        }
        let body = get_json(&app, BACKBONE, &jar, ip).await;
        assert_no_forbidden_keys(&body);
        assert_eq!(body["gated"], true, "variant {variant}");
        assert_zero_totals(&body);
        assert_eq!(body["known_length_km"], Value::Null);
        assert_eq!(body["by_country"], json!([]));
        assert_eq!(body["by_status"], json!([]));
        assert_eq!(body["by_type"], json!([]));
        assert_eq!(body["top_owners"], json!([]));
        for key in ["OSM", "EMODNET_HA", "WIKIDATA"] {
            assert_eq!(
                by_source(&body, key)["routes"],
                0,
                "{key} variant {variant}"
            );
            assert_eq!(
                by_source(&body, key)["landings"],
                0,
                "{key} variant {variant}"
            );
            assert_eq!(
                by_source(&body, key)["data_available"],
                false,
                "{key} variant {variant}"
            );
            assert_eq!(
                freshness(&body, key)["data_available"],
                false,
                "{key} variant {variant}"
            );
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backbone_analytics_known_length_second_route_and_top_owner_country_limits(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    sqlx::query(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, length_km, confidence, active
         ) VALUES (
             'OSM', 'osm:route:second', 'Second Known Route', 'second known route',
             'TERRESTRIAL_FIBER', 'ACTIVE', false, ARRAY[]::text[], 10.0, 'HIGH', true
         )",
    )
    .execute(&pool)
    .await
    .expect("insert second known-length route");

    sqlx::query(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, confidence, active
         )
         SELECT 'OSM', 'owner:route:' || g, 'Owner Route ' || g,
                lower('owner route ' || g), 'TERRESTRIAL_FIBER', 'ACTIVE', false,
                ARRAY['Owner ' || lpad(g::text, 2, '0')], 'HIGH', true
         FROM generate_series(1, 25) AS g",
    )
    .execute(&pool)
    .await
    .expect("insert 25 owner routes");

    sqlx::query(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope, location_precision,
             status, active
         )
         SELECT 'OSM', 'country-landing:' || code, 'Country Landing ' || code, code,
                'EUROPE', 'UNKNOWN', 'ACTIVE', true
         FROM geo_countries
         WHERE code NOT IN ('PL', 'DE')",
    )
    .execute(&pool)
    .await
    .expect("insert landings for all 50 countries");

    let body = get_json(&app, BACKBONE, &jar, IP).await;
    assert_no_forbidden_keys(&body);
    assert!(approx(&body["known_length_km"], 130.5));
    let by_type = body["by_type"].as_array().expect("by_type");
    let terrestrial = by_type
        .iter()
        .find(|row| row["route_type"] == "TERRESTRIAL_FIBER")
        .expect("terrestrial type");
    assert!(approx(&terrestrial["known_length_km"], 130.5));

    let top_owners = body["top_owners"].as_array().expect("top_owners");
    assert_eq!(top_owners.len(), 20, "top_owners LIMIT 20");
    assert_eq!(top_owners[0]["owner"], "Operator B");
    assert_eq!(top_owners[0]["routes"], 2);
    assert_eq!(top_owners[1]["owner"], "Operator A");
    assert_eq!(top_owners[1]["routes"], 1);
    for index in 0..18 {
        assert_eq!(
            top_owners[index + 2]["owner"],
            format!("Owner {:02}", index + 1)
        );
        assert_eq!(top_owners[index + 2]["routes"], 1);
    }

    let all_codes: Vec<String> =
        sqlx::query_scalar::<_, String>("SELECT code FROM geo_countries ORDER BY code ASC")
            .fetch_all(&pool)
            .await
            .expect("geo country codes");
    assert_eq!(all_codes.len(), 50);
    let mut expected_codes = vec!["PL".to_string(), "DE".to_string()];
    expected_codes.extend(
        all_codes
            .into_iter()
            .filter(|code| code != "PL" && code != "DE"),
    );
    let by_country = body["by_country"].as_array().expect("by_country");
    assert_eq!(by_country.len(), 50, "all 50 seeded countries returned");
    let returned_codes: Vec<String> = by_country
        .iter()
        .map(|row| row["country_code"].as_str().expect("code").to_string())
        .collect();
    assert_eq!(returned_codes, expected_codes);
    assert_eq!(by_country[0]["routes"], 3);
    assert_eq!(by_country[0]["landings"], 2);
    assert_eq!(by_country[1]["routes"], 2);
    assert_eq!(by_country[1]["landings"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backbone_gate_derives_from_all_route_and_landing_sources(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;
    for key in ["OSM", "EMODNET_HA", "WIKIDATA", "OPEN_FIBRE_DATA"] {
        set_source_gate(&state.db, key, false, "pending").await;
    }
    let gated = get_json(&app, BACKBONE, &jar, IP).await;
    assert_eq!(gated["gated"], true);

    for key in ["TEST_BACKBONE_ROUTE_SRC", "TEST_BACKBONE_LANDING_SRC"] {
        sqlx::query(
            "INSERT INTO source_catalog (
                 key, name, category, license, attribution, terms_url, privacy_review,
                 enabled, auth_mode, key_free, license_status, consent_required,
                 data_freshness, refresh_interval_secs, daily_budget, stale_after_secs,
                 confidence
             ) VALUES (
                 $1, $2, 'NETWORK_INFRA', 'Test licence', 'Test attribution',
                 'https://example.test/terms', 'Brak danych osobowych; test', true,
                 'FREE_NO_KEY', true, 'approved', false, 'YEARLY', 31536000, 1,
                 31536000, 'LOW'
             )",
        )
        .bind(key)
        .bind(format!("Synthetic backbone source {key}"))
        .execute(&pool)
        .await
        .expect("insert synthetic backbone source");
    }
    sqlx::query(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, confidence, active
         ) VALUES (
             'TEST_BACKBONE_ROUTE_SRC', 'extra:route:1', 'Extra Route', 'extra route',
             'TERRESTRIAL_FIBER', 'ACTIVE', false, ARRAY[]::text[], 'LOW', true
         )",
    )
    .execute(&pool)
    .await
    .expect("insert extra route source row");

    let with_route_source = get_json(&app, BACKBONE, &jar, IP).await;
    assert_eq!(with_route_source["gated"], false);
    assert_eq!(with_route_source["totals"]["routes"], 1);
    assert_eq!(
        by_source(&with_route_source, "TEST_BACKBONE_ROUTE_SRC")["routes"],
        1
    );

    set_source_gate(&state.db, "TEST_BACKBONE_ROUTE_SRC", false, "pending").await;
    sqlx::query(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope, location_precision,
             status, active
         ) VALUES (
             'TEST_BACKBONE_LANDING_SRC', 'extra:landing:1', 'Extra Landing', 'PL',
             'EUROPE', 'UNKNOWN', 'ACTIVE', true
         )",
    )
    .execute(&pool)
    .await
    .expect("insert extra landing source row");
    let with_landing_source = get_json(&app, BACKBONE, &jar, IP).await;
    assert_eq!(with_landing_source["gated"], false);
    assert_eq!(with_landing_source["totals"]["routes"], 0);
    assert_eq!(with_landing_source["totals"]["landing_points"], 1);
    assert_eq!(
        by_source(&with_landing_source, "TEST_BACKBONE_LANDING_SRC")["landings"],
        1
    );

    set_source_gate(&state.db, "TEST_BACKBONE_LANDING_SRC", false, "pending").await;
    let gated_again = get_json(&app, BACKBONE, &jar, IP).await;
    assert_eq!(gated_again["gated"], true);
}
