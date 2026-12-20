//! Wave 7 facility energy/context source-gate tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_facility_context_gate -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_facility_context::{
    ANALYTICS, ENERGY_EMPTY_NOTICE, ENERGY_SOURCE, ENERGY_SOURCE_ALT, ENERGY_SOURCE_UNKNOWN_META,
    OSM_GRID_NOTICE, SOURCES, WRI_POWER_PLANT_NOTICE, assert_no_facility_context_forbidden,
    detail_uri, get_error, get_json, logged_in, seed, set_source_gate, source_state,
};

const IP: &str = "198.51.100.265";
const ADMIN_PASSWORD: &str = "network facility context gate password";

fn metric_row<'a>(rows: &'a [Value], metric: &str) -> &'a Value {
    rows.iter()
        .find(|row| row["metric"] == metric)
        .unwrap_or_else(|| panic!("missing metric {metric}: {rows:?}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pending_disabled_restored_and_inactive_rows_are_hidden(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-gate-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    // Hidden rows exist in storage but are excluded by source/active gates.
    for (is_context, id) in [
        (false, fixtures.hidden_eu_eed_energy),
        (false, fixtures.hidden_gem_energy),
        (false, fixtures.hidden_public_energy),
        (false, fixtures.hidden_nlr_energy),
        (true, fixtures.hidden_entsoe_context),
        (true, fixtures.hidden_nlr_context),
    ] {
        let sql = if is_context {
            "SELECT count(*) FROM network_facility_context WHERE id = $1 AND active"
        } else {
            "SELECT count(*) FROM network_facility_energy WHERE id = $1 AND active"
        };
        let stored: i64 = sqlx::query_scalar(sql)
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap_or_else(|error| panic!("stored hidden row {id}: {error}"));
        assert_eq!(stored, 1, "hidden row {id}");
    }

    // Seeded 0063 restored sources keep their exact gate states.
    for key in [
        "GLOBAL_ENERGY_MONITOR",
        "GREENCALCULUS_PUE_WUE",
        "EDF_DC_BENCHMARKS",
        "ENTSOE_TRANSPARENCY",
    ] {
        let (enabled, license_status, consent_required, _, _, _) = source_state(&pool, key).await;
        assert!(!enabled, "{key}");
        assert_eq!(license_status, "approved", "{key}");
        assert!(!consent_required, "{key}");
    }
    for key in ["NLR_ESIF_BENCHMARKS", "EU_EED_DC_REPORTING"] {
        let (enabled, license_status, consent_required, _, _, _) = source_state(&pool, key).await;
        assert!(!enabled, "{key}");
        assert_eq!(license_status, "pending", "{key}");
        assert!(!consent_required, "{key}");
    }
    let (enabled, license_status, consent_required, _, _, _) =
        source_state(&pool, "FACILITY_ENERGY_PUBLIC").await;
    assert!(!enabled);
    assert_eq!(license_status, "pending");
    assert!(consent_required);
    for key in [
        "WRI_POWER_PLANTS",
        "WRI_AQUEDUCT",
        "GLOBAL_SOLAR_ATLAS",
        "GLOBAL_WIND_ATLAS",
        "OSM",
    ] {
        let (enabled, license_status, _, _, _, _) = source_state(&pool, key).await;
        assert!(enabled, "{key}");
        assert_eq!(license_status, "approved", "{key}");
    }
    let (enabled, license_status, _, _, _, _) = source_state(&pool, ENERGY_SOURCE).await;
    assert!(enabled);
    assert_eq!(license_status, "approved");

    let pl = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_no_facility_context_forbidden(&pl);
    assert_eq!(pl["energy"].as_array().expect("energy").len(), 7);
    assert_eq!(pl["context"].as_array().expect("context").len(), 5);
    let serialized = serde_json::to_string(&pl).expect("serialize");
    for hidden in [
        "EU_EED_DC_REPORTING",
        "GLOBAL_ENERGY_MONITOR",
        "FACILITY_ENERGY_PUBLIC",
        "NLR_ESIF_BENCHMARKS",
        "ENTSOE_TRANSPARENCY",
        "1.05",
        "1.25",
        "999",
        "9.9",
    ] {
        assert!(
            !serialized.contains(hidden),
            "hidden detail value {hidden} leaked: {serialized}"
        );
    }

    let analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_facility_context_forbidden(&analytics);
    assert_eq!(analytics["available"], true);
    assert_eq!(analytics["gated"], false);
    assert_eq!(analytics["reported_facilities"], 2);
    let analytics_serialized = serde_json::to_string(&analytics).expect("serialize");
    for hidden in [
        "EU_EED_DC_REPORTING",
        "GLOBAL_ENERGY_MONITOR",
        "FACILITY_ENERGY_PUBLIC",
        "NLR_ESIF_BENCHMARKS",
        "ENTSOE_TRANSPARENCY",
        "GREENCALCULUS_PUE_WUE",
        "EDF_DC_BENCHMARKS",
    ] {
        assert!(
            !analytics_serialized.contains(hidden),
            "hidden analytics source {hidden} leaked: {analytics_serialized}"
        );
    }
    let sources = get_json(&app, SOURCES, &jar, IP).await;
    assert_no_facility_context_forbidden(&sources);
    let source_rows = sources["sources"].as_array().expect("sources");
    let source = |key: &str| {
        source_rows
            .iter()
            .find(|row| row["key"] == key)
            .unwrap_or_else(|| panic!("missing source {key}"))
    };
    assert_eq!(source(ENERGY_SOURCE)["data_available"], true);
    assert_eq!(source(ENERGY_SOURCE)["record_count"], 6);
    assert_eq!(source("WRI_POWER_PLANTS")["data_available"], true);
    assert!(
        source("WRI_POWER_PLANTS")["record_count"]
            .as_i64()
            .is_some_and(|count| count >= 1)
    );
    assert_eq!(source("WRI_AQUEDUCT")["record_count"], 3);
    assert_eq!(source("GLOBAL_SOLAR_ATLAS")["record_count"], 1);
    assert_eq!(source("GLOBAL_WIND_ATLAS")["record_count"], 1);
    for key in [
        "EU_EED_DC_REPORTING",
        "GLOBAL_ENERGY_MONITOR",
        "FACILITY_ENERGY_PUBLIC",
        "NLR_ESIF_BENCHMARKS",
        "ENTSOE_TRANSPARENCY",
    ] {
        assert_eq!(source(key)["data_available"], false, "{key}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_source_gate_pending_disabled_and_osm_context(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-facility-gate-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    // Disabling PEERINGDB hides both PEERINGDB facilities and all their rows.
    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    for id in [fixtures.facility_pl, fixtures.facility_de] {
        let (status, error) = get_error(&app, &detail_uri(id), &jar, IP).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "id={id}");
        assert_eq!(error["error"]["code"], "not_found", "id={id}");
    }
    let hidden = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_facility_context_forbidden(&hidden);
    assert_eq!(hidden["available"], false);
    assert_eq!(hidden["gated"], true);
    assert_eq!(hidden["reported_facilities"], 0);
    assert_eq!(hidden["energy_metrics"], json!([]));
    assert_eq!(hidden["context_metrics"], json!([]));
    assert_eq!(hidden["by_country"], json!([]));
    assert_eq!(hidden["by_source"], json!([]));
    assert_eq!(hidden["notices"], json!([ENERGY_EMPTY_NOTICE]));

    // Pending facility source is also hidden.
    set_source_gate(&state.db, "PEERINGDB", true, "pending").await;
    let (status, error) = get_error(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "not_found");
    set_source_gate(&state.db, "PEERINGDB", true, "approved").await;

    let restored = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(restored["energy"].as_array().expect("energy").len(), 7);
    assert_eq!(restored["context"].as_array().expect("context").len(), 5);

    // Disabling OSM hides the OSM facility and all GRID_PROXIMITY rows; the
    // OSM grid notice disappears with the rows, while the WRI notice remains.
    set_source_gate(&state.db, "OSM", false, "approved").await;
    let (status, _) = get_error(&app, &detail_uri(fixtures.facility_fr), &jar, IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let pl_no_osm = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(pl_no_osm["context"].as_array().expect("context").len(), 4);
    assert_eq!(pl_no_osm["notices"], json!([WRI_POWER_PLANT_NOTICE]));
    let analytics_no_osm = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(analytics_no_osm["available"], true);
    assert_eq!(analytics_no_osm["notices"], json!([WRI_POWER_PLANT_NOTICE]));
    let context_metrics = analytics_no_osm["context_metrics"]
        .as_array()
        .expect("context_metrics");
    assert!(
        context_metrics
            .iter()
            .all(|row| row["metric"] != "GRID_PROXIMITY")
    );
    assert!(
        analytics_no_osm["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .all(|row| row["source_key"] != "OSM")
    );
    set_source_gate(&state.db, "OSM", true, "approved").await;
    let restored_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(restored_analytics["available"], true);
    assert_eq!(
        restored_analytics["notices"],
        json!([OSM_GRID_NOTICE, WRI_POWER_PLANT_NOTICE])
    );

    // Inactive facility stays 404 even with approved source.
    let (status, _) = get_error(&app, &detail_uri(fixtures.inactive_facility), &jar, IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn energy_and_context_source_states_and_consent_are_gated(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-source-gate-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    // Pending/disabled primary energy source hides its rows while ALT/UNKNOWN
    // rows remain visible and DE energy becomes empty.
    set_source_gate(&state.db, ENERGY_SOURCE, true, "pending").await;
    let pl_pending = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    let pending_energy = pl_pending["energy"].as_array().expect("energy");
    assert_eq!(pending_energy.len(), 3, "{pending_energy:?}");
    assert!(
        pending_energy
            .iter()
            .all(|row| row["source_key"] != ENERGY_SOURCE)
    );
    let de_pending = get_json(&app, &detail_uri(fixtures.facility_de), &jar, IP).await;
    assert_eq!(de_pending["energy"], json!([]));
    assert_eq!(
        de_pending["notices"],
        json!([ENERGY_EMPTY_NOTICE, OSM_GRID_NOTICE])
    );
    let pending_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(pending_analytics["available"], true);
    let pue = metric_row(
        pending_analytics["energy_metrics"]
            .as_array()
            .expect("energy_metrics"),
        "PUE",
    );
    assert_eq!(pue["count"], 1);
    assert_eq!(
        pue["source_breakdown"].as_array().expect("breakdown").len(),
        1
    );
    assert_eq!(pue["source_breakdown"][0]["source_key"], ENERGY_SOURCE_ALT);
    let pending_by_source = pending_analytics["by_source"]
        .as_array()
        .expect("by_source");
    assert!(
        pending_by_source
            .iter()
            .all(|row| row["source_key"] != ENERGY_SOURCE)
    );

    set_source_gate(&state.db, ENERGY_SOURCE, false, "approved").await;
    let pl_disabled = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(pl_disabled["energy"].as_array().expect("energy").len(), 3);
    set_source_gate(&state.db, ENERGY_SOURCE, true, "approved").await;
    let restored = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(restored["energy"].as_array().expect("energy").len(), 7);

    // Consent gate: approved+consent_required needs reference+date; pending
    // with missing consent stays hidden, then approving with consent exposes.
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'pending', consent_required = true,
             consent_reference = NULL, consent_date = NULL
         WHERE key = 'FACILITY_ENERGY_PUBLIC'",
    )
    .execute(&state.db)
    .await
    .expect("pending consent source");
    let hidden_public = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    let hidden_serialized = serde_json::to_string(&hidden_public).expect("serialize");
    assert!(!hidden_serialized.contains("FACILITY_ENERGY_PUBLIC"));
    assert!(
        hidden_public["energy"]
            .as_array()
            .expect("energy")
            .iter()
            .all(|row| row["source_key"] != "FACILITY_ENERGY_PUBLIC"
                && !(row["metric"] == "PUE"
                    && row["value"]
                        .as_f64()
                        .is_some_and(|value| (value - 1.3).abs() < 1e-4)))
    );

    sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved', consent_reference = 'TEST-CONSENT-PUBLIC',
             consent_date = '2026-12-01'
         WHERE key = 'FACILITY_ENERGY_PUBLIC'",
    )
    .execute(&state.db)
    .await
    .expect("approved consent source");
    let visible_public = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert!(
        visible_public["energy"]
            .as_array()
            .expect("energy")
            .iter()
            .any(|row| row["source_key"] == "FACILITY_ENERGY_PUBLIC")
    );
    let visible_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert!(
        visible_analytics["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .any(|row| row["source_key"] == "FACILITY_ENERGY_PUBLIC")
    );

    // Restore exact seeded state for FACILITY_ENERGY_PUBLIC.
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = false, license_status = 'pending', consent_required = true,
             consent_reference = NULL, consent_date = NULL
         WHERE key = 'FACILITY_ENERGY_PUBLIC'",
    )
    .execute(&state.db)
    .await
    .expect("restore FACILITY_ENERGY_PUBLIC");
    let restored_public = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert!(
        !serde_json::to_string(&restored_public)
            .expect("serialize")
            .contains("FACILITY_ENERGY_PUBLIC")
    );

    // Restored approved+disabled sources become visible only when enabled, and
    // EU_EED_DC_REPORTING stays hidden while pending even if enabled=true.
    set_source_gate(&state.db, "GLOBAL_ENERGY_MONITOR", true, "approved").await;
    let gem_visible = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert!(
        gem_visible["energy"]
            .as_array()
            .expect("energy")
            .iter()
            .any(|row| row["source_key"] == "GLOBAL_ENERGY_MONITOR")
    );
    set_source_gate(&state.db, "GLOBAL_ENERGY_MONITOR", false, "approved").await;
    let gem_hidden = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert!(
        !serde_json::to_string(&gem_hidden)
            .expect("serialize")
            .contains("GLOBAL_ENERGY_MONITOR")
    );

    set_source_gate(&state.db, "ENTSOE_TRANSPARENCY", true, "approved").await;
    let entsoe_visible = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert!(
        entsoe_visible["context"]
            .as_array()
            .expect("context")
            .iter()
            .any(|row| row["source_key"] == "ENTSOE_TRANSPARENCY")
    );
    set_source_gate(&state.db, "ENTSOE_TRANSPARENCY", false, "approved").await;

    set_source_gate(&state.db, "EU_EED_DC_REPORTING", true, "pending").await;
    let eed_hidden = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert!(
        !serde_json::to_string(&eed_hidden)
            .expect("serialize")
            .contains("EU_EED_DC_REPORTING")
    );
    let eed_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert!(
        !serde_json::to_string(&eed_analytics)
            .expect("serialize")
            .contains("EU_EED_DC_REPORTING")
    );
    set_source_gate(&state.db, "EU_EED_DC_REPORTING", false, "pending").await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_all_energy_and_context_sources_gates_analytics_and_restores(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-all-gate-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;

    let gated_sources = [
        ENERGY_SOURCE,
        ENERGY_SOURCE_ALT,
        ENERGY_SOURCE_UNKNOWN_META,
        "OSM",
        "WRI_AQUEDUCT",
        "GLOBAL_SOLAR_ATLAS",
        "GLOBAL_WIND_ATLAS",
        "WRI_POWER_PLANTS",
    ];
    for key in gated_sources {
        set_source_gate(&state.db, key, false, "approved").await;
    }

    // Facility source remains approved+enabled, so detail still returns the
    // facility but no energy/context values or data attributions.
    let detail = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_no_facility_context_forbidden(&detail);
    assert_keys_for_gated_detail(&detail);
    assert_eq!(detail["energy"], json!([]));
    assert_eq!(detail["context"], json!([]));
    assert_eq!(detail["notices"], json!([ENERGY_EMPTY_NOTICE]));
    let detail_attrs = detail["attributions"].as_array().expect("attributions");
    assert_eq!(detail_attrs.len(), 1);
    assert_eq!(detail_attrs[0]["source_key"], "PEERINGDB");

    let gated = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_facility_context_forbidden(&gated);
    assert_eq!(gated["available"], false);
    assert_eq!(gated["gated"], true);
    assert_eq!(gated["reported_facilities"], 0);
    assert_eq!(gated["energy_metrics"], json!([]));
    assert_eq!(gated["context_metrics"], json!([]));
    assert_eq!(gated["by_country"], json!([]));
    assert_eq!(gated["by_source"], json!([]));
    assert_eq!(gated["notices"], json!([ENERGY_EMPTY_NOTICE]));

    // Re-enabling only OSM makes grid proximity (and its notice) visible
    // while energy still reports no data.
    set_source_gate(&state.db, "OSM", true, "approved").await;
    let osm_detail = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(osm_detail["energy"], json!([]));
    assert_eq!(osm_detail["context"].as_array().expect("context").len(), 1);
    assert_eq!(
        osm_detail["notices"],
        json!([ENERGY_EMPTY_NOTICE, OSM_GRID_NOTICE])
    );
    let osm_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(osm_analytics["available"], true);
    assert_eq!(osm_analytics["gated"], false);
    assert_eq!(osm_analytics["reported_facilities"], 2);
    assert_eq!(osm_analytics["energy_metrics"], json!([]));
    assert_eq!(
        osm_analytics["context_metrics"]
            .as_array()
            .expect("context_metrics")
            .len(),
        1
    );
    assert_eq!(
        osm_analytics["context_metrics"][0]["metric"],
        "GRID_PROXIMITY"
    );
    assert_eq!(
        osm_analytics["notices"],
        json!([ENERGY_EMPTY_NOTICE, OSM_GRID_NOTICE])
    );

    // Restoring all sources restores full availability and data.
    for key in gated_sources {
        set_source_gate(&state.db, key, true, "approved").await;
    }
    let restored_detail = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(
        restored_detail["energy"].as_array().expect("energy").len(),
        7
    );
    assert_eq!(
        restored_detail["context"]
            .as_array()
            .expect("context")
            .len(),
        5
    );
    let restored = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(restored["available"], true);
    assert_eq!(restored["gated"], false);
    assert_eq!(restored["reported_facilities"], 2);
    assert_eq!(
        restored["notices"],
        json!([OSM_GRID_NOTICE, WRI_POWER_PLANT_NOTICE])
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_source_consent_required_hides_detail_and_analytics(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-facility-context-facility-consent-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    common::network_consent::drop_consent_constraint(&pool).await;
    let missing_reference = None;
    let blank_reference = Some("   ");
    for (reference, date) in [
        (missing_reference, Some("2026-12-18")),
        (blank_reference, Some("2026-12-18")),
        (Some("TEST-FACILITY-CONSENT"), None),
    ] {
        sqlx::query(
            "UPDATE source_catalog
             SET enabled = true, license_status = 'approved', consent_required = true,
                 consent_reference = $1, consent_date = $2::date
             WHERE key = 'PEERINGDB'",
        )
        .bind(reference)
        .bind(date)
        .execute(&state.db)
        .await
        .expect("set incomplete facility-source consent");
        for id in [fixtures.facility_pl, fixtures.facility_de] {
            let (status, error) = get_error(&app, &detail_uri(id), &jar, IP).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "id={id}");
            assert_eq!(error["error"]["code"], "not_found", "id={id}");
        }
        let analytics = get_json(&app, ANALYTICS, &jar, IP).await;
        assert_no_facility_context_forbidden(&analytics);
        assert_eq!(analytics["available"], false);
        assert_eq!(analytics["gated"], true);
        assert_eq!(analytics["reported_facilities"], 0);
    }

    common::network_consent::set_complete_consent(&state.db, "PEERINGDB").await;
    let detail = get_json(&app, &detail_uri(fixtures.facility_pl), &jar, IP).await;
    assert_eq!(
        detail["energy"].as_array().expect("energy").len(),
        7,
        "complete facility-source consent restores detail"
    );
    let analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(analytics["available"], true);
    assert_eq!(analytics["reported_facilities"], 2);
}

fn assert_keys_for_gated_detail(detail: &Value) {
    let mut keys: Vec<&str> = detail
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["attributions", "context", "energy", "facility", "notices"]
    );
}
