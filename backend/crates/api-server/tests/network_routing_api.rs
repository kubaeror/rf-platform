//! Wave 7 logical ASN/prefix/peering/routing analytics API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_routing_api -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_routing::{
    ANALYTICS, ASNS, LOGICAL_NOTICE, PEERING, PREFIXES, assert_no_forbidden_keys, get, get_error,
    get_json, logged_in, seed,
};

const IP: &str = "198.51.100.250";
const ADMIN_USERNAME: &str = "network-routing-admin";
const ADMIN_PASSWORD: &str = "network routing password";

fn assert_no_routing_forbidden(body: &Value) {
    assert_no_forbidden_keys(body);
    let serialized = serde_json::to_string(body).expect("serialize");
    for key in [
        "peer_ip",
        "next_hop",
        "next_hop_ip",
        "as_path",
        "uuid",
        "quadkey",
        "tile_x",
        "tile_y",
        "prefix_raw",
    ] {
        let needle = format!("\"{key}\"");
        assert!(
            !serialized.contains(&needle),
            "forbidden routing key {key} leaked: {serialized}"
        );
    }
}

fn asn_items(body: &Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["asn"].as_i64().expect("asn"))
        .collect()
}

fn prefixes(body: &Value) -> Vec<&str> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["prefix"].as_str().expect("prefix"))
        .collect()
}

