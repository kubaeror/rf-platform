//! Wave 7 logical routing source-gate tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_routing_gate -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_routes::set_source_gate;
use common::network_routing::{
    ANALYTICS, ASNS, LOGICAL_NOTICE, PEERING, PREFIXES, assert_no_forbidden_keys, get_error,
    get_json, logged_in, seed,
};

const IP: &str = "198.51.100.251";
const ADMIN_USERNAME: &str = "network-routing-gate-admin";
const ADMIN_PASSWORD: &str = "network routing gate password";

fn asn_items(body: &Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["asn"].as_i64().expect("asn"))
        .collect()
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
async fn pending_ripe_ris_and_inactive_rows_are_hidden(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let asns = get_json(&app, ASNS, &jar, IP).await;
    assert_no_forbidden_keys(&asns);
    assert_eq!(asns["total"], 3);
    assert_eq!(asn_items(&asns), vec![64500, 64501, 64502]);
    assert!(
        !asn_items(&asns).contains(&64503),
        "pending RIPE_RIS ASN hidden"
    );
    assert!(!asn_items(&asns).contains(&64504), "inactive ASN hidden");

    let prefixes = get_json(&app, PREFIXES, &jar, IP).await;
    assert_no_forbidden_keys(&prefixes);
    assert_eq!(
        prefixes["total"], 4,
        "pending RIPE_RIS and inactive prefix hidden"
    );
    assert_eq!(
        prefixes["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| item["source_key"].as_str().expect("source_key"))
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from(["ROUTEVIEWS"])
    );

    let peering = get_json(&app, PEERING, &jar, IP).await;
    assert_no_forbidden_keys(&peering);
    assert_eq!(peering["total"], 3);
    assert!(
        peering["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["source_key"] == "ROUTEVIEWS")
    );

    for uri in [format!("{ASNS}/64503"), format!("{ASNS}/64504")] {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(error["error"]["code"], "not_found");
    }

    let analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_forbidden_keys(&analytics);
    assert_eq!(analytics["gated"], false);
    assert_eq!(analytics["logical_notice"], LOGICAL_NOTICE);
    assert_eq!(analytics["totals"]["asns"], 3);
    assert_eq!(analytics["totals"]["prefixes_v4"], 3);
    assert_eq!(analytics["totals"]["prefixes_v6"], 1);
    assert_eq!(analytics["totals"]["edges"], 2);
    assert_eq!(analytics["totals"]["peering_edges"], 3);
    assert_eq!(analytics["totals"]["observations"], 2);
    assert_eq!(analytics["totals"]["collectors"], 2);

    let ripe = by_source(&analytics, "RIPE_RIS");
    assert_eq!(ripe["asns"], 0);
    assert_eq!(ripe["prefixes"], 0);
    assert_eq!(ripe["edges"], 0);
    assert_eq!(ripe["observations"], 0);
    assert_eq!(ripe["data_available"], false);
    assert_eq!(freshness(&analytics, "RIPE_RIS")["enabled"], false);
    assert_eq!(
        freshness(&analytics, "RIPE_RIS")["license_status"],
        "pending"
    );
    assert_eq!(freshness(&analytics, "ROUTEVIEWS")["data_available"], true);

    let detail = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_no_forbidden_keys(&detail);
    assert_eq!(detail["asn"]["id"], fixtures.asn_alpha_id);
    assert_eq!(detail["asn"]["prefix_count_invalid_rpki"], 0);
    assert_eq!(detail["prefixes"].as_array().expect("prefixes").len(), 2);
    assert_eq!(detail["edges"].as_array().expect("edges").len(), 3);
    assert_eq!(detail["ixps"].as_array().expect("ixps").len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn enabling_ripe_ris_exposes_its_rows_and_pending_gate_flips_back(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    set_source_gate(&state.db, "RIPE_RIS", true, "approved").await;
    let asns = get_json(&app, ASNS, &jar, IP).await;
    assert_eq!(asn_items(&asns), vec![64500, 64501, 64502, 64503]);
    let prefixes = get_json(&app, PREFIXES, &jar, IP).await;
    assert_eq!(prefixes["total"], 5);
    let peering = get_json(&app, PEERING, &jar, IP).await;
    assert_eq!(peering["total"], 4);
    assert!(
        peering["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["source_key"] == "RIPE_RIS" && item["relationship"] == "DOWNSTREAM")
    );
    let analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(analytics["totals"]["asns"], 4);
    assert_eq!(analytics["totals"]["prefixes_v4"], 4);
    assert_eq!(analytics["totals"]["prefixes_v6"], 1);
    assert_eq!(analytics["totals"]["edges"], 2);
    assert_eq!(analytics["totals"]["peering_edges"], 4);
    assert_eq!(analytics["totals"]["observations"], 3);
    assert_eq!(analytics["totals"]["collectors"], 3);
    assert_eq!(by_source(&analytics, "RIPE_RIS")["asns"], 1);
    assert_eq!(by_source(&analytics, "RIPE_RIS")["prefixes"], 1);
    assert_eq!(by_source(&analytics, "RIPE_RIS")["edges"], 1);
    assert_eq!(by_source(&analytics, "RIPE_RIS")["observations"], 1);
    assert_eq!(by_source(&analytics, "RIPE_RIS")["data_available"], true);
    let ripe_detail = get_json(&app, &format!("{ASNS}/64503"), &jar, IP).await;
    assert_eq!(ripe_detail["logical_notice"], LOGICAL_NOTICE);

    set_source_gate(&state.db, "RIPE_RIS", false, "pending").await;
    let restored_asns = get_json(&app, ASNS, &jar, IP).await;
    assert_eq!(asn_items(&restored_asns), vec![64500, 64501, 64502]);
    let restored_prefixes = get_json(&app, PREFIXES, &jar, IP).await;
    assert_eq!(restored_prefixes["total"], 4);
    let restored_peering = get_json(&app, PEERING, &jar, IP).await;
    assert_eq!(restored_peering["total"], 3);
    let restored = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(restored["totals"]["prefixes_v4"], 3);
    assert_eq!(by_source(&restored, "RIPE_RIS")["asns"], 0);
    assert_eq!(by_source(&restored, "RIPE_RIS")["data_available"], false);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_routeviews_hides_all_routing_data_and_sets_gated(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    // PEERINGDB stays approved+enabled but is not a routing source, so the
    // routing analytics gate must flip true with only ROUTEVIEWS disabled.
    set_source_gate(&state.db, "ROUTEVIEWS", false, "approved").await;

    let asns = get_json(&app, ASNS, &jar, IP).await;
    assert_no_forbidden_keys(&asns);
    assert_eq!(asns["total"], 0);
    assert_eq!(asns["items"], json!([]));
    let prefixes = get_json(&app, PREFIXES, &jar, IP).await;
    assert_eq!(prefixes["total"], 0);
    assert_eq!(prefixes["items"], json!([]));
    let peering = get_json(&app, PEERING, &jar, IP).await;
    assert_eq!(peering["total"], 0);
    assert_eq!(peering["items"], json!([]));
    for uri in [ASNS, PREFIXES, PEERING] {
        let runtime = get_json(&app, &format!("{uri}?country=PL"), &jar, IP).await;
        assert_eq!(runtime["total"], 0, "{uri}");
    }

    let (status, error) = get_error(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "not_found");

    let gated = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_forbidden_keys(&gated);
    assert_eq!(gated["gated"], true);
    assert_eq!(gated["logical_notice"], LOGICAL_NOTICE);
    for field in [
        "asns",
        "prefixes_v4",
        "prefixes_v6",
        "edges",
        "peering_edges",
        "observations",
        "collectors",
    ] {
        assert_eq!(gated["totals"][field], 0, "totals.{field}");
    }
    assert_eq!(gated["by_country"], json!([]));
    assert_eq!(gated["by_relationship"], json!([]));
    assert_eq!(gated["by_source"].as_array().expect("by_source").len(), 8);
    assert_eq!(gated["freshness"].as_array().expect("freshness").len(), 8);
    assert_eq!(by_source(&gated, "ROUTEVIEWS")["asns"], 0);
    assert_eq!(by_source(&gated, "ROUTEVIEWS")["prefixes"], 0);
    assert_eq!(by_source(&gated, "ROUTEVIEWS")["edges"], 0);
    assert_eq!(by_source(&gated, "ROUTEVIEWS")["observations"], 0);
    assert_eq!(by_source(&gated, "ROUTEVIEWS")["data_available"], false);
    assert_eq!(freshness(&gated, "ROUTEVIEWS")["enabled"], false);
    assert_eq!(freshness(&gated, "ROUTEVIEWS")["data_available"], false);
    assert_eq!(freshness(&gated, "RIPE_RIS")["enabled"], false);

    set_source_gate(&state.db, "ROUTEVIEWS", true, "approved").await;
    let restored = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(restored["gated"], false);
    assert_eq!(restored["totals"]["asns"], 3);
    assert_eq!(restored["totals"]["observations"], 2);
    let restored_asns = get_json(&app, ASNS, &jar, IP).await;
    assert_eq!(asn_items(&restored_asns), vec![64500, 64501, 64502]);
    let restored_detail = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_eq!(restored_detail["ixps"].as_array().expect("ixps").len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_peeringdb_hides_ixp_presence_only(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let before = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_eq!(before["asn"]["ixp_count"], 1);
    assert_eq!(before["asn"]["city_count"], 1);
    assert_eq!(before["ixps"].as_array().expect("ixps").len(), 1);

    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    let detail = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_no_forbidden_keys(&detail);
    assert_eq!(detail["asn"]["ixp_count"], 0);
    assert_eq!(detail["asn"]["city_count"], 0);
    assert_eq!(detail["ixps"], json!([]));
    assert_eq!(detail["prefixes"].as_array().expect("prefixes").len(), 2);
    assert_eq!(detail["edges"].as_array().expect("edges").len(), 3);

    let list = get_json(&app, ASNS, &jar, IP).await;
    let alpha = list["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["asn"] == 64500)
        .expect("asn 64500");
    assert_eq!(alpha["ixp_count"], 0);
    assert_eq!(alpha["city_count"], 0);
    let analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(analytics["gated"], false);
    assert_eq!(analytics["totals"]["asns"], 3);

    set_source_gate(&state.db, "PEERINGDB", true, "approved").await;
    let restored = get_json(&app, &format!("{ASNS}/64500"), &jar, IP).await;
    assert_eq!(restored["asn"]["ixp_count"], 1);
    assert_eq!(restored["ixps"].as_array().expect("ixps").len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_queries_require_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent, set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.248",
        "network-routing-consent-admin",
        "network routing consent password",
    )
    .await;
    let ip = "198.51.100.248";
    let _fixtures = seed(&pool).await;
    set_complete_consent(&state.db, "ROUTEVIEWS").await;
    set_complete_consent(&state.db, "PEERINGDB").await;

    let asns = get_json(&app, ASNS, &jar, ip).await;
    assert_eq!(asn_items(&asns), vec![64500, 64501, 64502]);
    let prefixes = get_json(&app, PREFIXES, &jar, ip).await;
    assert_eq!(prefixes["total"], 4);
    let peering = get_json(&app, PEERING, &jar, ip).await;
    assert_eq!(peering["total"], 3);
    let detail = get_json(&app, &format!("{ASNS}/64500"), &jar, ip).await;
    assert_eq!(detail["prefixes"].as_array().expect("prefixes").len(), 2);
    assert_eq!(detail["edges"].as_array().expect("edges").len(), 3);
    assert_eq!(detail["ixps"].as_array().expect("ixps").len(), 1);
    let analytics = get_json(&app, ANALYTICS, &jar, ip).await;
    assert_eq!(analytics["gated"], false);
    assert_eq!(analytics["totals"]["asns"], 3);
    assert_eq!(analytics["totals"]["prefixes_v4"], 3);
    assert_eq!(analytics["totals"]["prefixes_v6"], 1);
    assert_eq!(analytics["totals"]["edges"], 2);
    assert_eq!(analytics["totals"]["peering_edges"], 3);
    assert_eq!(analytics["totals"]["observations"], 2);
    assert_eq!(analytics["totals"]["collectors"], 2);
    assert_eq!(by_source(&analytics, "ROUTEVIEWS")["asns"], 3);
    assert_eq!(by_source(&analytics, "ROUTEVIEWS")["data_available"], true);

    drop_consent_constraint(&state.db).await;
    for variant in 0..3 {
        set_incomplete_consent_variant(&state.db, "ROUTEVIEWS", variant).await;

        let asns = get_json(&app, ASNS, &jar, ip).await;
        assert_eq!(asns["total"], 0, "variant {variant}");
        assert_eq!(asns["items"], json!([]));
        let prefixes = get_json(&app, PREFIXES, &jar, ip).await;
        assert_eq!(prefixes["total"], 0, "variant {variant}");
        assert_eq!(prefixes["items"], json!([]));
        let peering = get_json(&app, PEERING, &jar, ip).await;
        assert_eq!(peering["total"], 0, "variant {variant}");
        assert_eq!(peering["items"], json!([]));
        for uri in [ASNS, PREFIXES, PEERING] {
            let runtime = get_json(&app, &format!("{uri}?country=PL"), &jar, ip).await;
            assert_eq!(runtime["total"], 0, "{uri} variant {variant}");
        }
        let (status, error) = get_error(&app, &format!("{ASNS}/64500"), &jar, ip).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "variant {variant}");
        assert_eq!(error["error"]["code"], "not_found");

        let analytics = get_json(&app, ANALYTICS, &jar, ip).await;
        assert_eq!(analytics["gated"], true, "variant {variant}");
        assert_eq!(analytics["totals"]["asns"], 0, "variant {variant}");
        assert_eq!(analytics["totals"]["prefixes_v4"], 0, "variant {variant}");
        assert_eq!(analytics["totals"]["prefixes_v6"], 0, "variant {variant}");
        assert_eq!(analytics["totals"]["edges"], 0, "variant {variant}");
        assert_eq!(analytics["totals"]["peering_edges"], 0, "variant {variant}");
        assert_eq!(analytics["totals"]["observations"], 0, "variant {variant}");
        assert_eq!(analytics["totals"]["collectors"], 0, "variant {variant}");
        let ripe = by_source(&analytics, "ROUTEVIEWS");
        assert_eq!(ripe["asns"], 0);
        assert_eq!(ripe["prefixes"], 0);
        assert_eq!(ripe["edges"], 0);
        assert_eq!(ripe["observations"], 0);
        assert_eq!(ripe["data_available"], false);
    }

    set_complete_consent(&state.db, "ROUTEVIEWS").await;
    set_incomplete_consent_variant(&state.db, "PEERINGDB", 0).await;
    let detail = get_json(&app, &format!("{ASNS}/64500"), &jar, ip).await;
    assert_eq!(detail["asn"]["ixp_count"], 0);
    assert_eq!(detail["asn"]["city_count"], 0);
    assert_eq!(detail["ixps"], json!([]));
    assert_eq!(detail["prefixes"].as_array().expect("prefixes").len(), 2);
    assert_eq!(detail["edges"].as_array().expect("edges").len(), 3);
    let list = get_json(&app, ASNS, &jar, ip).await;
    let alpha = list["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["asn"] == 64500)
        .expect("asn 64500");
    assert_eq!(alpha["ixp_count"], 0);
    assert_eq!(alpha["city_count"], 0);
    let analytics = get_json(&app, ANALYTICS, &jar, ip).await;
    assert_eq!(analytics["gated"], false);
    assert_eq!(analytics["totals"]["asns"], 3);
}
