//! Wave 7 network bandwidth source-gate tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_bandwidth_gate -- --ignored`

mod common;

use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_bandwidth::{
    BANDWIDTH, SOURCES, assert_no_forbidden_keys, get_json, logged_in, seed,
};
use common::network_routes::set_source_gate;

const IP: &str = "198.51.100.241";
const ADMIN_USERNAME: &str = "network-bandwidth-gate-admin";
const ADMIN_PASSWORD: &str = "network bandwidth gate password";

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

fn assert_zero_declared(body: &Value) {
    let declared = &body["declared_ixp"];
    assert_eq!(declared["total_declared_speed_mbps"], 0);
    assert_eq!(declared["total_operational_speed_mbps"], 0);
    assert_eq!(declared["total_declared_port_count"], 0);
    assert_eq!(declared["total_operational_port_count"], 0);
    assert_eq!(declared["ixp_count"], 0);
    assert_eq!(declared["top_ixps"], json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pending_and_inactive_rows_are_hidden_in_every_section(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let body = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["gated"], false);
    assert_eq!(
        body["declared_ixp"]["total_declared_speed_mbps"], 140_000,
        "inactive and TEST_PENDING members are not summed"
    );
    assert_eq!(
        by_source(&body, "PEERINGDB")["records"],
        1,
        "only active gated PeeringDB member counts"
    );
    assert_eq!(
        by_source(&body, "WORLD_BANK_BANDWIDTH")["records"],
        6,
        "pending TEST_PENDING and inactive World Bank rows hidden"
    );
    assert_eq!(by_source(&body, "MLAB_NDT")["records"], 2);
    assert_eq!(by_source(&body, "OOKLA_OPEN")["records"], 2);
    assert_eq!(by_source(&body, "ITU_DATAHUB_BANDWIDTH")["records"], 4);
    let source_keys: Vec<&str> = body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .map(|row| row["source_key"].as_str().expect("key"))
        .collect();
    assert!(!source_keys.contains(&"TEST_PENDING"));
    assert!(!source_keys.contains(&"OPEN_FIBRE_DATA"));
    assert_eq!(body["country_bandwidth"].as_array().expect("bw").len(), 4);
    assert!(
        body["country_bandwidth"]
            .as_array()
            .expect("bw")
            .iter()
            .all(|row| row["year"] == 2024)
    );
    assert_eq!(body["measured"].as_array().expect("measured").len(), 4);
    assert!(
        body["measured"]
            .as_array()
            .expect("measured")
            .iter()
            .all(|row| row["sample_count"] != 500 && row["operator_name"] != "Inactive")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_one_source_zeroes_only_its_section_and_restores_on_enable(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    let no_ixp = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_no_forbidden_keys(&no_ixp);
    assert_eq!(no_ixp["gated"], false);
    assert_eq!(no_ixp["declared_ixp_available"], false);
    assert_eq!(no_ixp["country_bandwidth_available"], true);
    assert_eq!(no_ixp["measured_available"], true);
    assert_zero_declared(&no_ixp);
    assert_eq!(no_ixp["country_bandwidth"].as_array().expect("bw").len(), 4);
    assert_eq!(no_ixp["measured"].as_array().expect("measured").len(), 4);
    assert_eq!(by_source(&no_ixp, "PEERINGDB")["records"], 0);
    assert_eq!(by_source(&no_ixp, "PEERINGDB")["data_available"], false);
    assert_eq!(freshness(&no_ixp, "PEERINGDB")["enabled"], false);
    assert_eq!(freshness(&no_ixp, "PEERINGDB")["data_available"], false);

    let peeringdb_only = get_json(&app, &format!("{BANDWIDTH}?source=PEERINGDB"), &jar, IP).await;
    assert_eq!(peeringdb_only["gated"], true);
    assert_eq!(peeringdb_only["declared_ixp_available"], false);
    assert_eq!(peeringdb_only["country_bandwidth_available"], false);
    assert_eq!(peeringdb_only["measured_available"], false);
    assert_zero_declared(&peeringdb_only);
    assert_eq!(peeringdb_only["country_bandwidth"], json!([]));
    assert_eq!(peeringdb_only["measured"], json!([]));
    assert_eq!(by_source(&peeringdb_only, "PEERINGDB")["records"], 0);
    assert_eq!(
        by_source(&peeringdb_only, "PEERINGDB")["data_available"],
        false
    );
    assert_eq!(
        peeringdb_only["freshness"]
            .as_array()
            .expect("freshness")
            .len(),
        1
    );

    set_source_gate(&state.db, "PEERINGDB", true, "approved").await;
    set_source_gate(&state.db, "WORLD_BANK_BANDWIDTH", false, "approved").await;
    set_source_gate(&state.db, "ITU_DATAHUB_BANDWIDTH", false, "approved").await;
    let no_bw = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_eq!(no_bw["gated"], false);
    assert_eq!(no_bw["declared_ixp_available"], true);
    assert_eq!(no_bw["country_bandwidth_available"], false);
    assert_eq!(no_bw["measured_available"], true);
    assert_eq!(no_bw["declared_ixp"]["total_declared_speed_mbps"], 140_000);
    assert_eq!(no_bw["country_bandwidth"], json!([]));
    assert_eq!(no_bw["measured"].as_array().expect("measured").len(), 4);
    assert_eq!(by_source(&no_bw, "WORLD_BANK_BANDWIDTH")["records"], 0);
    assert_eq!(
        by_source(&no_bw, "WORLD_BANK_BANDWIDTH")["data_available"],
        false
    );
    assert_eq!(
        by_source(&no_bw, "ITU_DATAHUB_BANDWIDTH")["data_available"],
        false
    );
    assert_eq!(freshness(&no_bw, "WORLD_BANK_BANDWIDTH")["record_count"], 6);
    assert_eq!(
        freshness(&no_bw, "ITU_DATAHUB_BANDWIDTH")["record_count"],
        4
    );

    set_source_gate(&state.db, "WORLD_BANK_BANDWIDTH", true, "approved").await;
    set_source_gate(&state.db, "ITU_DATAHUB_BANDWIDTH", true, "approved").await;
    set_source_gate(&state.db, "MLAB_NDT", false, "approved").await;
    let no_mlab = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_eq!(no_mlab["gated"], false);
    assert_eq!(no_mlab["measured_available"], true, "Ookla still approved");
    assert_eq!(no_mlab["measured"].as_array().expect("measured").len(), 2);
    assert!(
        no_mlab["measured"]
            .as_array()
            .expect("measured")
            .iter()
            .all(|row| row["source_key"] == "OOKLA_OPEN")
    );
    assert_eq!(by_source(&no_mlab, "MLAB_NDT")["records"], 0);
    assert_eq!(by_source(&no_mlab, "MLAB_NDT")["data_available"], false);
    assert_eq!(by_source(&no_mlab, "OOKLA_OPEN")["records"], 2);
    assert_eq!(by_source(&no_mlab, "OOKLA_OPEN")["data_available"], true);

    let mlab_only = get_json(&app, &format!("{BANDWIDTH}?source=MLAB_NDT"), &jar, IP).await;
    assert_eq!(mlab_only["gated"], true);
    assert_eq!(mlab_only["measured_available"], false);
    assert_eq!(mlab_only["measured"], json!([]));

    set_source_gate(&state.db, "MLAB_NDT", true, "approved").await;
    set_source_gate(&state.db, "OOKLA_OPEN", false, "pending").await;
    let no_ookla = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_eq!(no_ookla["measured_available"], true, "M-Lab still approved");
    let no_ookla_measured = no_ookla["measured"].as_array().expect("measured");
    assert_eq!(no_ookla_measured.len(), 2);
    assert!(
        no_ookla_measured
            .iter()
            .all(|row| row["source_key"] == "MLAB_NDT")
    );
    assert_eq!(by_source(&no_ookla, "OOKLA_OPEN")["records"], 0);
    assert_eq!(by_source(&no_ookla, "OOKLA_OPEN")["data_available"], false);
    assert_eq!(
        freshness(&no_ookla, "OOKLA_OPEN")["license_status"],
        "pending"
    );

    let sources = get_json(&app, SOURCES, &jar, IP).await;
    let ookla = source(&sources, "OOKLA_OPEN");
    assert_eq!(ookla["data_available"], false);
    assert_eq!(
        ookla["record_count"], 2,
        "stored active rows remain counted"
    );

    set_source_gate(&state.db, "OOKLA_OPEN", true, "approved").await;
    let restored = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_eq!(restored["gated"], false);
    assert_eq!(restored["declared_ixp_available"], true);
    assert_eq!(restored["country_bandwidth_available"], true);
    assert_eq!(restored["measured_available"], true);
    assert_eq!(restored["measured"].as_array().expect("measured").len(), 4);
    assert_eq!(
        restored["country_bandwidth"].as_array().expect("bw").len(),
        4
    );
    assert_eq!(
        restored["declared_ixp"]["total_declared_speed_mbps"],
        140_000
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gated_true_when_all_bandwidth_sources_disabled(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    for key in [
        "PEERINGDB",
        "WORLD_BANK_BANDWIDTH",
        "ITU_DATAHUB_BANDWIDTH",
        "MLAB_NDT",
        "OOKLA_OPEN",
    ] {
        set_source_gate(&state.db, key, false, "approved").await;
    }

    let gated = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_no_forbidden_keys(&gated);
    assert_eq!(gated["gated"], true);
    assert_eq!(gated["declared_ixp_available"], false);
    assert_eq!(gated["country_bandwidth_available"], false);
    assert_eq!(gated["measured_available"], false);
    assert_zero_declared(&gated);
    assert_eq!(gated["country_bandwidth"], json!([]));
    assert_eq!(gated["measured"], json!([]));
    for key in [
        "PEERINGDB",
        "WORLD_BANK_BANDWIDTH",
        "ITU_DATAHUB_BANDWIDTH",
        "MLAB_NDT",
        "OOKLA_OPEN",
    ] {
        assert_eq!(by_source(&gated, key)["records"], 0, "{key}");
        assert_eq!(by_source(&gated, key)["data_available"], false, "{key}");
        assert_eq!(freshness(&gated, key)["enabled"], false, "{key}");
        assert_eq!(freshness(&gated, key)["data_available"], false, "{key}");
    }
    assert_eq!(gated["freshness"].as_array().expect("freshness").len(), 5);

    // A source selected explicitly while disabled stays gated with only that
    // source in by_source/freshness.
    let selected = get_json(&app, &format!("{BANDWIDTH}?source=OOKLA_OPEN"), &jar, IP).await;
    assert_eq!(selected["gated"], true);
    assert_eq!(selected["measured_available"], false);
    assert_eq!(selected["measured"], json!([]));
    assert_eq!(
        selected["by_source"].as_array().expect("by_source").len(),
        1
    );
    assert_eq!(by_source(&selected, "OOKLA_OPEN")["records"], 0);
    assert_eq!(
        selected["freshness"].as_array().expect("freshness").len(),
        1
    );

    // Pending source rows stay hidden even when only a subset of approved
    // sources is re-enabled.
    set_source_gate(&state.db, "MLAB_NDT", true, "pending").await;
    let still_gated = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_eq!(still_gated["gated"], true);
    assert_eq!(still_gated["measured"], json!([]));

    set_source_gate(&state.db, "MLAB_NDT", true, "approved").await;
    let ungated = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_eq!(ungated["gated"], false);
    assert_eq!(ungated["measured_available"], true);
    assert_eq!(ungated["measured"].as_array().expect("measured").len(), 2);
    assert_eq!(ungated["measured"][0]["source_key"], "MLAB_NDT");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bandwidth_sections_require_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent_keys, set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.247",
        "network-bandwidth-consent-admin",
        "network bandwidth consent password",
    )
    .await;
    let ip = "198.51.100.247";
    let _fixtures = seed(&pool).await;
    let keys = [
        "PEERINGDB",
        "WORLD_BANK_BANDWIDTH",
        "ITU_DATAHUB_BANDWIDTH",
        "MLAB_NDT",
        "OOKLA_OPEN",
    ];
    set_complete_consent_keys(&state.db, &keys).await;

    let body = get_json(&app, BANDWIDTH, &jar, ip).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["gated"], false);
    assert_eq!(body["declared_ixp_available"], true);
    assert_eq!(body["country_bandwidth_available"], true);
    assert_eq!(body["measured_available"], true);
    assert_eq!(body["declared_ixp"]["total_declared_speed_mbps"], 140_000);
    assert_eq!(body["country_bandwidth"].as_array().expect("bw").len(), 4);
    assert_eq!(body["measured"].as_array().expect("measured").len(), 4);
    for key in keys {
        assert!(
            by_source(&body, key)["records"].as_i64().unwrap_or(0) > 0,
            "{key}"
        );
        assert_eq!(by_source(&body, key)["data_available"], true, "{key}");
    }

    drop_consent_constraint(&state.db).await;
    for variant in 0..3 {
        for key in keys {
            set_incomplete_consent_variant(&state.db, key, variant).await;
        }
        let body = get_json(&app, BANDWIDTH, &jar, ip).await;
        assert_no_forbidden_keys(&body);
        assert_eq!(body["gated"], true, "variant {variant}");
        assert_eq!(body["declared_ixp_available"], false, "variant {variant}");
        assert_eq!(
            body["country_bandwidth_available"], false,
            "variant {variant}"
        );
        assert_eq!(body["measured_available"], false, "variant {variant}");
        assert_zero_declared(&body);
        assert_eq!(body["country_bandwidth"], json!([]));
        assert_eq!(body["measured"], json!([]));
        for key in keys {
            assert_eq!(
                by_source(&body, key)["records"],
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
