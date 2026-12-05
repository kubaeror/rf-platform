//! Phase C11 UKE DAB+ and DVB-T/T2 JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test broadcast -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;

use api_server::app;

use common::broadcast::{self, BroadcastFixtures, DvbFixtures, RAW_SENTINEL};
use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_SUMMARY: &str = "198.51.100.110";
const IP_NETWORKS: &str = "198.51.100.111";
const IP_SITES: &str = "198.51.100.112";
const IP_GATE: &str = "198.51.100.113";
const IP_RAW: &str = "198.51.100.114";
const IP_BBOX: &str = "198.51.100.115";
const IP_AUTH: &str = "198.51.100.116";
const IP_DVB_SUMMARY: &str = "198.51.100.130";
const IP_DVB_NETWORKS: &str = "198.51.100.131";
const IP_DVB_SITES: &str = "198.51.100.132";
const IP_DVB_GATE: &str = "198.51.100.133";
const IP_DVB_RAW: &str = "198.51.100.134";
const IP_DVB_SCOPE: &str = "198.51.100.135";
const IP_DVB_FULL: &str = "198.51.100.136";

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

async fn assert_gate_hides_data(
    app: &Router,
    jar: &CookieJar,
    ip: &str,
    site_id: i64,
    expected_enabled: bool,
    expected_license: &str,
) {
    let summary = body_json(get(app, "/api/v1/broadcast/dab/summary", jar, ip).await).await;
    assert_eq!(summary["network_count"], 0);
    assert_eq!(summary["multiplex_count"], 0);
    assert_eq!(summary["site_count"], 0);
    assert_eq!(summary["transmitter_count"], 0);
    assert_eq!(summary["as_of"], Value::Null);
    assert_eq!(summary["stale"], true);
    assert_eq!(summary["source"]["enabled"], expected_enabled);
    assert_eq!(summary["source"]["license_status"], expected_license);

    let networks = body_json(get(app, "/api/v1/broadcast/dab/networks", jar, ip).await).await;
    assert_eq!(networks["total"], 0);

    let sites = body_json(get(app, "/api/v1/broadcast/dab/sites", jar, ip).await).await;
    assert_eq!(sites["total"], 0);

    let network_detail = get(app, "/api/v1/broadcast/dab/networks/dab:muxr3", jar, ip).await;
    assert_eq!(network_detail.status(), StatusCode::NOT_FOUND);

    let site_detail = get(
        app,
        &format!("/api/v1/broadcast/dab/sites/{site_id}"),
        jar,
        ip,
    )
    .await;
    assert_eq!(site_detail.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dab_api_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for uri in [
        "/api/v1/broadcast/dab/summary",
        "/api/v1/broadcast/dab/networks",
        "/api/v1/broadcast/dab/sites",
    ] {
        let response = get(&app, uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dab_summary_reports_counts_freshness_and_licence(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SUMMARY,
        "broadcast-summary-admin",
        "broadcast summary password",
    )
    .await;
    broadcast::seed(&state.db).await;

    let response = get(&app, "/api/v1/broadcast/dab/summary", &jar, IP_SUMMARY).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["service"], "dab");
    assert_eq!(body["source_key"], "UKE_DAB");
    assert_eq!(body["network_count"], 3);
    assert_eq!(body["multiplex_count"], 4);
    assert_eq!(body["site_count"], 3);

    let stored_sites: i64 =
        sqlx::query_scalar("SELECT count(*) FROM broadcast_sites WHERE source_key = 'UKE_DAB'")
            .fetch_one(&state.db)
            .await
            .expect("stored DAB sites");
    assert_eq!(
        body["site_count"], stored_sites,
        "worker-created DAB sites are always transmitter-backed, so the generic site filter preserves the C11a count"
    );

    assert_eq!(
        body["transmitter_count"], 3,
        "only current transmitters are counted"
    );
    assert!(!body["as_of"].is_null(), "summary must expose as_of");
    assert_eq!(body["stale"], false, "a fresh snapshot is not stale");
    assert_eq!(body["source"]["key"], "UKE_DAB");
    assert_eq!(body["source"]["license"], "CC BY 4.0");
    assert_eq!(body["source"]["enabled"], true);
    assert_eq!(body["source"]["license_status"], "approved");
    assert_eq!(
        body["source"]["stale"], false,
        "a recorded successful run keeps the source fresh"
    );
    assert!(
        body["source"]["attribution"]
            .as_str()
            .expect("attribution")
            .contains("Urząd Komunikacji Elektronicznej (UKE)")
    );

    // A monthly snapshot older than the source's stale window flips the flag.
    sqlx::query(
        "UPDATE broadcast_transmitters
         SET first_seen = now() - interval '100 days',
             last_seen = now() - interval '90 days'",
    )
    .execute(&state.db)
    .await
    .expect("age snapshot");

    let stale = body_json(get(&app, "/api/v1/broadcast/dab/summary", &jar, IP_SUMMARY).await).await;
    assert_eq!(stale["stale"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dab_networks_list_and_detail_expose_layers(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_NETWORKS,
        "broadcast-network-admin",
        "broadcast network password",
    )
    .await;
    broadcast::seed(&state.db).await;

    let list =
        body_json(get(&app, "/api/v1/broadcast/dab/networks", &jar, IP_NETWORKS).await).await;
    assert_eq!(list["total"], 3);

    let national = item(&list, "key", "dab:muxr3");
    assert_eq!(national["label"], "MUXR3");
    assert_eq!(national["standard"], "DAB");
    assert_eq!(national["scope"], "national");
    assert_eq!(national["operator"], "Polskie Radio");
    assert_eq!(national["is_experimental"], false);
    assert_eq!(national["multiplex_count"], 2);
    assert_eq!(national["site_count"], 2);
    assert_eq!(national["transmitter_count"], 2);

    let local = item(&list, "key", "dab:muxrl-warszawa");
    assert_eq!(local["scope"], "local");
    assert_eq!(local["multiplex_count"], 1);
    assert_eq!(local["site_count"], 1);

    let experimental = item(&list, "key", "dab:muxr-exp-wroclaw");
    assert_eq!(experimental["scope"], "experimental");
    assert_eq!(experimental["is_experimental"], true);
    assert_eq!(experimental["multiplex_count"], 1);
    assert_eq!(
        experimental["site_count"], 0,
        "expired transmitters are not part of the current site count"
    );
    assert_eq!(experimental["transmitter_count"], 0);

    let filtered = body_json(
        get(
            &app,
            "/api/v1/broadcast/dab/networks?q=MUXRL",
            &jar,
            IP_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["items"][0]["key"], "dab:muxrl-warszawa");

    let scoped = body_json(
        get(
            &app,
            "/api/v1/broadcast/dab/networks?scope=national",
            &jar,
            IP_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(scoped["total"], 1);
    assert_eq!(scoped["items"][0]["key"], "dab:muxr3");

    let page = body_json(
        get(
            &app,
            "/api/v1/broadcast/dab/networks?limit=1&offset=1",
            &jar,
            IP_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);

    let detail = body_json(
        get(
            &app,
            "/api/v1/broadcast/dab/networks/dab:muxr3",
            &jar,
            IP_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(detail["network"]["label"], "MUXR3");
    let multiplexes = detail["multiplexes"].as_array().expect("multiplexes");
    assert_eq!(multiplexes.len(), 2);
    assert_eq!(
        multiplexes[0]["block"], "11A",
        "block layers use a deterministic order"
    );
    assert_eq!(multiplexes[1]["block"], "11B");
    let block_11a = multiplexes
        .iter()
        .find(|multiplex| multiplex["block"] == "11A")
        .expect("11A layer");
    assert_eq!(block_11a["frequency_hz"], 216_928_000);
    assert_eq!(block_11a["bandwidth_hz"], 1_536_000);
    assert_eq!(block_11a["status"], "active");
    assert_eq!(block_11a["site_count"], 2);
    assert_eq!(block_11a["transmitter_count"], 2);
    assert_eq!(block_11a["transmitters"].as_array().expect("tx").len(), 2);

    let expired = body_json(
        get(
            &app,
            "/api/v1/broadcast/dab/networks/dab:muxr-exp-wroclaw",
            &jar,
            IP_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(expired["network"]["is_experimental"], true);
    let layer = &expired["multiplexes"][0];
    assert_eq!(layer["status"], "expired");
    assert_eq!(
        layer["transmitters"][0]["is_current"], false,
        "detail keeps the expired permit with an explicit flag"
    );

    let missing = get(
        &app,
        "/api/v1/broadcast/dab/networks/dab:missing",
        &jar,
        IP_NETWORKS,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dab_sites_list_filters_paginates_and_returns_partial_detail(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SITES,
        "broadcast-site-admin",
        "broadcast site password",
    )
    .await;
    let fixtures: BroadcastFixtures = broadcast::seed(&state.db).await;

    let list = body_json(get(&app, "/api/v1/broadcast/dab/sites", &jar, IP_SITES).await).await;
    assert_eq!(list["total"], 3);

    let warsaw = item(&list, "external_id", "1001");
    assert_eq!(warsaw["name"], "Warszawa, al. Jana Pawła II 22");
    assert_eq!(warsaw["voivodeship"], "mazowieckie");
    assert_eq!(warsaw["city"], "Warszawa");
    assert_eq!(warsaw["lat"], 52.239);
    assert_eq!(warsaw["lon"], 20.991);
    assert_eq!(warsaw["transmitter_count"], 2);
    assert_eq!(
        warsaw["networks"],
        serde_json::json!(["MUXR3", "MUXRL Warszawa"])
    );
    assert_eq!(warsaw["blocks"], serde_json::json!(["10B", "11A"]));
    assert_eq!(warsaw["license"], "CC BY 4.0");

    let expired_site = item(&list, "external_id", "1003");
    assert_eq!(
        expired_site["transmitter_count"], 0,
        "an expired-only site is still listed with partial data"
    );
    assert_eq!(expired_site["networks"], serde_json::json!([]));
    assert_eq!(expired_site["blocks"], serde_json::json!([]));

    for (query, expected) in [
        ("q=Katowice", 1),
        ("q=1003", 1),
        ("q=Jana%20Paw%C5%82a", 1),
        ("voivodeship=mazowieckie", 1),
        ("voivodeship=Mazowieckie", 1),
        ("network=dab:muxr3", 2),
        ("network=DAB:MUXR3", 2),
        ("network=MUXRL%20Warszawa", 1),
        ("network=dab:muxr-exp-wroclaw", 0),
        ("bbox=20.8,52.1,21.1,52.4", 1),
    ] {
        let body = body_json(
            get(
                &app,
                &format!("/api/v1/broadcast/dab/sites?{query}"),
                &jar,
                IP_SITES,
            )
            .await,
        )
        .await;
        assert_eq!(body["total"], expected, "{query}");
    }

    let page = body_json(
        get(
            &app,
            "/api/v1/broadcast/dab/sites?limit=1&offset=1",
            &jar,
            IP_SITES,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);

    let detail = body_json(
        get(
            &app,
            &format!("/api/v1/broadcast/dab/sites/{}", fixtures.warsaw_site_id),
            &jar,
            IP_SITES,
        )
        .await,
    )
    .await;
    assert_eq!(detail["site"]["external_id"], "1001");
    let transmitters = detail["transmitters"].as_array().expect("transmitters");
    assert_eq!(transmitters.len(), 2);
    let muxr3 = transmitters
        .iter()
        .find(|transmitter| transmitter["decision_number"] == "DC.WRT.5101.1.2022")
        .expect("MUXR3 transmitter");
    assert_eq!(muxr3["site_id"], fixtures.warsaw_site_id);
    assert_eq!(muxr3["network"]["key"], "dab:muxr3");
    assert_eq!(muxr3["network"]["label"], "MUXR3");
    assert_eq!(muxr3["block"], "11A");
    assert_eq!(muxr3["frequency_hz"], 216_928_000);
    assert_eq!(muxr3["erp_watts"], 10_000.0);
    assert_eq!(muxr3["polarization"], "H");
    assert_eq!(muxr3["valid_from"], "2020-01-01");
    assert_eq!(muxr3["valid_to"], "2030-12-31");
    assert_eq!(
        muxr3["radiation_pattern"]
            .as_array()
            .expect("pattern")
            .len(),
        36
    );

    let expired_detail = body_json(
        get(
            &app,
            &format!("/api/v1/broadcast/dab/sites/{}", fixtures.wroclaw_site_id),
            &jar,
            IP_SITES,
        )
        .await,
    )
    .await;
    assert_eq!(expired_detail["site"]["transmitter_count"], 0);
    assert_eq!(
        expired_detail["transmitters"],
        serde_json::json!([]),
        "detail returns current transmitters only"
    );

    let missing = get(&app, "/api/v1/broadcast/dab/sites/999999", &jar, IP_SITES).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dab_endpoints_hide_data_while_source_gate_is_closed(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "broadcast-gate-admin",
        "broadcast gate password",
    )
    .await;
    let fixtures = broadcast::seed(&state.db).await;

    broadcast::set_gate(&state.db, true, "pending").await;
    assert_gate_hides_data(
        &app,
        &jar,
        IP_GATE,
        fixtures.warsaw_site_id,
        true,
        "pending",
    )
    .await;

    broadcast::set_gate(&state.db, false, "approved").await;
    assert_gate_hides_data(
        &app,
        &jar,
        IP_GATE,
        fixtures.warsaw_site_id,
        false,
        "approved",
    )
    .await;

    broadcast::open_gate(&state.db).await;
    let reopened = body_json(get(&app, "/api/v1/broadcast/dab/sites", &jar, IP_GATE).await).await;
    assert_eq!(reopened["total"], 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dab_responses_never_expose_raw_and_never_write_uke_tables(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RAW,
        "broadcast-raw-admin",
        "broadcast raw password",
    )
    .await;
    let fixtures = broadcast::seed(&state.db).await;
    let before = broadcast::regulatory_counts(&state.db).await;

    let mut bodies = Vec::new();
    for uri in [
        "/api/v1/broadcast/dab/summary".to_string(),
        "/api/v1/broadcast/dab/networks".to_string(),
        "/api/v1/broadcast/dab/networks/dab:muxr3".to_string(),
        "/api/v1/broadcast/dab/sites".to_string(),
        format!("/api/v1/broadcast/dab/sites/{}", fixtures.katowice_site_id),
    ] {
        let response = get(&app, &uri, &jar, IP_RAW).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        bodies.push(body_json(response).await);
    }

    for body in &bodies {
        assert!(
            !body.to_string().contains(RAW_SENTINEL),
            "the internal raw column must never reach the API: {body}"
        );
        assert!(
            body.get("raw").is_none(),
            "no top-level raw field is allowed: {body}"
        );
    }

    let after = broadcast::regulatory_counts(&state.db).await;
    assert_eq!(
        before, after,
        "broadcast reads must never write stations, station_channels, \
         station_sources, station_history, or network_sites"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dab_site_bbox_validation_rejects_bad_bounds(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_BBOX,
        "broadcast-bbox-admin",
        "broadcast bbox password",
    )
    .await;

    for bbox in [
        "1,2,3",
        "a,2,3,4",
        "181,0,182,1",
        "-181,0,0,1",
        "10,-91,20,30",
        "10,20,5,30",
        "10,20,30,10",
        "NaN,0,1,1",
    ] {
        let uri = format!("/api/v1/broadcast/dab/sites?bbox={bbox}");
        let response = get(&app, &uri, &jar, IP_BBOX).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bbox}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dvb_api_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for uri in [
        "/api/v1/broadcast/dvb/summary",
        "/api/v1/broadcast/dvb/networks",
        "/api/v1/broadcast/dvb/networks/dvb:mux3",
        "/api/v1/broadcast/dvb/sites",
        "/api/v1/broadcast/dvb/sites/1",
    ] {
        let response = get(&app, uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dvb_summary_reports_counts_and_excludes_stored_5g_rows(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_SUMMARY,
        "dvb-summary-admin",
        "dvb summary password",
    )
    .await;
    broadcast::seed_dvb(&state.db).await;

    let response = get(&app, "/api/v1/broadcast/dvb/summary", &jar, IP_DVB_SUMMARY).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["service"], "dvb");
    assert_eq!(body["source_key"], "UKE_DVB");
    assert_eq!(body["network_count"], 4);
    assert_eq!(body["multiplex_count"], 5);
    assert_eq!(
        body["site_count"], 5,
        "an expired-only site remains visible when its only current transmitter is 5G"
    );
    assert_eq!(
        body["transmitter_count"], 6,
        "5G transmitters and expired permits are not counted"
    );
    assert!(!body["as_of"].is_null(), "summary must expose as_of");
    assert_eq!(body["stale"], false, "a fresh snapshot is not stale");
    assert_eq!(body["source"]["key"], "UKE_DVB");
    assert_eq!(body["source"]["license"], "CC BY 4.0");
    assert_eq!(body["source"]["enabled"], true);
    assert_eq!(body["source"]["license_status"], "approved");
    assert_eq!(body["source"]["stale"], false);
    assert!(
        body["source"]["attribution"]
            .as_str()
            .expect("attribution")
            .contains("stacji telewizyjnych")
    );
    assert!(
        body["source"]["attribution"]
            .as_str()
            .expect("attribution")
            .contains("dane przetworzone przez RF Platform")
    );

    let (networks, multiplexes, sites, transmitters, current): (i64, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT
                 (SELECT count(*) FROM broadcast_networks WHERE source_key = 'UKE_DVB'),
                 (SELECT count(*) FROM broadcast_multiplexes WHERE source_key = 'UKE_DVB'),
                 (SELECT count(*) FROM broadcast_sites WHERE source_key = 'UKE_DVB'),
                 (SELECT count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DVB'),
                 (SELECT count(*) FROM broadcast_transmitters
                   WHERE source_key = 'UKE_DVB' AND is_current)",
        )
        .fetch_one(&state.db)
        .await
        .expect("stored DVB rows");
    assert_eq!(
        (networks, multiplexes, sites, transmitters, current),
        (5, 6, 6, 11, 9),
        "the fixture keeps the 5G experiment in the database"
    );

    let (five_g_networks, five_g_multiplexes, five_g_sites, five_g_transmitters): (
        i64,
        i64,
        i64,
        i64,
    ) = sqlx::query_as(
        "SELECT
             (SELECT count(*) FROM broadcast_networks
               WHERE source_key = 'UKE_DVB' AND standard = '5G_BROADCAST'),
             (SELECT count(*) FROM broadcast_multiplexes m
               JOIN broadcast_networks n ON n.id = m.network_id
               WHERE m.source_key = 'UKE_DVB' AND n.standard = '5G_BROADCAST'),
             (SELECT count(DISTINCT t.site_id) FROM broadcast_transmitters t
               JOIN broadcast_multiplexes m ON m.id = t.multiplex_id
               JOIN broadcast_networks n ON n.id = m.network_id
               WHERE t.source_key = 'UKE_DVB' AND n.standard = '5G_BROADCAST'),
             (SELECT count(*) FROM broadcast_transmitters t
               JOIN broadcast_multiplexes m ON m.id = t.multiplex_id
               JOIN broadcast_networks n ON n.id = m.network_id
               WHERE t.source_key = 'UKE_DVB' AND n.standard = '5G_BROADCAST'
                 AND t.is_current)",
    )
    .fetch_one(&state.db)
    .await
    .expect("stored 5G rows");
    assert_eq!(
        (
            five_g_networks,
            five_g_multiplexes,
            five_g_sites,
            five_g_transmitters
        ),
        (1, 1, 3, 3),
        "the summary must count only the visible DVB rows"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dvb_networks_list_and_detail_expose_dvb_layers(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_NETWORKS,
        "dvb-network-admin",
        "dvb network password",
    )
    .await;
    broadcast::seed_dvb(&state.db).await;

    let list = body_json(
        get(
            &app,
            "/api/v1/broadcast/dvb/networks",
            &jar,
            IP_DVB_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(list["total"], 4);
    assert!(
        list["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["key"] != broadcast::DVB_5G_NETWORK_KEY),
        "the 5G experiment must not be listed on the DVB route"
    );

    let mux3 = item(&list, "key", "dvb:mux3");
    assert_eq!(mux3["label"], "MUX3");
    assert_eq!(mux3["standard"], "DVB-T2");
    assert_eq!(mux3["scope"], "national");
    assert_eq!(mux3["operator"], "EmiTel");
    assert_eq!(mux3["is_experimental"], false);
    assert_eq!(mux3["multiplex_count"], 2);
    assert_eq!(mux3["site_count"], 3);
    assert_eq!(mux3["transmitter_count"], 3);

    let mux8 = item(&list, "key", "dvb:mux8");
    assert_eq!(mux8["label"], "MUX8");
    assert_eq!(mux8["standard"], "DVB-T/T2");
    assert_eq!(mux8["multiplex_count"], 1);
    assert_eq!(mux8["site_count"], 1);
    assert_eq!(mux8["transmitter_count"], 1);

    let muxl1 = item(&list, "key", "dvb:muxl1");
    assert_eq!(muxl1["scope"], "local");

    let litwa = item(&list, "key", "dvb:mux-litwa");
    assert_eq!(litwa["scope"], "cross_border");
    assert_eq!(litwa["standard"], "DVB-T");

    for (query, expected) in [
        ("q=MUXL", 1),
        ("q=mux-litwa", 1),
        ("scope=national", 2),
        ("scope=local", 1),
        ("scope=cross_border", 1),
        ("scope=experimental", 0),
    ] {
        let body = body_json(
            get(
                &app,
                &format!("/api/v1/broadcast/dvb/networks?{query}"),
                &jar,
                IP_DVB_NETWORKS,
            )
            .await,
        )
        .await;
        assert_eq!(body["total"], expected, "{query}");
    }

    let page = body_json(
        get(
            &app,
            "/api/v1/broadcast/dvb/networks?limit=1&offset=1",
            &jar,
            IP_DVB_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], 4);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);

    let detail = body_json(
        get(
            &app,
            "/api/v1/broadcast/dvb/networks/dvb:mux3",
            &jar,
            IP_DVB_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(detail["network"]["label"], "MUX3");
    let multiplexes = detail["multiplexes"].as_array().expect("multiplexes");
    assert_eq!(multiplexes.len(), 2);
    assert_eq!(
        multiplexes[0]["block"], "25",
        "block layers use a deterministic order"
    );
    assert_eq!(multiplexes[1]["block"], "43");
    let active = &multiplexes[0];
    assert_eq!(active["frequency_hz"], 506_000_000);
    assert_eq!(active["bandwidth_hz"], 8_000_000);
    assert_eq!(active["status"], "active");
    assert_eq!(active["site_count"], 3);
    assert_eq!(active["transmitter_count"], 3);
    assert_eq!(active["transmitters"].as_array().expect("tx").len(), 3);
    let expired = &multiplexes[1];
    assert_eq!(expired["status"], "expired");
    assert_eq!(expired["transmitter_count"], 0);
    assert_eq!(
        expired["transmitters"][0]["is_current"], false,
        "detail keeps the expired permit with an explicit flag"
    );

    let mux8_detail = body_json(
        get(
            &app,
            "/api/v1/broadcast/dvb/networks/dvb:mux8",
            &jar,
            IP_DVB_NETWORKS,
        )
        .await,
    )
    .await;
    assert_eq!(mux8_detail["network"]["standard"], "DVB-T/T2");
    let mux8_layer = &mux8_detail["multiplexes"][0];
    assert_eq!(mux8_layer["block"], "7");
    assert_eq!(
        mux8_layer["bandwidth_hz"], 7_000_000,
        "MUX8 is a 7 MHz VHF layer"
    );
    assert_eq!(mux8_layer["transmitters"][0]["system"], "DVB-T/T2");

    let missing = get(
        &app,
        "/api/v1/broadcast/dvb/networks/dvb:missing",
        &jar,
        IP_DVB_NETWORKS,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let hidden = get(
        &app,
        &format!(
            "/api/v1/broadcast/dvb/networks/{}",
            broadcast::DVB_5G_NETWORK_KEY
        ),
        &jar,
        IP_DVB_NETWORKS,
    )
    .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dvb_sites_list_filters_and_detail_exclude_5g(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_SITES,
        "dvb-site-admin",
        "dvb site password",
    )
    .await;
    let fixtures: DvbFixtures = broadcast::seed_dvb(&state.db).await;

    let list = body_json(get(&app, "/api/v1/broadcast/dvb/sites", &jar, IP_DVB_SITES).await).await;
    assert_eq!(list["total"], 5);
    assert!(
        list["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["external_id"] != "2004"),
        "a 5G-only site must not be listed on the DVB route"
    );

    let warsaw = item(&list, "external_id", "2001");
    assert_eq!(warsaw["name"], "Warszawa, al. Bema 1");
    assert_eq!(warsaw["voivodeship"], "mazowieckie");
    assert_eq!(warsaw["city"], "Warszawa");
    assert_eq!(warsaw["lat"], 52.239);
    assert_eq!(warsaw["lon"], 20.991);
    assert_eq!(warsaw["transmitter_count"], 3);
    assert_eq!(
        warsaw["networks"],
        serde_json::json!(["MUX3", "MUX8", "MUXL1"])
    );
    assert_eq!(warsaw["blocks"], serde_json::json!(["25", "38", "7"]));
    assert_eq!(warsaw["license"], "CC BY 4.0");
    assert!(
        warsaw["attribution"]
            .as_str()
            .expect("attribution")
            .contains("dane przetworzone przez RF Platform")
    );

    let opole = item(&list, "external_id", "2005");
    assert_eq!(
        opole["transmitter_count"], 1,
        "only the current DVB transmitter is counted on a shared site"
    );
    assert_eq!(opole["networks"], serde_json::json!(["MUX3"]));

    let expired_site = item(&list, "external_id", "2003");
    assert_eq!(
        expired_site["transmitter_count"], 0,
        "an expired-only site is still listed with partial data"
    );
    assert_eq!(expired_site["networks"], serde_json::json!([]));
    assert_eq!(expired_site["blocks"], serde_json::json!([]));

    let expired_plus_5g = item(&list, "external_id", "2006");
    assert_eq!(
        expired_plus_5g["transmitter_count"], 0,
        "a current 5G transmitter must not hide the expired non-5G site"
    );
    assert_eq!(expired_plus_5g["networks"], serde_json::json!([]));
    assert_eq!(expired_plus_5g["blocks"], serde_json::json!([]));

    for (query, expected) in [
        ("q=Katowice", 1),
        ("q=2003", 1),
        ("q=%C5%9Al%C4%99%C5%BCna", 1),
        ("voivodeship=opolskie", 1),
        ("voivodeship=Opolskie", 1),
        ("network=dvb:mux3", 3),
        ("network=DVB:MUX3", 3),
        ("network=MUX%20Litwa", 1),
        ("network=dvb:5g-broadcast-eksperyment", 0),
        ("bbox=20.8,52.1,21.1,52.4", 1),
    ] {
        let body = body_json(
            get(
                &app,
                &format!("/api/v1/broadcast/dvb/sites?{query}"),
                &jar,
                IP_DVB_SITES,
            )
            .await,
        )
        .await;
        assert_eq!(body["total"], expected, "{query}");
    }

    let page = body_json(
        get(
            &app,
            "/api/v1/broadcast/dvb/sites?limit=1&offset=1",
            &jar,
            IP_DVB_SITES,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], 5);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);

    let detail = body_json(
        get(
            &app,
            &format!("/api/v1/broadcast/dvb/sites/{}", fixtures.warsaw_site_id),
            &jar,
            IP_DVB_SITES,
        )
        .await,
    )
    .await;
    assert_eq!(detail["site"]["external_id"], "2001");
    let transmitters = detail["transmitters"].as_array().expect("transmitters");
    assert_eq!(transmitters.len(), 3);
    let mux8 = transmitters
        .iter()
        .find(|transmitter| transmitter["decision_number"] == "DC.WRT.DVB.2.2022")
        .expect("MUX8 transmitter");
    assert_eq!(mux8["site_id"], fixtures.warsaw_site_id);
    assert_eq!(mux8["network"]["key"], "dvb:mux8");
    assert_eq!(mux8["network"]["label"], "MUX8");
    assert_eq!(mux8["block"], "7");
    assert_eq!(mux8["frequency_hz"], 191_500_000);
    assert_eq!(mux8["bandwidth_hz"], 7_000_000);
    assert_eq!(mux8["system"], "DVB-T/T2");
    assert_eq!(mux8["erp_watts"], 50_000.0);
    assert_eq!(mux8["polarization"], "H");
    assert_eq!(mux8["valid_from"], "2023-01-01");
    assert_eq!(mux8["valid_to"], "2030-12-31");

    let shared = body_json(
        get(
            &app,
            &format!(
                "/api/v1/broadcast/dvb/sites/{}",
                fixtures.opole_shared_site_id
            ),
            &jar,
            IP_DVB_SITES,
        )
        .await,
    )
    .await;
    assert_eq!(shared["site"]["transmitter_count"], 1);
    let shared_transmitters = shared["transmitters"].as_array().expect("transmitters");
    assert_eq!(shared_transmitters.len(), 1);
    assert_eq!(
        shared_transmitters[0]["decision_number"],
        "DC.WRT.DVB.7.2022"
    );
    assert!(
        !shared.to_string().contains("5G Broadcast"),
        "5G transmitters on a shared site must not leak into the DVB detail"
    );

    let expired_detail = body_json(
        get(
            &app,
            &format!("/api/v1/broadcast/dvb/sites/{}", fixtures.wroclaw_site_id),
            &jar,
            IP_DVB_SITES,
        )
        .await,
    )
    .await;
    assert_eq!(expired_detail["site"]["transmitter_count"], 0);
    assert_eq!(
        expired_detail["transmitters"],
        serde_json::json!([]),
        "detail returns current transmitters only"
    );

    let expired_plus_5g_detail = body_json(
        get(
            &app,
            &format!(
                "/api/v1/broadcast/dvb/sites/{}",
                fixtures.lodz_expired_5g_site_id
            ),
            &jar,
            IP_DVB_SITES,
        )
        .await,
    )
    .await;
    assert_eq!(
        expired_plus_5g_detail["site"]["external_id"], "2006",
        "detail must keep an expired non-5G site alive next to a current 5G transmitter"
    );
    assert_eq!(expired_plus_5g_detail["site"]["transmitter_count"], 0);
    assert_eq!(
        expired_plus_5g_detail["transmitters"],
        serde_json::json!([]),
        "the current 5G transmitter is hidden from the DVB detail"
    );
    assert!(
        !expired_plus_5g_detail.to_string().contains("5G Broadcast"),
        "5G must not leak through the shared-site detail"
    );

    let hidden = get(
        &app,
        &format!("/api/v1/broadcast/dvb/sites/{}", fixtures.gdansk_5g_site_id),
        &jar,
        IP_DVB_SITES,
    )
    .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);

    let missing = get(
        &app,
        "/api/v1/broadcast/dvb/sites/999999",
        &jar,
        IP_DVB_SITES,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dvb_detail_endpoints_are_scoped_to_the_service(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_SCOPE,
        "dvb-scope-admin",
        "dvb scope password",
    )
    .await;
    let dab: BroadcastFixtures = broadcast::seed(&state.db).await;
    let dvb: DvbFixtures = broadcast::seed_dvb(&state.db).await;

    for uri in [
        "/api/v1/broadcast/dab/networks/dvb:mux3".to_string(),
        "/api/v1/broadcast/dvb/networks/dab:muxr3".to_string(),
        format!("/api/v1/broadcast/dab/sites/{}", dvb.warsaw_site_id),
        format!("/api/v1/broadcast/dvb/sites/{}", dab.warsaw_site_id),
        format!(
            "/api/v1/broadcast/dvb/networks/{}",
            broadcast::DVB_5G_NETWORK_KEY
        ),
        format!("/api/v1/broadcast/dvb/sites/{}", dvb.gdansk_5g_site_id),
    ] {
        let response = get(&app, &uri, &jar, IP_DVB_SCOPE).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }

    for uri in [
        "/api/v1/broadcast/atsc/summary",
        "/api/v1/broadcast/atsc/networks",
        "/api/v1/broadcast/dvbt/sites",
    ] {
        let response = get(&app, uri, &jar, IP_DVB_SCOPE).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }

    for (uri, expected) in [
        ("/api/v1/broadcast/dab/networks", 3),
        ("/api/v1/broadcast/dvb/networks", 4),
        ("/api/v1/broadcast/dab/sites", 3),
        ("/api/v1/broadcast/dvb/sites", 5),
    ] {
        let body = body_json(get(&app, uri, &jar, IP_DVB_SCOPE).await).await;
        assert_eq!(body["total"], expected, "list isolation for {uri}");
    }

    let dab_networks =
        body_json(get(&app, "/api/v1/broadcast/dab/networks", &jar, IP_DVB_SCOPE).await).await;
    assert!(
        dab_networks["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| !item["key"].as_str().unwrap_or_default().starts_with("dvb:")),
        "DAB network list must not expose DVB keys"
    );
    let dvb_networks =
        body_json(get(&app, "/api/v1/broadcast/dvb/networks", &jar, IP_DVB_SCOPE).await).await;
    assert!(
        dvb_networks["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| !item["key"].as_str().unwrap_or_default().starts_with("dab:")),
        "DVB network list must not expose DAB keys"
    );
}

async fn assert_dvb_gate_hides_data(
    app: &Router,
    jar: &CookieJar,
    ip: &str,
    site_id: i64,
    expected_enabled: bool,
    expected_license: &str,
) {
    let summary = body_json(get(app, "/api/v1/broadcast/dvb/summary", jar, ip).await).await;
    assert_eq!(summary["service"], "dvb");
    assert_eq!(summary["network_count"], 0);
    assert_eq!(summary["multiplex_count"], 0);
    assert_eq!(summary["site_count"], 0);
    assert_eq!(summary["transmitter_count"], 0);
    assert_eq!(summary["as_of"], Value::Null);
    assert_eq!(summary["stale"], true);
    assert_eq!(summary["source"]["enabled"], expected_enabled);
    assert_eq!(summary["source"]["license_status"], expected_license);

    let networks = body_json(get(app, "/api/v1/broadcast/dvb/networks", jar, ip).await).await;
    assert_eq!(networks["total"], 0);

    let sites = body_json(get(app, "/api/v1/broadcast/dvb/sites", jar, ip).await).await;
    assert_eq!(sites["total"], 0);

    let network_detail = get(app, "/api/v1/broadcast/dvb/networks/dvb:mux3", jar, ip).await;
    assert_eq!(network_detail.status(), StatusCode::NOT_FOUND);

    let site_detail = get(
        app,
        &format!("/api/v1/broadcast/dvb/sites/{site_id}"),
        jar,
        ip,
    )
    .await;
    assert_eq!(site_detail.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dvb_endpoints_hide_data_while_source_gate_is_closed(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_GATE,
        "dvb-gate-admin",
        "dvb gate password",
    )
    .await;
    let fixtures = broadcast::seed_dvb(&state.db).await;

    broadcast::set_dvb_gate(&state.db, true, "pending").await;
    assert_dvb_gate_hides_data(
        &app,
        &jar,
        IP_DVB_GATE,
        fixtures.warsaw_site_id,
        true,
        "pending",
    )
    .await;

    broadcast::set_dvb_gate(&state.db, false, "approved").await;
    assert_dvb_gate_hides_data(
        &app,
        &jar,
        IP_DVB_GATE,
        fixtures.warsaw_site_id,
        false,
        "approved",
    )
    .await;

    broadcast::open_dvb_gate(&state.db).await;
    let reopened =
        body_json(get(&app, "/api/v1/broadcast/dvb/sites", &jar, IP_DVB_GATE).await).await;
    assert_eq!(reopened["total"], 5);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dvb_responses_never_expose_raw_and_never_write_uke_tables(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_RAW,
        "dvb-raw-admin",
        "dvb raw password",
    )
    .await;
    let fixtures = broadcast::seed_dvb(&state.db).await;
    let before = broadcast::regulatory_counts(&state.db).await;

    let mut bodies = Vec::new();
    for uri in [
        "/api/v1/broadcast/dvb/summary".to_string(),
        "/api/v1/broadcast/dvb/networks".to_string(),
        "/api/v1/broadcast/dvb/networks/dvb:mux3".to_string(),
        "/api/v1/broadcast/dvb/sites".to_string(),
        format!("/api/v1/broadcast/dvb/sites/{}", fixtures.katowice_site_id),
    ] {
        let response = get(&app, &uri, &jar, IP_DVB_RAW).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        bodies.push(body_json(response).await);
    }

    for body in &bodies {
        assert!(
            !body.to_string().contains(RAW_SENTINEL),
            "the internal raw column must never reach the API: {body}"
        );
        assert!(
            body.get("raw").is_none(),
            "no top-level raw field is allowed: {body}"
        );
    }

    let after = broadcast::regulatory_counts(&state.db).await;
    assert_eq!(
        before, after,
        "broadcast reads must never write stations, station_channels, \
         station_sources, station_history, or network_sites"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dvb_full_snapshot_summary_excludes_5g(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DVB_FULL,
        "dvb-full-admin",
        "dvb full password",
    )
    .await;
    broadcast::seed_full_dvb(&state.db).await;

    let body = body_json(get(&app, "/api/v1/broadcast/dvb/summary", &jar, IP_DVB_FULL).await).await;
    assert_eq!(body["service"], "dvb");
    assert_eq!(body["source_key"], "UKE_DVB");
    assert_eq!(body["network_count"], 13);
    assert_eq!(body["multiplex_count"], 93);
    assert_eq!(body["site_count"], 629);
    assert_eq!(body["transmitter_count"], 647);
    assert!(!body["as_of"].is_null());
    assert_eq!(body["stale"], false);
    assert_eq!(body["source"]["key"], "UKE_DVB");
    assert_eq!(body["source"]["license"], "CC BY 4.0");
    assert!(
        body["source"]["attribution"]
            .as_str()
            .expect("attribution")
            .contains("stacji telewizyjnych")
    );

    let (networks, multiplexes, sites, transmitters, current): (i64, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT
                 (SELECT count(*) FROM broadcast_networks WHERE source_key = 'UKE_DVB'),
                 (SELECT count(*) FROM broadcast_multiplexes WHERE source_key = 'UKE_DVB'),
                 (SELECT count(*) FROM broadcast_sites WHERE source_key = 'UKE_DVB'),
                 (SELECT count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DVB'),
                 (SELECT count(*) FROM broadcast_transmitters
                   WHERE source_key = 'UKE_DVB' AND is_current)",
        )
        .fetch_one(&state.db)
        .await
        .expect("stored DVB rows");
    assert_eq!(
        (networks, multiplexes, sites, transmitters, current),
        (14, 94, 632, 654, 650),
        "the full fixture keeps the 5G experiment in the database"
    );

    let (five_g_networks, five_g_multiplexes, five_g_sites, five_g_transmitters): (
        i64,
        i64,
        i64,
        i64,
    ) = sqlx::query_as(
        "SELECT
             (SELECT count(*) FROM broadcast_networks
               WHERE source_key = 'UKE_DVB' AND standard = '5G_BROADCAST'),
             (SELECT count(*) FROM broadcast_multiplexes m
               JOIN broadcast_networks n ON n.id = m.network_id
               WHERE m.source_key = 'UKE_DVB' AND n.standard = '5G_BROADCAST'),
             (SELECT count(DISTINCT t.site_id) FROM broadcast_transmitters t
               JOIN broadcast_multiplexes m ON m.id = t.multiplex_id
               JOIN broadcast_networks n ON n.id = m.network_id
               WHERE t.source_key = 'UKE_DVB' AND n.standard = '5G_BROADCAST'),
             (SELECT count(*) FROM broadcast_transmitters t
               JOIN broadcast_multiplexes m ON m.id = t.multiplex_id
               JOIN broadcast_networks n ON n.id = m.network_id
               WHERE t.source_key = 'UKE_DVB' AND n.standard = '5G_BROADCAST'
                 AND t.is_current)",
    )
    .fetch_one(&state.db)
    .await
    .expect("stored 5G rows");
    assert_eq!(
        (
            five_g_networks,
            five_g_multiplexes,
            five_g_sites,
            five_g_transmitters
        ),
        (1, 1, 3, 3),
        "the full snapshot stores but hides the 5G experiment"
    );

    let visible_current_muxes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadcast_multiplexes m
         JOIN broadcast_networks n ON n.id = m.network_id
         WHERE m.source_key = 'UKE_DVB' AND n.standard <> '5G_BROADCAST'
           AND m.status IN ('active', 'experimental')",
    )
    .fetch_one(&state.db)
    .await
    .expect("visible current multiplexes");
    assert_eq!(visible_current_muxes, 91);

    let sites_with_current: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT t.site_id) FROM broadcast_transmitters t
         JOIN broadcast_multiplexes m ON m.id = t.multiplex_id
         JOIN broadcast_networks n ON n.id = m.network_id
         WHERE t.source_key = 'UKE_DVB' AND n.standard <> '5G_BROADCAST'
           AND t.is_current",
    )
    .fetch_one(&state.db)
    .await
    .expect("sites with current DVB transmitters");
    assert_eq!(sites_with_current, 628);

    let networks =
        body_json(get(&app, "/api/v1/broadcast/dvb/networks", &jar, IP_DVB_FULL).await).await;
    assert_eq!(networks["total"], 13);
    assert!(
        networks["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["key"] != broadcast::DVB_5G_NETWORK_KEY)
    );

    let sites = body_json(get(&app, "/api/v1/broadcast/dvb/sites", &jar, IP_DVB_FULL).await).await;
    assert_eq!(sites["total"], 629);
}