fn item_asn(body: &Value, asn: i64) -> &Value {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["asn"] == asn)
        .unwrap_or_else(|| panic!("missing ASN {asn}: {body}"))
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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_endpoints_require_auth_reject_as_of_and_validate(pool: PgPool) {
    let state = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = common::CookieJar::default();
    for uri in [ASNS, PREFIXES, PEERING, ANALYTICS] {
        let response = get(&app, uri, &anonymous, IP).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = common::body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }
    let detail_uri = format!("{ASNS}/64500");
    let response = get(&app, &detail_uri, &anonymous, IP).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    for base in [ASNS, PREFIXES, PEERING, ANALYTICS] {
        let response = get(&app, base, &jar, IP).await;
        assert_eq!(response.status(), StatusCode::OK, "{base}");
        assert_eq!(
            response
                .headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "{base}"
        );
        let body = common::body_json(response).await;
        assert_no_routing_forbidden(&body);
        assert_eq!(body["logical_notice"], LOGICAL_NOTICE, "{base}");

        let (status, error) = get_error(&app, &format!("{base}?as_of=2026-01-01"), &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{base}");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{base}"
        );
    }
    let response = get(&app, &format!("{detail_uri}?as_of=2026-01-01"), &jar, IP).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = common::body_json(response).await;
    assert_eq!(
        body["error"]["message"],
        "as_of is not supported for current data"
    );

    let long_q = "a".repeat(121);
    for uri in [
        format!("{ASNS}?country=POL"),
        format!("{ASNS}?country=P1"),
        format!("{ASNS}?relationship=BOGUS"),
        format!("{ASNS}?has_ixp=maybe"),
        format!("{ASNS}?has_prefix=yes"),
        format!("{ASNS}?q={long_q}"),
        format!("{ASNS}?limit=abc"),
        format!("{ASNS}?limit=-1"),
        format!("{ASNS}?offset=-1"),
        format!("{ASNS}/0"),
        format!("{ASNS}/abc"),
        format!("{ASNS}/4294967296"),
        format!("{PREFIXES}?prefix=not-a-prefix"),
        format!("{PREFIXES}?prefix=198.51.100.0/33"),
        format!("{PREFIXES}?prefix=2001:db8::/129"),
        format!("{PREFIXES}?prefix=198.51.100.0/24%27%20OR%201%3D1"),
        format!("{PREFIXES}?origin_asn=0"),
        format!("{PREFIXES}?origin_asn=4294967296"),
        format!("{PREFIXES}?country=P1"),
        format!("{PREFIXES}?rpki_status=BOGUS"),
        format!("{PREFIXES}?limit=abc"),
        format!("{PREFIXES}?offset=-1"),
        format!("{PEERING}?asn=0"),
        format!("{PEERING}?asn=4294967296"),
        format!("{PEERING}?relationship=BOGUS"),
        format!("{PEERING}?limit=abc"),
        format!("{PEERING}?offset=-1"),
        format!("{ANALYTICS}?country=POL"),
        format!("{ANALYTICS}?country=P1"),
    ] {
        let (status, body) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
    }

    for (uri, expected_field) in [
        (format!("{ASNS}?relationship=BOGUS"), "UPSTREAM"),
        (format!("{ASNS}?has_ixp=maybe"), "true"),
        (format!("{PREFIXES}?rpki_status=BOGUS"), "UNKNOWN"),
        (format!("{PREFIXES}?prefix=not-a-prefix"), "prefix"),
        (format!("{PEERING}?relationship=BOGUS"), "UPSTREAM"),
        (format!("{ANALYTICS}?country=POL"), "two-letter"),
    ] {
        let (_, error) = get_error(&app, &uri, &jar, IP).await;
        let message = error["error"]["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(expected_field),
            "{uri}: expected {expected_field} in {message}"
        );
    }

    for uri in [
        format!("{ASNS}/64599"),
        format!("{ASNS}/64503"),
        format!("{ASNS}/64504"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(error["error"]["code"], "not_found", "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn asns_list_filters_counts_and_detail(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let list = get_json(&app, ASNS, &jar, IP).await;
    assert_no_routing_forbidden(&list);
    assert_eq!(list["total"], 3);
    assert_eq!(list["limit"], 50);
    assert_eq!(list["offset"], 0);
    assert_eq!(asn_items(&list), vec![64500, 64501, 64502]);

    let alpha = item_asn(&list, 64500);
    assert_eq!(alpha["id"], fixtures.asn_alpha_id);
    assert_eq!(alpha["name"], "Test ASN Alpha");
    assert_eq!(alpha["country_code"], "PL");
    assert_eq!(alpha["operator_id"], fixtures.operator_alpha);
    assert_eq!(alpha["operator_name"], "Test Network");
    assert_eq!(alpha["ixp_count"], 1);
    assert_eq!(alpha["city_count"], 1);
    assert_eq!(alpha["prefix_count_v4"], 1);
    assert_eq!(alpha["prefix_count_v6"], 1);
    assert_eq!(alpha["prefix_count_invalid_rpki"], 0);
    assert_eq!(alpha["sources"], json!(["ROUTEVIEWS"]));
    assert_eq!(alpha["observed_at"], "2026-02-06");

    let beta = item_asn(&list, 64501);
    assert_eq!(beta["name"], "Test ASN Beta");
    assert_eq!(beta["country_code"], "DE");
    assert_eq!(beta["operator_id"], fixtures.operator_beta);
    assert_eq!(beta["operator_name"], "Test Operator Beta");
    assert_eq!(beta["ixp_count"], 0);
    assert_eq!(beta["city_count"], 0);
    assert_eq!(beta["prefix_count_v4"], 2);
    assert_eq!(beta["prefix_count_v6"], 0);
    assert_eq!(beta["prefix_count_invalid_rpki"], 1);
    assert_eq!(beta["sources"], json!(["ROUTEVIEWS"]));
    assert_eq!(beta["observed_at"], "2026-02-06");

    let gamma = item_asn(&list, 64502);
    assert_eq!(gamma["name"], "Test ASN Gamma");
    assert_eq!(gamma["operator_id"], Value::Null);
    assert_eq!(gamma["operator_name"], Value::Null);
    assert_eq!(gamma["ixp_count"], 0);
    assert_eq!(gamma["city_count"], 0);
    assert_eq!(gamma["prefix_count_v4"], 0);
    assert_eq!(gamma["prefix_count_v6"], 0);
    assert_eq!(gamma["prefix_count_invalid_rpki"], 0);
    assert_eq!(gamma["sources"], json!(["ROUTEVIEWS"]));
    assert_eq!(gamma["observed_at"], Value::Null);

    let pl = get_json(&app, &format!("{ASNS}?country=pl"), &jar, IP).await;
    assert_eq!(asn_items(&pl), vec![64500, 64502]);
    let q_alpha = get_json(&app, &format!("{ASNS}?q=alpha"), &jar, IP).await;
    assert_eq!(asn_items(&q_alpha), vec![64500]);
    let q_asn = get_json(&app, &format!("{ASNS}?q=AS64501"), &jar, IP).await;
    assert_eq!(asn_items(&q_asn), vec![64501]);
    let with_ixp = get_json(&app, &format!("{ASNS}?has_ixp=true"), &jar, IP).await;
    assert_eq!(asn_items(&with_ixp), vec![64500]);
    let without_ixp = get_json(&app, &format!("{ASNS}?has_ixp=false"), &jar, IP).await;
    assert_eq!(asn_items(&without_ixp), vec![64501, 64502]);
    let with_prefix = get_json(&app, &format!("{ASNS}?has_prefix=true"), &jar, IP).await;
    assert_eq!(asn_items(&with_prefix), vec![64500, 64501]);
    let without_prefix = get_json(&app, &format!("{ASNS}?has_prefix=false"), &jar, IP).await;
    assert_eq!(asn_items(&without_prefix), vec![64502]);
    let peers = get_json(&app, &format!("{ASNS}?relationship=PEER"), &jar, IP).await;
    assert_eq!(asn_items(&peers), vec![64500, 64501]);
    let upstream = get_json(&app, &format!("{ASNS}?relationship=UPSTREAM"), &jar, IP).await;
    assert_eq!(asn_items(&upstream), vec![64500, 64501]);
    let downstream = get_json(&app, &format!("{ASNS}?relationship=DOWNSTREAM"), &jar, IP).await;
    assert_eq!(downstream["total"], 0, "pending RIPE_RIS edge hidden");
    assert_eq!(downstream["items"], json!([]));

    let page = get_json(&app, &format!("{ASNS}?limit=1&offset=1"), &jar, IP).await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(asn_items(&page), vec![64501]);
    let clamped = get_json(&app, &format!("{ASNS}?limit=0"), &jar, IP).await;
    assert_eq!(clamped["limit"], 1);
    assert_eq!(asn_items(&clamped), vec![64500]);
    let capped = get_json(&app, &format!("{ASNS}?limit=999"), &jar, IP).await;
    assert_eq!(capped["limit"], 200);
    assert_eq!(asn_items(&capped), vec![64500, 64501, 64502]);

    let detail = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_no_routing_forbidden(&detail);
    assert_eq!(detail["logical_notice"], LOGICAL_NOTICE);
    assert_eq!(detail["asn"]["asn"], 64500);
    assert_eq!(detail["asn"]["operator_name"], "Test Network");
    assert_eq!(detail["asn"]["ixp_count"], 1);
    assert_eq!(detail["asn"]["city_count"], 1);
    let detail_prefixes = detail["prefixes"].as_array().expect("prefixes");
    assert_eq!(detail_prefixes.len(), 2);
    assert_eq!(detail_prefixes[0]["prefix"], "198.51.100.0/24");
    assert_eq!(detail_prefixes[0]["af"], 4);
    assert_eq!(detail_prefixes[0]["origin_asn"], 64500);
    assert_eq!(detail_prefixes[0]["origin_name"], "Test ASN Alpha");
    assert_eq!(detail_prefixes[0]["country_code"], "PL");
    assert_eq!(detail_prefixes[0]["rpki_status"], "UNKNOWN");
    assert_eq!(detail_prefixes[0]["observed_at"], "2026-02-01");
    assert_eq!(detail_prefixes[0]["source_key"], "ROUTEVIEWS");
    assert_eq!(detail_prefixes[1]["prefix"], "2001:db8::/32");
    assert_eq!(detail_prefixes[1]["af"], 6);

    let detail_edges = detail["edges"].as_array().expect("edges");
    assert_eq!(detail_edges.len(), 4);
    assert_eq!(detail_edges[0]["from_asn"], 64500);
    assert_eq!(detail_edges[0]["from_name"], "Test ASN Alpha");
    assert_eq!(detail_edges[0]["to_asn"], 64501);
    assert_eq!(detail_edges[0]["to_name"], "Test ASN Beta");
    assert_eq!(detail_edges[0]["relationship"], "UPSTREAM");
    assert_eq!(detail_edges[0]["collectors_count"], 5);
    assert_eq!(detail_edges[0]["observed_at"], "2026-02-05");
    assert_eq!(detail_edges[0]["source_key"], "ROUTEVIEWS");
    assert_eq!(detail_edges[1]["from_asn"], 64500);
    assert_eq!(detail_edges[1]["to_asn"], 64501);
    assert_eq!(detail_edges[1]["relationship"], "PEER");
    assert_eq!(detail_edges[1]["collectors_count"], 4);
    assert_eq!(detail_edges[1]["observed_at"], "2026-02-03");
    assert_eq!(detail_edges[2]["relationship"], "PEER");
    assert_eq!(detail_edges[2]["collectors_count"], 3);
    assert_eq!(detail_edges[2]["observed_at"], "2026-02-04");
    assert_eq!(detail_edges[3]["relationship"], "PEER");
    assert_eq!(detail_edges[3]["collectors_count"], 2);
    assert_eq!(detail_edges[3]["observed_at"], "2026-02-06");

    let detail_ixps = detail["ixps"].as_array().expect("ixps");
    assert_eq!(detail_ixps.len(), 1);
    assert_eq!(detail_ixps[0]["ix_name"], "PeeringDB IXP Beta");
    assert_eq!(detail_ixps[0]["city_name"], "Warszawa");
    assert_eq!(detail_ixps[0]["country_code"], "PL");
    assert_eq!(detail_ixps[0]["location_precision"], "CITY");

    let beta_detail = get_json(&app, &format!("{ASNS}/64501"), &jar, IP).await;
    assert_no_routing_forbidden(&beta_detail);
    assert_eq!(beta_detail["logical_notice"], LOGICAL_NOTICE);
    assert_eq!(
        beta_detail["prefixes"].as_array().expect("prefixes").len(),
        2
    );
    assert_eq!(beta_detail["prefixes"][0]["prefix"], "192.0.2.0/24");
    assert_eq!(beta_detail["prefixes"][0]["rpki_status"], "INVALID");
    assert_eq!(beta_detail["prefixes"][1]["prefix"], "203.0.113.0/24");
    assert_eq!(beta_detail["ixps"], json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prefixes_list_filters_sort_and_pagination(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let list = get_json(&app, PREFIXES, &jar, IP).await;
    assert_no_routing_forbidden(&list);
    assert_eq!(list["total"], 4);
    assert_eq!(
        prefixes(&list),
        vec![
            "192.0.2.0/24",
            "198.51.100.0/24",
            "203.0.113.0/24",
            "2001:db8::/32"
        ]
    );
    let first = &list["items"][0];
    assert_eq!(first["af"], 4);
    assert_eq!(first["origin_asn"], 64501);
    assert_eq!(first["origin_name"], "Test ASN Beta");
    assert_eq!(first["country_code"], "DE");
    assert_eq!(first["rpki_status"], "INVALID");
    assert_eq!(first["observed_at"], "2026-02-04");
    assert_eq!(first["source_key"], "ROUTEVIEWS");
    let second = &list["items"][1];
    assert_eq!(second["origin_asn"], 64500);
    assert_eq!(second["origin_name"], "Test ASN Alpha");
    assert_eq!(second["country_code"], "PL");
    assert_eq!(second["rpki_status"], "UNKNOWN");
    assert_eq!(second["observed_at"], "2026-02-01");

    let by_prefix = get_json(
        &app,
        &format!("{PREFIXES}?prefix=198.51.100.0/24"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(prefixes(&by_prefix), vec!["198.51.100.0/24"]);
    let by_v6 = get_json(&app, &format!("{PREFIXES}?prefix=2001:db8::/32"), &jar, IP).await;
    assert_eq!(prefixes(&by_v6), vec!["2001:db8::/32"]);
    let by_origin = get_json(&app, &format!("{PREFIXES}?origin_asn=64500"), &jar, IP).await;
    assert_eq!(
        prefixes(&by_origin),
        vec!["198.51.100.0/24", "2001:db8::/32"]
    );
    let by_country = get_json(&app, &format!("{PREFIXES}?country=de"), &jar, IP).await;
    assert_eq!(
        prefixes(&by_country),
        vec!["192.0.2.0/24", "203.0.113.0/24"]
    );
    let unknown = get_json(&app, &format!("{PREFIXES}?rpki_status=UNKNOWN"), &jar, IP).await;
    assert_eq!(
        prefixes(&unknown),
        vec!["198.51.100.0/24", "203.0.113.0/24", "2001:db8::/32"]
    );
    let invalid = get_json(&app, &format!("{PREFIXES}?rpki_status=invalid"), &jar, IP).await;
    assert_eq!(prefixes(&invalid), vec!["192.0.2.0/24"]);

    let page = get_json(&app, &format!("{PREFIXES}?limit=2&offset=1"), &jar, IP).await;
    assert_eq!(page["total"], 4);
    assert_eq!(page["limit"], 2);
    assert_eq!(page["offset"], 1);
    assert_eq!(prefixes(&page), vec!["198.51.100.0/24", "203.0.113.0/24"]);
    let clamped = get_json(&app, &format!("{PREFIXES}?limit=0"), &jar, IP).await;
    assert_eq!(clamped["limit"], 1);
    assert_eq!(prefixes(&clamped).len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn peering_list_filters_sort_and_pagination(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let list = get_json(&app, PEERING, &jar, IP).await;
    assert_no_routing_forbidden(&list);
    assert_eq!(list["total"], 4);
    let items = list["items"].as_array().expect("items");
    assert_eq!(items.len(), 4);
    assert_eq!(items[0]["from_asn"], 64500);
    assert_eq!(items[0]["from_name"], "Test ASN Alpha");
    assert_eq!(items[0]["to_asn"], 64501);
    assert_eq!(items[0]["to_name"], "Test ASN Beta");
    assert_eq!(items[0]["relationship"], "UPSTREAM");
    assert_eq!(items[0]["collectors_count"], 5);
    assert_eq!(items[0]["observed_at"], "2026-02-05");
    assert_eq!(items[0]["source_key"], "ROUTEVIEWS");
    assert_eq!(items[1]["from_asn"], 64500);
    assert_eq!(items[1]["to_asn"], 64501);
    assert_eq!(items[1]["relationship"], "PEER");
    assert_eq!(items[1]["collectors_count"], 4);
    assert_eq!(items[1]["observed_at"], "2026-02-03");
    assert_eq!(items[1]["source_key"], "ROUTEVIEWS");
    assert_eq!(items[2]["from_asn"], 64500);
    assert_eq!(items[2]["to_asn"], 64501);
    assert_eq!(items[2]["relationship"], "PEER");
    assert_eq!(items[2]["collectors_count"], 3);
    assert_eq!(items[2]["observed_at"], "2026-02-04");
    assert_eq!(items[3]["from_asn"], 64501);
    assert_eq!(items[3]["to_asn"], 64500);
    assert_eq!(items[3]["relationship"], "PEER");
    assert_eq!(items[3]["collectors_count"], 2);
    assert_eq!(items[3]["observed_at"], "2026-02-06");

    for asn in [64500, 64501] {
        let filtered = get_json(&app, &format!("{PEERING}?asn={asn}"), &jar, IP).await;
        assert_eq!(filtered["total"], 4, "asn filters either side");
    }
    let none = get_json(&app, &format!("{PEERING}?asn=64502"), &jar, IP).await;
    assert_eq!(none["total"], 0);
    assert_eq!(none["items"], json!([]));

    let upstream = get_json(&app, &format!("{PEERING}?relationship=upstream"), &jar, IP).await;
    assert_eq!(upstream["total"], 1);
    assert_eq!(upstream["items"][0]["relationship"], "UPSTREAM");
    let peer_edges = get_json(&app, &format!("{PEERING}?relationship=peer"), &jar, IP).await;
    assert_eq!(peer_edges["total"], 3);
    assert_eq!(peer_edges["items"][0]["collectors_count"], 4);
    assert_eq!(peer_edges["items"][1]["collectors_count"], 3);
    assert_eq!(peer_edges["items"][2]["collectors_count"], 2);
    let downstream = get_json(
        &app,
        &format!("{PEERING}?relationship=DOWNSTREAM"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(downstream["total"], 0, "pending RIPE_RIS edge hidden");

    let page = get_json(&app, &format!("{PEERING}?limit=1&offset=1"), &jar, IP).await;
    assert_eq!(page["total"], 4);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);
    assert_eq!(page["items"][0]["relationship"], "PEER");
    assert_eq!(page["items"][0]["collectors_count"], 4);
    let clamped = get_json(&app, &format!("{PEERING}?limit=0"), &jar, IP).await;
    assert_eq!(clamped["limit"], 1);
    assert_eq!(clamped["items"].as_array().expect("items").len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_analytics_totals_breakdowns_and_country_filter(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let body = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_routing_forbidden(&body);
    assert!(body["generated_at"].as_str().is_some());
    assert_eq!(body["gated"], false);
    assert_eq!(body["logical_notice"], LOGICAL_NOTICE);
    let totals = &body["totals"];
    assert_eq!(totals["asns"], 3);
    assert_eq!(totals["prefixes_v4"], 3);
    assert_eq!(totals["prefixes_v6"], 1);
    assert_eq!(totals["edges"], 2, "distinct directed ASN pairs");
    assert_eq!(
        totals["peering_edges"], 4,
        "same-pair duplicate edge rows still counted"
    );
    assert_eq!(totals["observations"], 2);
    assert_eq!(totals["collectors"], 2);

    let by_country = body["by_country"].as_array().expect("by_country");
    assert_eq!(by_country.len(), 2);
    assert_eq!(by_country[0]["country_code"], "PL");
    assert_eq!(by_country[0]["country_name_pl"], "Polska");
    assert_eq!(by_country[0]["asns"], 2);
    assert_eq!(by_country[0]["prefixes_v4"], 1);
    assert_eq!(by_country[0]["prefixes_v6"], 1);
    assert_eq!(by_country[0]["edges"], 2);
    assert_eq!(by_country[0]["observations"], 1);
    assert_eq!(by_country[1]["country_code"], "DE");
    assert_eq!(by_country[1]["country_name_pl"], "Niemcy");
    assert_eq!(by_country[1]["asns"], 1);
    assert_eq!(by_country[1]["prefixes_v4"], 2);
    assert_eq!(by_country[1]["prefixes_v6"], 0);
    assert_eq!(by_country[1]["edges"], 2);
    assert_eq!(by_country[1]["observations"], 1);

    assert_eq!(
        body["by_relationship"],
        json!([
            {"relationship": "PEER", "edges": 2},
            {"relationship": "UPSTREAM", "edges": 1}
        ])
    );

    let by_source_rows = body["by_source"].as_array().expect("by_source");
    let freshness_rows = body["freshness"].as_array().expect("freshness");
    assert_eq!(by_source_rows.len(), 8);
    assert_eq!(freshness_rows.len(), 8);
    let source_keys: Vec<&str> = by_source_rows
        .iter()
        .map(|row| row["source_key"].as_str().expect("source_key"))
        .collect();
    let freshness_keys: Vec<&str> = freshness_rows
        .iter()
        .map(|row| row["key"].as_str().expect("key"))
        .collect();
    assert_eq!(source_keys, freshness_keys);
    assert!(!source_keys.contains(&"PEERINGDB"));
    for key in [
        "ROUTEVIEWS",
        "RIPE_RIS",
        "RIPESTAT",
        "RPKI_RIPE",
        "CAIDA_AS_RANK",
        "CAIDA_ITDK",
        "BGP_TOOLS",
        "TOPOLOGY_ZOO",
    ] {
        assert!(source_keys.contains(&key), "missing routing source {key}");
    }
    let routeviews = by_source(&body, "ROUTEVIEWS");
    assert_eq!(routeviews["asns"], 3);
    assert_eq!(routeviews["prefixes"], 4);
    assert_eq!(
        routeviews["edges"], 4,
        "by_source edges counts duplicate edge rows including same relationship"
    );
    assert_eq!(routeviews["observations"], 2);
    assert_eq!(routeviews["data_available"], true);
    let ripe = by_source(&body, "RIPE_RIS");
    assert_eq!(ripe["asns"], 0);
    assert_eq!(ripe["prefixes"], 0);
    assert_eq!(ripe["edges"], 0);
    assert_eq!(ripe["observations"], 0);
    assert_eq!(ripe["data_available"], false);
    assert_eq!(freshness(&body, "ROUTEVIEWS")["enabled"], true);
    assert_eq!(freshness(&body, "ROUTEVIEWS")["license_status"], "approved");
    assert_eq!(freshness(&body, "RIPE_RIS")["enabled"], false);
    assert_eq!(freshness(&body, "RIPE_RIS")["license_status"], "pending");

    let pl = get_json(&app, &format!("{ANALYTICS}?country=pl"), &jar, IP).await;
    assert_no_routing_forbidden(&pl);
    assert_eq!(pl["gated"], false);
    assert_eq!(pl["totals"]["asns"], 2);
    assert_eq!(pl["totals"]["prefixes_v4"], 1);
    assert_eq!(pl["totals"]["prefixes_v6"], 1);
    assert_eq!(pl["totals"]["edges"], 2);
    assert_eq!(pl["totals"]["peering_edges"], 4);
    assert_eq!(pl["totals"]["observations"], 1);
    assert_eq!(pl["totals"]["collectors"], 1);
    assert_eq!(pl["by_country"].as_array().expect("by_country").len(), 1);
    assert_eq!(pl["by_country"][0]["country_code"], "PL");
    assert_eq!(
        pl["by_relationship"],
        json!([
            {"relationship": "PEER", "edges": 2},
            {"relationship": "UPSTREAM", "edges": 1}
        ])
    );
    assert_eq!(by_source(&pl, "ROUTEVIEWS")["asns"], 2);
    assert_eq!(by_source(&pl, "ROUTEVIEWS")["prefixes"], 2);
    assert_eq!(by_source(&pl, "ROUTEVIEWS")["edges"], 4);
    assert_eq!(by_source(&pl, "ROUTEVIEWS")["observations"], 1);

    let de = get_json(&app, &format!("{ANALYTICS}?country=DE"), &jar, IP).await;
    assert_eq!(de["totals"]["asns"], 1);
    assert_eq!(de["totals"]["prefixes_v4"], 2);
    assert_eq!(de["totals"]["prefixes_v6"], 0);
    assert_eq!(de["totals"]["edges"], 2);
    assert_eq!(de["totals"]["peering_edges"], 4);
    assert_eq!(de["totals"]["observations"], 1);
    assert_eq!(de["totals"]["collectors"], 1);
    assert_eq!(by_source(&de, "ROUTEVIEWS")["asns"], 1);
    assert_eq!(by_source(&de, "ROUTEVIEWS")["prefixes"], 2);
    assert_eq!(by_source(&de, "ROUTEVIEWS")["edges"], 4);
    assert_eq!(by_source(&de, "ROUTEVIEWS")["observations"], 1);

    let fr = get_json(&app, &format!("{ANALYTICS}?country=FR"), &jar, IP).await;
    assert_eq!(fr["gated"], false);
    for field in [
        "asns",
        "prefixes_v4",
        "prefixes_v6",
        "edges",
        "peering_edges",
        "observations",
        "collectors",
    ] {
        assert_eq!(fr["totals"][field], 0, "totals.{field}");
    }
    assert_eq!(fr["by_country"], json!([]));
    assert_eq!(fr["by_relationship"], json!([]));
    assert_eq!(fr["by_source"].as_array().expect("by_source").len(), 8);
    assert_eq!(by_source(&fr, "ROUTEVIEWS")["asns"], 0);
    assert_eq!(by_source(&fr, "ROUTEVIEWS")["prefixes"], 0);
    assert_eq!(by_source(&fr, "ROUTEVIEWS")["edges"], 0);
    assert_eq!(by_source(&fr, "ROUTEVIEWS")["observations"], 0);
    assert_eq!(freshness(&fr, "ROUTEVIEWS")["data_available"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn asn_detail_distinct_same_name_ixps_precision_and_null_origin_fallback(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let duplicate_ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, city_id, city_name, country_code,
             location_precision, status, active
         ) VALUES (
             'PEERINGDB', 'dup:ix:1', 'PeeringDB IXP Beta', $1, 'Warszawa',
             'PL', 'CITY', 'ACTIVE', true
         ) RETURNING id",
    )
    .bind(fixtures.pl_city)
    .fetch_one(&pool)
    .await
    .expect("insert duplicate-name IXP");
    sqlx::query(
        "INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count,
             operational_port_count, rs_peer_port_count,
             declared_speed_mbps, operational_speed_mbps, active
         ) VALUES ($1, $2, 'PEERINGDB', 1, 1, 0, 1000, 500, true)",
    )
    .bind(duplicate_ixp_id)
    .bind(fixtures.operator_alpha)
    .execute(&pool)
    .await
    .expect("insert duplicate IXP membership");

    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status,
             source_key, observed_at, active
         ) VALUES (
             '198.51.100.128/25'::cidr, 4, 64500, NULL, 'UNKNOWN',
             'ROUTEVIEWS', '2026-02-10'::date, true
         )",
    )
    .execute(&pool)
    .await
    .expect("insert prefix with null origin_asn_id");

    let detail = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_no_routing_forbidden(&detail);
    assert_eq!(detail["asn"]["ixp_count"], 2);
    assert_eq!(detail["asn"]["city_count"], 1);
    assert_eq!(
        detail["asn"]["prefix_count_v4"], 2,
        "null-id origin fallback counted"
    );
    assert_eq!(detail["asn"]["prefix_count_v6"], 1);
    let ixps = detail["ixps"].as_array().expect("ixps");
    assert_eq!(
        ixps.len(),
        2,
        "two same-name/city/country/precision IXPs must not collapse"
    );
    for ixp in ixps {
        assert_eq!(ixp["ix_name"], "PeeringDB IXP Beta");
        assert_eq!(ixp["city_name"], "Warszawa");
        assert_eq!(ixp["country_code"], "PL");
        assert_eq!(ixp["location_precision"], "CITY");
        assert_eq!(
            ixp.as_object().expect("object").len(),
            4,
            "public IXP presence shape stays four fields"
        );
    }
    let prefixes = detail["prefixes"].as_array().expect("prefixes");
    assert_eq!(prefixes.len(), 3);
    let fallback = prefixes
        .iter()
        .find(|row| row["prefix"] == "198.51.100.128/25")
        .unwrap_or_else(|| panic!("missing fallback prefix: {detail}"));
    assert_eq!(fallback["af"], 4);
    assert_eq!(fallback["origin_asn"], 64500);
    assert_eq!(fallback["origin_name"], "Test ASN Alpha");
    assert_eq!(fallback["country_code"], "PL");
    assert_eq!(fallback["rpki_status"], "UNKNOWN");
    assert_eq!(fallback["source_key"], "ROUTEVIEWS");

    sqlx::query(
        "UPDATE network_ixps SET location_precision = 'EXACT_PUBLIC'
         WHERE source_key = 'PEERINGDB' AND external_id = 'dup:ix:1'",
    )
    .execute(&pool)
    .await
    .expect("set exact public precision");

    let updated = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    let updated_ixps = updated["ixps"].as_array().expect("ixps");
    assert_eq!(updated_ixps.len(), 2);
    let precisions: Vec<&str> = updated_ixps
        .iter()
        .map(|row| row["location_precision"].as_str().expect("precision"))
        .collect();
    assert!(precisions.contains(&"CITY"), "{precisions:?}");
    assert!(
        precisions.contains(&"UNKNOWN"),
        "EXACT_PUBLIC maps to UNKNOWN: {precisions:?}"
    );

    let by_origin = get_json(&app, &format!("{PREFIXES}?origin_asn=64500"), &jar, IP).await;
    assert_eq!(by_origin["total"], 3);
    assert!(
        by_origin["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|row| row["prefix"] == "198.51.100.128/25"
                && row["origin_name"] == "Test ASN Alpha"
                && row["country_code"] == "PL")
    );
    let by_prefix = get_json(
        &app,
        &format!("{PREFIXES}?prefix=198.51.100.128/25"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(by_prefix["total"], 1);
    assert_eq!(by_prefix["items"][0]["origin_asn"], 64500);
    assert_eq!(by_prefix["items"][0]["origin_name"], "Test ASN Alpha");
    assert_eq!(by_prefix["items"][0]["country_code"], "PL");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn asn_detail_caps_prefixes_edges_and_ixps(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status,
             source_key, observed_at, active
         )
         SELECT ('10.' || ((i / 256)::int) || '.' || ((i % 256)::int) || '.0/32')::cidr,
                4, 64502, $1, 'UNKNOWN', 'ROUTEVIEWS', '2026-03-01'::date, true
         FROM generate_series(1, 105) AS i",
    )
    .bind(fixtures.asn_gamma_id)
    .execute(&pool)
    .await
    .expect("insert 105 prefixes");

    sqlx::query(
        "INSERT INTO network_peering_edges (
             from_asn_id, to_asn_id, relationship, source_key,
             observed_at, collectors_count, active
         )
         SELECT $1, $2, 'PEER', 'ROUTEVIEWS',
                '2026-03-01'::date + i, i, true
         FROM generate_series(1, 105) AS i",
    )
    .bind(fixtures.asn_gamma_id)
    .bind(fixtures.asn_alpha_id)
    .execute(&pool)
    .await
    .expect("insert 105 peering edges");

    sqlx::query(
        "WITH inserted AS (
             INSERT INTO network_ixps (
                 source_key, external_id, name, city_id, city_name,
                 country_code, location_precision, status, active
             )
             SELECT 'PEERINGDB', 'cap-ix-' || i, 'Cap IXP ' || i, $1,
                    'Warszawa', 'PL', 'CITY', 'ACTIVE', true
             FROM generate_series(1, 55) AS i
             RETURNING id
         )
         INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count,
             operational_port_count, rs_peer_port_count,
             declared_speed_mbps, operational_speed_mbps, active
         )
         SELECT id, $2, 'PEERINGDB', 1, 1, 0, 100, 100, true
         FROM inserted",
    )
    .bind(fixtures.pl_city)
    .bind(fixtures.operator_alpha)
    .execute(&pool)
    .await
    .expect("insert 55 IXPs and memberships");

    let gamma = get_json(&app, &format!("{ASNS}/64502"), &jar, IP).await;
    assert_no_routing_forbidden(&gamma);
    assert_eq!(gamma["asn"]["prefix_count_v4"], 105);
    assert_eq!(
        gamma["prefixes"].as_array().expect("prefixes").len(),
        100,
        "detail prefixes capped at 100"
    );
    assert_eq!(
        gamma["edges"].as_array().expect("edges").len(),
        100,
        "detail edges capped at 100"
    );
    assert_eq!(gamma["ixps"], json!([]));

    let alpha = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_no_routing_forbidden(&alpha);
    assert_eq!(
        alpha["asn"]["ixp_count"], 56,
        "1 existing + 55 new gated IXPs"
    );
    assert_eq!(
        alpha["ixps"].as_array().expect("ixps").len(),
        50,
        "detail IXP presence capped at 50"
    );
    assert_eq!(alpha["asn"]["city_count"], 1);
}
