//! Phase C8a amateur-network JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test amateur -- --ignored`
//!
//! The fixtures come from the worker fixtures through the real worker parsers;
//! no live network is contacted. Every response must omit the internal `raw`
//! marker and the API must remain read-only.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;

use api_server::app;

use common::amateur::{self, RAW_SENTINEL};
use common::{CookieJar, body_json, body_text, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.210";
const IP_SUMMARY: &str = "198.51.100.211";
const IP_GATES: &str = "198.51.100.212";
const IP_TALKGROUPS: &str = "198.51.100.213";
const IP_NODES: &str = "198.51.100.214";
const IP_REFLECTORS: &str = "198.51.100.215";
const IP_STALE: &str = "198.51.100.217";
const IP_OPTOUTS: &str = "198.51.100.218";
const IP_RAW_WRITES: &str = "198.51.100.216";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

fn item<'a>(body: &'a Value, key: &str, value: &str) -> &'a Value {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item[key] == value)
        .unwrap_or_else(|| panic!("missing item with {key}={value}: {body}"))
}

fn assert_no_raw(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    assert!(
        !serialized.contains(RAW_SENTINEL),
        "internal raw data must never reach an API response: {serialized}"
    );
    assert!(
        !serialized.contains("\"raw\""),
        "the raw column must not be selected: {serialized}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_api_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for uri in [
        "/api/v1/amateur/summary",
        "/api/v1/amateur/networks",
        "/api/v1/amateur/talkgroups",
        "/api/v1/amateur/nodes",
        "/api/v1/amateur/nodes/PZK/1906",
        "/api/v1/amateur/reflectors",
    ] {
        let response = get(&app, uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_summary_and_networks_report_counts_gates_and_licences(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SUMMARY,
        "amateur-summary-admin",
        "amateur summary password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    let summary = body_json(get(&app, "/api/v1/amateur/summary", &jar, IP_SUMMARY).await).await;
    assert_no_raw(&summary);

    assert_eq!(
        summary["total_nodes"],
        fixtures.pzk_nodes + fixtures.allstar_nodes
    );
    assert_eq!(summary["total_talkgroups"], fixtures.talkgroups);
    assert_eq!(
        summary["total_reflectors"], fixtures.m17_poland_reflectors,
        "summary counts reflectors inside the default PL scope"
    );
    assert!(!summary["last_success_at"].is_null());
    assert_eq!(summary["stale"], false);

    let networks = summary["networks"].as_array().expect("summary networks");
    assert_eq!(networks.len(), 5, "all five networks are catalogued");

    let pzk = networks
        .iter()
        .find(|network| network["network_id"] == "PZK")
        .expect("PZK network");
    assert_eq!(pzk["enabled"], true);
    assert_eq!(pzk["license_status"], "approved");
    assert_eq!(pzk["node_count"], fixtures.pzk_nodes);
    assert_eq!(pzk["talkgroup_count"], 0);
    assert_eq!(pzk["reflector_count"], 0);
    assert_eq!(pzk["source_key"], "PZK");
    assert_eq!(pzk["attribution"], "Dane: przemienniki.net / PZK");
    assert_eq!(pzk["terms_url"], "https://przemienniki.net/regulamin/");
    assert_eq!(pzk["stale"], false);

    let dvref = networks
        .iter()
        .find(|network| network["network_id"] == "DVREF")
        .expect("DVREF network");
    assert_eq!(dvref["enabled"], false);
    assert_eq!(dvref["node_count"], 0);
    assert_eq!(dvref["talkgroup_count"], 0);
    assert_eq!(
        dvref["reflector_count"], 0,
        "a seeded DVRef row is hidden while the source is disabled"
    );

    let modes = summary["modes"].as_array().expect("mode counts");
    let mode_count = |mode: &str| -> i64 {
        modes
            .iter()
            .find(|entry| entry["mode"] == mode)
            .and_then(|entry| entry["node_count"].as_i64())
            .unwrap_or_default()
    };
    assert_eq!(mode_count("FM"), 3);
    assert_eq!(mode_count("DMR"), 2);
    assert_eq!(mode_count("D-STAR"), 1);
    assert_eq!(mode_count("C4FM"), 1);
    assert_eq!(mode_count("AllStar"), fixtures.allstar_nodes);

    let global = body_json(
        get(
            &app,
            "/api/v1/amateur/summary?country=all",
            &jar,
            IP_SUMMARY,
        )
        .await,
    )
    .await;
    assert_eq!(
        global["total_reflectors"], fixtures.m17_reflectors,
        "country=all opens the global reflector scope"
    );
    let global_m17 = global["networks"]
        .as_array()
        .expect("global networks")
        .iter()
        .find(|network| network["network_id"] == "M17")
        .expect("global M17 network");
    assert_eq!(global_m17["reflector_count"], fixtures.m17_reflectors);

    amateur::age_enabled_freshness(&state.db, 100).await;
    let stale = body_json(get(&app, "/api/v1/amateur/summary", &jar, IP_SUMMARY).await).await;
    assert_eq!(stale["stale"], true);
    assert_eq!(stale["networks"][0]["stale"], true);

    let catalogue = body_json(get(&app, "/api/v1/amateur/networks", &jar, IP_SUMMARY).await).await;
    assert_no_raw(&catalogue);
    assert_eq!(catalogue["total"], 5);

    let pzk = item(&catalogue, "network_id", "PZK");
    assert_eq!(pzk["enabled"], true);
    assert_eq!(pzk["node_count"], fixtures.pzk_nodes);
    assert_eq!(
        pzk["license"],
        "PZK database rights (private/non-commercial only)"
    );
    assert!(
        pzk["attribution"]
            .as_str()
            .expect("attribution")
            .contains("przemienniki.net")
    );

    let allstar = item(&catalogue, "network_id", "ALLSTAR");
    assert_eq!(allstar["node_count"], fixtures.allstar_nodes);
    assert_eq!(allstar["license"], "CC BY-SA 4.0");

    let brandmeister = item(&catalogue, "network_id", "BRANDMEISTER");
    assert_eq!(brandmeister["talkgroup_count"], fixtures.talkgroups);

    let m17 = item(&catalogue, "network_id", "M17");
    assert_eq!(
        m17["reflector_count"], fixtures.m17_poland_reflectors,
        "the network catalogue uses the same PL default as the summary"
    );
    assert_eq!(m17["license"], "CC BY 4.0");

    let global_catalogue = body_json(
        get(
            &app,
            "/api/v1/amateur/networks?country=all",
            &jar,
            IP_SUMMARY,
        )
        .await,
    )
    .await;
    let global_m17 = item(&global_catalogue, "network_id", "M17");
    assert_eq!(global_m17["reflector_count"], fixtures.m17_reflectors);
    let global_brandmeister = item(&global_catalogue, "network_id", "BRANDMEISTER");
    assert_eq!(
        global_brandmeister["talkgroup_count"], fixtures.talkgroups,
        "talkgroups are global and ignore the country scope"
    );

    let dvref = item(&catalogue, "network_id", "DVREF");
    assert_eq!(dvref["enabled"], false);
    assert_eq!(dvref["reflector_count"], 0);

    let page = body_json(
        get(
            &app,
            "/api/v1/amateur/networks?limit=2&offset=1",
            &jar,
            IP_SUMMARY,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], 5);
    assert_eq!(page["items"].as_array().expect("items").len(), 2);
    assert_eq!(page["items"][0]["network_id"], "BRANDMEISTER");
    assert_eq!(page["items"][1]["network_id"], "DVREF");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_pending_and_disabled_sources_contribute_no_rows(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATES,
        "amateur-gate-admin",
        "amateur gate password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    amateur::set_source_gate(&state.db, "PZK", false, "approved").await;

    let summary = body_json(get(&app, "/api/v1/amateur/summary", &jar, IP_GATES).await).await;
    assert_eq!(summary["total_nodes"], fixtures.allstar_nodes);
    let pzk = summary["networks"]
        .as_array()
        .expect("networks")
        .iter()
        .find(|network| network["network_id"] == "PZK")
        .expect("PZK network");
    assert_eq!(pzk["enabled"], false);
    assert_eq!(pzk["node_count"], 0);

    let nodes =
        body_json(get(&app, "/api/v1/amateur/nodes?network=PZK", &jar, IP_GATES).await).await;
    assert_eq!(nodes["total"], 0, "disabled source rows are invisible");
    assert_eq!(nodes["items"].as_array().expect("items").len(), 0);

    let detail = get(&app, "/api/v1/amateur/nodes/PZK/1906", &jar, IP_GATES).await;
    assert_eq!(detail.status(), StatusCode::NOT_FOUND);

    let allstar = body_json(
        get(
            &app,
            "/api/v1/amateur/nodes?network=ALLSTAR",
            &jar,
            IP_GATES,
        )
        .await,
    )
    .await;
    assert_eq!(
        allstar["total"], fixtures.allstar_nodes,
        "other enabled sources keep returning partial data"
    );

    amateur::set_source_gate(&state.db, "PZK", true, "pending").await;

    let summary = body_json(get(&app, "/api/v1/amateur/summary", &jar, IP_GATES).await).await;
    assert_eq!(summary["total_nodes"], fixtures.allstar_nodes);
    let pzk = summary["networks"]
        .as_array()
        .expect("networks")
        .iter()
        .find(|network| network["network_id"] == "PZK")
        .expect("PZK network");
    assert_eq!(pzk["enabled"], false);
    assert_eq!(pzk["license_status"], "pending");
    assert_eq!(pzk["node_count"], 0);

    let nodes =
        body_json(get(&app, "/api/v1/amateur/nodes?network=PZK", &jar, IP_GATES).await).await;
    assert_eq!(nodes["total"], 0, "a pending licence hides stored rows");

    let detail = get(&app, "/api/v1/amateur/nodes/PZK/1906", &jar, IP_GATES).await;
    assert_eq!(detail.status(), StatusCode::NOT_FOUND);

    amateur::set_source_gate(&state.db, "PZK", true, "approved").await;
    amateur::set_network_enabled(&state.db, "PZK", false).await;

    let summary = body_json(get(&app, "/api/v1/amateur/summary", &jar, IP_GATES).await).await;
    assert_eq!(summary["total_nodes"], fixtures.allstar_nodes);
    let nodes =
        body_json(get(&app, "/api/v1/amateur/nodes?network=PZK", &jar, IP_GATES).await).await;
    assert_eq!(
        nodes["total"], 0,
        "the network enabled flag is a second gate"
    );

    // DVREF is disabled and pending. Its seeded reflector stays hidden until
    // both the source and network gates are deliberately opened.
    let reflectors = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?network=DVREF",
            &jar,
            IP_GATES,
        )
        .await,
    )
    .await;
    assert_eq!(reflectors["total"], 0);

    amateur::set_source_gate(&state.db, "DVREF", true, "approved").await;
    let still_network_disabled = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?network=DVREF",
            &jar,
            IP_GATES,
        )
        .await,
    )
    .await;
    assert_eq!(still_network_disabled["total"], 0);

    amateur::set_network_enabled(&state.db, "DVREF", true).await;
    let opened = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?network=DVREF",
            &jar,
            IP_GATES,
        )
        .await,
    )
    .await;
    assert_eq!(opened["total"], 1);
    assert_eq!(opened["items"][0]["designator"], "YSF-TEST");

    amateur::set_source_gate(&state.db, "DVREF", false, "approved").await;
    let closed_again = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?network=DVREF",
            &jar,
            IP_GATES,
        )
        .await,
    )
    .await;
    assert_eq!(closed_again["total"], 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_talkgroups_filter_and_paginate_stably(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_TALKGROUPS,
        "amateur-talkgroup-admin",
        "amateur talkgroup password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    let all = get(&app, "/api/v1/amateur/talkgroups", &jar, IP_TALKGROUPS).await;
    assert_eq!(all.status(), StatusCode::OK);
    let all = body_json(all).await;
    assert_no_raw(&all);
    assert_eq!(all["total"], fixtures.talkgroups);
    assert_eq!(all["items"][0]["network_id"], "BRANDMEISTER");
    assert_eq!(all["items"][0]["tgid"], 260);
    assert_eq!(all["items"][0]["external_id"], "260");
    assert_eq!(all["items"][1]["tgid"], 2600);
    assert_eq!(all["items"][2]["tgid"], 2601);
    assert_eq!(all["items"][0]["attribution"], "Dane: BrandMeister");
    assert!(
        all["items"][0].get("license").is_some(),
        "talkgroups expose the source/network licence field"
    );

    let by_network = body_json(
        get(
            &app,
            "/api/v1/amateur/talkgroups?network=brandmeister",
            &jar,
            IP_TALKGROUPS,
        )
        .await,
    )
    .await;
    assert_eq!(by_network["total"], fixtures.talkgroups);

    let unknown = body_json(
        get(
            &app,
            "/api/v1/amateur/talkgroups?network=ALLSTAR",
            &jar,
            IP_TALKGROUPS,
        )
        .await,
    )
    .await;
    assert_eq!(unknown["total"], 0);

    let search = body_json(
        get(
            &app,
            "/api/v1/amateur/talkgroups?q=REGIONAL",
            &jar,
            IP_TALKGROUPS,
        )
        .await,
    )
    .await;
    assert_eq!(search["total"], 1);
    assert_eq!(search["items"][0]["tgid"], 2601);
    assert_eq!(search["items"][0]["name"], "Regional SP1");

    let none = body_json(
        get(
            &app,
            "/api/v1/amateur/talkgroups?q=does-not-exist",
            &jar,
            IP_TALKGROUPS,
        )
        .await,
    )
    .await;
    assert_eq!(none["total"], 0);

    let page = body_json(
        get(
            &app,
            "/api/v1/amateur/talkgroups?limit=1&offset=1",
            &jar,
            IP_TALKGROUPS,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], fixtures.talkgroups);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);
    assert_eq!(page["items"][0]["tgid"], 2600);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_nodes_filter_by_network_mode_status_country_bbox_and_detail(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_NODES,
        "amateur-node-admin",
        "amateur node password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    let all = get(&app, "/api/v1/amateur/nodes", &jar, IP_NODES).await;
    assert_eq!(all.status(), StatusCode::OK);
    let all = body_json(all).await;
    assert_no_raw(&all);
    assert_eq!(all["total"], fixtures.pzk_nodes + fixtures.allstar_nodes);
    assert!(
        all["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|node| node["country_code"] == "PL"),
        "the node list defaults to Poland"
    );

    let global =
        body_json(get(&app, "/api/v1/amateur/nodes?country=all", &jar, IP_NODES).await).await;
    assert_eq!(
        global["total"],
        fixtures.pzk_nodes + fixtures.allstar_nodes,
        "country=all browses the full node catalogue"
    );

    let by_network =
        body_json(get(&app, "/api/v1/amateur/nodes?network=PZK", &jar, IP_NODES).await).await;
    assert_eq!(by_network["total"], fixtures.pzk_nodes);

    let allstar = body_json(
        get(
            &app,
            "/api/v1/amateur/nodes?network=ALLSTAR",
            &jar,
            IP_NODES,
        )
        .await,
    )
    .await;
    assert_eq!(allstar["total"], fixtures.allstar_nodes);
    assert_eq!(allstar["items"][0]["modes"][0], "AllStar");
    assert!(allstar["items"][0]["lat"].is_null());
    assert!(allstar["items"][0]["lon"].is_null());
    assert!(allstar["items"][0]["freq_hz"].is_null());

    for (mode, expected) in [("dmr", 2), ("D-STAR", 1), ("allstar", 2), ("FM", 3)] {
        let filtered = body_json(
            get(
                &app,
                &format!("/api/v1/amateur/nodes?mode={mode}"),
                &jar,
                IP_NODES,
            )
            .await,
        )
        .await;
        assert_eq!(filtered["total"], expected, "mode={mode}");
    }

    for (status, expected) in [("on_air", 3), ("building", 1), ("off_air", 0)] {
        let filtered = body_json(
            get(
                &app,
                &format!("/api/v1/amateur/nodes?status={status}"),
                &jar,
                IP_NODES,
            )
            .await,
        )
        .await;
        assert_eq!(filtered["total"], expected, "status={status}");
    }

    let search =
        body_json(get(&app, "/api/v1/amateur/nodes?q=SZCZECIN", &jar, IP_NODES).await).await;
    assert_eq!(search["total"], 1);
    assert_eq!(search["items"][0]["callsign"], "SR1ASR");

    let callsign =
        body_json(get(&app, "/api/v1/amateur/nodes?q=SP9TT", &jar, IP_NODES).await).await;
    assert_eq!(callsign["total"], 1);
    assert_eq!(callsign["items"][0]["network_id"], "ALLSTAR");

    let bbox = body_json(
        get(
            &app,
            "/api/v1/amateur/nodes?bbox=14.4,53.3,14.7,53.6",
            &jar,
            IP_NODES,
        )
        .await,
    )
    .await;
    assert_eq!(bbox["total"], 1, "bbox only matches geolocated rows");
    assert_eq!(bbox["items"][0]["callsign"], "SR1ASR");

    let empty_bbox =
        body_json(get(&app, "/api/v1/amateur/nodes?bbox=0,0,1,1", &jar, IP_NODES).await).await;
    assert_eq!(empty_bbox["total"], 0);

    let invalid_bbox = get(&app, "/api/v1/amateur/nodes?bbox=1,2,3", &jar, IP_NODES).await;
    assert_eq!(invalid_bbox.status(), StatusCode::BAD_REQUEST);

    let first_page =
        body_json(get(&app, "/api/v1/amateur/nodes?limit=2", &jar, IP_NODES).await).await;
    assert_eq!(
        first_page["total"],
        fixtures.pzk_nodes + fixtures.allstar_nodes
    );
    assert_eq!(first_page["items"][0]["network_id"], "ALLSTAR");
    assert_eq!(first_page["items"][1]["network_id"], "ALLSTAR");

    let second_page = body_json(
        get(
            &app,
            "/api/v1/amateur/nodes?limit=2&offset=2",
            &jar,
            IP_NODES,
        )
        .await,
    )
    .await;
    assert_eq!(second_page["items"][0]["external_id"], "1902");
    assert_eq!(second_page["items"][1]["external_id"], "1906");

    let detail = get(&app, "/api/v1/amateur/nodes/PZK/1906", &jar, IP_NODES).await;
    assert_eq!(detail.status(), StatusCode::OK);
    let detail = body_json(detail).await;
    assert_no_raw(&detail);
    assert_eq!(detail["network_id"], "PZK");
    assert_eq!(detail["network_name"], "PZK repeater map");
    assert_eq!(detail["callsign"], "SR1ASR");
    assert_eq!(detail["name"], "Szczecin");
    assert_eq!(detail["modes"][0], "DMR");
    assert_eq!(detail["freq_hz"], 438_625_000);
    assert_eq!(detail["offset_hz"], -7_600_000);
    assert_eq!(detail["status"], "on_air");
    assert_eq!(detail["country_code"], "PL");
    assert_eq!(detail["confidence"], "HIGH");
    assert_eq!(detail["source_key"], "PZK");
    assert_eq!(
        detail["license"],
        "PZK database rights (private/non-commercial only)"
    );
    assert_eq!(detail["attribution"], "Dane: przemienniki.net / PZK");
    assert!((detail["lat"].as_f64().expect("lat") - 53.456806).abs() < 1e-9);
    assert!((detail["lon"].as_f64().expect("lon") - 14.547729).abs() < 1e-9);

    let lowercase = get(&app, "/api/v1/amateur/nodes/pzk/1906", &jar, IP_NODES).await;
    assert_eq!(
        lowercase.status(),
        StatusCode::OK,
        "network ids are case-insensitive"
    );

    let allstar_detail =
        body_json(get(&app, "/api/v1/amateur/nodes/ALLSTAR/41491", &jar, IP_NODES).await).await;
    assert_eq!(allstar_detail["callsign"], "SP9TT");
    assert_eq!(allstar_detail["modes"][0], "AllStar");
    assert!(allstar_detail["lat"].is_null());
    assert_eq!(allstar_detail["license"], "CC BY-SA 4.0");

    let unknown_network = get(&app, "/api/v1/amateur/nodes/NOPE/1906", &jar, IP_NODES).await;
    assert_eq!(unknown_network.status(), StatusCode::NOT_FOUND);

    let unknown_id = get(&app, "/api/v1/amateur/nodes/PZK/999999", &jar, IP_NODES).await;
    assert_eq!(unknown_id.status(), StatusCode::NOT_FOUND);

    let disabled_network = get(&app, "/api/v1/amateur/nodes/DVREF/YSF-TEST", &jar, IP_NODES).await;
    assert_eq!(
        disabled_network.status(),
        StatusCode::NOT_FOUND,
        "a disabled network never exposes a detail row"
    );

    sqlx::query(
        "UPDATE amateur_nodes SET country_code = 'DE'
         WHERE network_id = 'PZK' AND external_id = '5143'",
    )
    .execute(&state.db)
    .await
    .expect("foreign country row");

    let default_country = body_json(get(&app, "/api/v1/amateur/nodes", &jar, IP_NODES).await).await;
    assert_eq!(
        default_country["total"],
        fixtures.pzk_nodes + fixtures.allstar_nodes - 1
    );
    assert!(
        !default_country["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|node| node["callsign"] == "SR0GOL"),
        "the default Poland filter hides a non-PL row"
    );

    let germany =
        body_json(get(&app, "/api/v1/amateur/nodes?country=DE", &jar, IP_NODES).await).await;
    assert_eq!(germany["total"], 1);
    assert_eq!(germany["items"][0]["callsign"], "SR0GOL");

    let global_after_relabel =
        body_json(get(&app, "/api/v1/amateur/nodes?country=all", &jar, IP_NODES).await).await;
    assert_eq!(
        global_after_relabel["total"],
        fixtures.pzk_nodes + fixtures.allstar_nodes,
        "country=all includes the row relabelled outside PL"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_reflectors_default_to_poland_and_hide_pending_dvref(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_REFLECTORS,
        "amateur-reflector-admin",
        "amateur reflector password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    let all = get(&app, "/api/v1/amateur/reflectors", &jar, IP_REFLECTORS).await;
    assert_eq!(all.status(), StatusCode::OK);
    let all = body_json(all).await;
    assert_no_raw(&all);
    assert_eq!(
        all["total"], 1,
        "the reflector list defaults to Poland, and DVRef is hidden"
    );
    assert_eq!(all["items"][0]["network_id"], "M17");
    assert_eq!(all["items"][0]["designator"], "M17-512");
    assert_eq!(all["items"][0]["country_code"], "PL");
    assert_eq!(all["items"][0]["modules"][0], "A");
    assert_eq!(all["items"][0]["port"], 17000);
    assert_eq!(all["items"][0]["sponsor"], "SQ5AC");
    assert_eq!(all["items"][0]["license"], "CC BY 4.0");
    assert!(
        all["items"][0]["attribution"]
            .as_str()
            .expect("attribution")
            .contains("M17 Project hostfiles")
    );
    assert!(
        !serde_json::to_string(&all)
            .expect("serialize")
            .contains("YSF-TEST"),
        "a pending DVRef row must not be returned"
    );

    let m17 = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?network=m17",
            &jar,
            IP_REFLECTORS,
        )
        .await,
    )
    .await;
    assert_eq!(m17["total"], 1);

    let global = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?country=all",
            &jar,
            IP_REFLECTORS,
        )
        .await,
    )
    .await;
    assert_eq!(
        global["total"], fixtures.m17_reflectors,
        "country=all browses the global reflector catalogue"
    );

    let gb = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?country=GB",
            &jar,
            IP_REFLECTORS,
        )
        .await,
    )
    .await;
    assert_eq!(gb["total"], 1);
    assert_eq!(gb["items"][0]["designator"], "M17-002");
    assert_eq!(gb["items"][0]["country_code"], "GB");

    let de = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?country=DE",
            &jar,
            IP_REFLECTORS,
        )
        .await,
    )
    .await;
    assert_eq!(de["total"], 1);
    assert_eq!(de["items"][0]["designator"], "URFXYZ");
    assert!(de["items"][0]["host"].as_str().is_some());

    let search = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?q=WARSZAWA",
            &jar,
            IP_REFLECTORS,
        )
        .await,
    )
    .await;
    assert_eq!(search["total"], 1);
    assert_eq!(search["items"][0]["designator"], "M17-512");

    let name_search = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?country=DE&q=example",
            &jar,
            IP_REFLECTORS,
        )
        .await,
    )
    .await;
    assert_eq!(name_search["total"], 1);
    assert_eq!(name_search["items"][0]["designator"], "URFXYZ");

    let dvref = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?network=DVREF",
            &jar,
            IP_REFLECTORS,
        )
        .await,
    )
    .await;
    assert_eq!(dvref["total"], 0);

    assert!(fixtures.m17_reflectors >= 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_summary_stale_edges(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_STALE,
        "amateur-stale-admin",
        "amateur stale password",
    )
    .await;
    amateur::seed(&state.db).await;

    // One stale visible source plus three fresh visible sources: the summary is
    // still fresh, while that network's own row is stale.
    amateur::age_source_freshness(&state.db, "PZK", 100).await;
    let mixed = body_json(get(&app, "/api/v1/amateur/summary", &jar, IP_STALE).await).await;
    assert_eq!(mixed["stale"], false);
    assert!(!mixed["last_success_at"].is_null());
    let pzk = mixed["networks"]
        .as_array()
        .expect("networks")
        .iter()
        .find(|network| network["network_id"] == "PZK")
        .expect("PZK network");
    assert_eq!(pzk["stale"], true);
    let allstar = mixed["networks"]
        .as_array()
        .expect("networks")
        .iter()
        .find(|network| network["network_id"] == "ALLSTAR")
        .expect("AllStar network");
    assert_eq!(allstar["stale"], false);

    // No visible source at all: the summary is stale with no last success and
    // zero counts.
    for source in ["PZK", "BRANDMEISTER_TALKGROUPS", "ALLSTAR", "M17"] {
        amateur::set_source_gate(&state.db, source, false, "approved").await;
    }
    let closed = body_json(get(&app, "/api/v1/amateur/summary", &jar, IP_STALE).await).await;
    assert_eq!(closed["stale"], true);
    assert!(closed["last_success_at"].is_null());
    assert_eq!(closed["total_nodes"], 0);
    assert_eq!(closed["total_talkgroups"], 0);
    assert_eq!(closed["total_reflectors"], 0);
    assert!(
        closed["networks"]
            .as_array()
            .expect("networks")
            .iter()
            .all(|network| network["enabled"] == false),
        "every catalogue row is disabled while all source gates are closed"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_optouts_hide_lists_details_and_summary_counts(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_OPTOUTS,
        "amateur-optout-admin",
        "amateur optout password",
    )
    .await;
    let fixtures = amateur::seed(&state.db).await;

    for (network_id, external_id) in [("PZK", "1906"), ("BRANDMEISTER", "260"), ("M17", "M17-512")]
    {
        sqlx::query(
            "INSERT INTO amateur_optouts (network_id, external_id, reason)
             VALUES ($1, $2, 'test removal')",
        )
        .bind(network_id)
        .bind(external_id)
        .execute(&state.db)
        .await
        .expect("opt-out");
    }

    let summary = body_json(get(&app, "/api/v1/amateur/summary", &jar, IP_OPTOUTS).await).await;
    assert_eq!(
        summary["total_nodes"],
        fixtures.pzk_nodes + fixtures.allstar_nodes - 1
    );
    assert_eq!(summary["total_talkgroups"], fixtures.talkgroups - 1);
    assert_eq!(summary["total_reflectors"], 0);
    let pzk = summary["networks"]
        .as_array()
        .expect("networks")
        .iter()
        .find(|network| network["network_id"] == "PZK")
        .expect("PZK network");
    assert_eq!(pzk["node_count"], fixtures.pzk_nodes - 1);
    let brandmeister = summary["networks"]
        .as_array()
        .expect("networks")
        .iter()
        .find(|network| network["network_id"] == "BRANDMEISTER")
        .expect("BrandMeister network");
    assert_eq!(brandmeister["talkgroup_count"], fixtures.talkgroups - 1);
    let m17 = summary["networks"]
        .as_array()
        .expect("networks")
        .iter()
        .find(|network| network["network_id"] == "M17")
        .expect("M17 network");
    assert_eq!(m17["reflector_count"], 0);

    let nodes =
        body_json(get(&app, "/api/v1/amateur/nodes?q=SR1ASR", &jar, IP_OPTOUTS).await).await;
    assert_eq!(nodes["total"], 0);
    let detail = get(&app, "/api/v1/amateur/nodes/PZK/1906", &jar, IP_OPTOUTS).await;
    assert_eq!(detail.status(), StatusCode::NOT_FOUND);

    let talkgroups =
        body_json(get(&app, "/api/v1/amateur/talkgroups", &jar, IP_OPTOUTS).await).await;
    assert_eq!(talkgroups["total"], fixtures.talkgroups - 1);
    let poland = body_json(
        get(
            &app,
            "/api/v1/amateur/talkgroups?q=poland",
            &jar,
            IP_OPTOUTS,
        )
        .await,
    )
    .await;
    assert_eq!(poland["total"], 0);

    let reflectors =
        body_json(get(&app, "/api/v1/amateur/reflectors", &jar, IP_OPTOUTS).await).await;
    assert_eq!(reflectors["total"], 0);
    let global = body_json(
        get(
            &app,
            "/api/v1/amateur/reflectors?country=all",
            &jar,
            IP_OPTOUTS,
        )
        .await,
    )
    .await;
    assert_eq!(global["total"], fixtures.m17_reflectors - 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn amateur_reads_never_expose_raw_or_write_regulatory_tables(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RAW_WRITES,
        "amateur-raw-admin",
        "amateur raw password",
    )
    .await;
    amateur::seed(&state.db).await;

    sqlx::query(
        "CREATE OR REPLACE FUNCTION reject_amateur_api_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'amateur API attempted to write %', TG_TABLE_NAME;
         END
         $$",
    )
    .execute(&state.db)
    .await
    .expect("reject function");

    for table in [
        "stations",
        "station_channels",
        "station_sources",
        "station_history",
        "network_sites",
        "broadcast_networks",
        "broadcast_multiplexes",
        "broadcast_sites",
        "broadcast_transmitters",
        "amateur_networks",
        "amateur_talkgroups",
        "amateur_nodes",
        "amateur_reflectors",
        "amateur_optouts",
    ] {
        let sql = format!(
            "CREATE TRIGGER reject_amateur_api_write
             BEFORE INSERT OR UPDATE OR DELETE ON {table}
             FOR EACH ROW EXECUTE FUNCTION reject_amateur_api_write()"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&state.db)
            .await
            .unwrap_or_else(|error| panic!("trigger on {table}: {error}"));
    }

    for uri in [
        "/api/v1/amateur/summary",
        "/api/v1/amateur/networks",
        "/api/v1/amateur/talkgroups?q=regional",
        "/api/v1/amateur/nodes?bbox=14.4,53.3,14.7,53.6",
        "/api/v1/amateur/nodes/PZK/1906",
        "/api/v1/amateur/reflectors",
        "/api/v1/map/tiles/amateur_nodes/0/0/0.mvt",
    ] {
        let response = get(&app, uri, &jar, IP_RAW_WRITES).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let text = body_text(response).await;
        assert!(
            !text.contains(RAW_SENTINEL),
            "internal raw data must never reach {uri}: {text}"
        );
    }
}
