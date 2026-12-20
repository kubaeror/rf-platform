//! Wave 7 outage, network metric and IXP traffic source-gate tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_outages_gate -- --ignored`

mod common;

use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_outages::{
    ANALYTICS, CLOUDFLARE_RADAR_SAMPLE_NOTICE, IXP_TRAFFIC, IXP_TRAFFIC_PENDING_NOTICE,
    OONI_ANOMALY_NOTICE, OUTAGES, PCH_TRAFFIC_UNIT_NOTICE, RANGE, assert_no_outage_forbidden,
    get_json, insert_extra_ixp_sample, insert_temp_consent_traffic_source,
    insert_temp_traffic_source, logged_in, seed, set_source_gate,
};

const IP: &str = "198.51.100.261";
const ADMIN_PASSWORD: &str = "network outages gate password";

const ANALYTICS_SOURCE_KEYS: [&str; 6] = [
    "CLOUDFLARE_RADAR",
    "OONI",
    "PCH_IXP_DIRECTORY",
    "IODA",
    "IXP_TRAFFIC_OPTIONAL",
    "ISOC_PULSE",
];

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

fn external_ids(body: &Value) -> Vec<&str> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["external_id"].as_str().expect("external_id"))
        .collect()
}

fn assert_zero_source(row: &Value) {
    assert_eq!(row["outages"], 0, "{row}");
    assert_eq!(row["metrics"], 0, "{row}");
    assert_eq!(row["ixp_samples"], 0, "{row}");
    assert_eq!(row["data_available"], false, "{row}");
}

fn assert_zero_analytics(body: &Value) {
    assert_eq!(body["gated"], true);
    assert_eq!(body["outages_available"], false);
    assert_eq!(body["metrics_available"], false);
    assert_eq!(body["ixp_traffic_available"], false);
    assert_eq!(
        body["totals"],
        json!({"outages": 0, "countries": 0, "asns": 0, "metric_points": 0})
    );
    assert_eq!(body["by_country"], json!([]));
    assert_eq!(body["by_metric"], json!([]));
    assert_eq!(body["outages"], json!([]));
    assert_eq!(body["ixp_samples"], json!([]));
    let source_keys: Vec<&str> = body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .map(|row| row["source_key"].as_str().expect("source_key"))
        .collect();
    assert_eq!(source_keys, ANALYTICS_SOURCE_KEYS);
    for row in body["by_source"].as_array().expect("by_source") {
        assert_zero_source(row);
    }
    let freshness_keys: Vec<&str> = body["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .map(|row| row["key"].as_str().expect("key"))
        .collect();
    assert_eq!(freshness_keys, ANALYTICS_SOURCE_KEYS);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pending_sources_and_inactive_rows_are_hidden(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-outages-gate-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    // The pending and inactive rows exist in storage but are hidden by the
    // source and active-row gates.
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_outage_events WHERE id = $1")
            .bind(fixtures.ioda_outage_id)
            .fetch_one(&pool)
            .await
            .expect("stored IODA outage");
    assert_eq!(stored, 1);

    let outages = get_json(&app, &format!("{OUTAGES}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&outages);
    assert_eq!(outages["total"], 2);
    assert_eq!(
        external_ids(&outages),
        vec!["cf:outage:pl", "cf:outage:asn"]
    );

    let analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&analytics);
    assert_eq!(analytics["gated"], false);
    assert_eq!(
        analytics["totals"],
        json!({"outages": 2, "countries": 2, "asns": 1, "metric_points": 6})
    );
    assert!(
        analytics["outages"]
            .as_array()
            .expect("outages")
            .iter()
            .all(|row| row["source_key"] == "CLOUDFLARE_RADAR")
    );
    assert_eq!(
        analytics["by_metric"]
            .as_array()
            .expect("by_metric")
            .iter()
            .find(|row| row["metric"] == "ANOMALY_INDEX")
            .expect("ANOMALY_INDEX")["points"],
        2,
        "pending TEST_PENDING metric hidden"
    );
    assert_eq!(
        analytics["ixp_samples"].as_array().expect("samples").len(),
        3
    );
    assert!(
        analytics["ixp_samples"]
            .as_array()
            .expect("samples")
            .iter()
            .all(|row| row["source_key"] == "PCH_IXP_DIRECTORY")
    );
    for key in ["IODA", "IXP_TRAFFIC_OPTIONAL", "ISOC_PULSE"] {
        assert_zero_source(by_source(&analytics, key));
    }

    let ixp = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&ixp);
    assert_eq!(ixp["available"], true);
    assert_eq!(ixp["samples"].as_array().expect("samples").len(), 3);
    assert!(
        ixp["samples"]
            .as_array()
            .expect("samples")
            .iter()
            .all(|row| row["source_key"] == "PCH_IXP_DIRECTORY")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ioda_rows_require_approved_enabled_and_written_consent(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, "network-ioda-gate-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let before = get_json(&app, &format!("{OUTAGES}?{RANGE}"), &jar, IP).await;
    assert_eq!(before["total"], 2);

    // Approved+enabled with written consent exposes the IODA outage.
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved',
             consent_required = true,
             consent_reference = 'TEST-IODA-CONSENT',
             consent_date = '2026-12-01'
         WHERE key = 'IODA'",
    )
    .execute(&pool)
    .await
    .expect("enable IODA with consent");

    let enabled = get_json(&app, &format!("{OUTAGES}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&enabled);
    assert_eq!(enabled["total"], 3);
    assert_eq!(
        external_ids(&enabled),
        vec!["cf:outage:pl", "cf:outage:asn", "ioda:outage:pl"]
    );
    let ioda_item = &enabled["items"][2];
    assert_eq!(ioda_item["id"], fixtures.ioda_outage_id);
    assert_eq!(ioda_item["source_key"], "IODA");
    assert_eq!(ioda_item["severity"], "HIGH");

    let analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&analytics);
    assert_eq!(analytics["outages_available"], true);
    assert_eq!(
        analytics["totals"],
        json!({"outages": 3, "countries": 2, "asns": 1, "metric_points": 6})
    );
    assert_eq!(
        analytics["by_country"],
        json!([
            {
                "country_code": "PL",
                "country_name_pl": "Polska",
                "outages": 2,
                "asns": 0,
                "metric_points": 5
            },
            {
                "country_code": "DE",
                "country_name_pl": "Niemcy",
                "outages": 1,
                "asns": 1,
                "metric_points": 1
            }
        ])
    );
    assert_eq!(by_source(&analytics, "IODA")["outages"], 1);
    assert_eq!(by_source(&analytics, "IODA")["data_available"], true);
    assert_eq!(freshness(&analytics, "IODA")["enabled"], true);
    assert_eq!(freshness(&analytics, "IODA")["license_status"], "approved");

    // IODA is consent-gated even if someone flips consent_required=false
    // without retaining written-consent evidence.
    sqlx::query(
        "UPDATE source_catalog
         SET consent_required = false, consent_reference = NULL, consent_date = NULL
         WHERE key = 'IODA'",
    )
    .execute(&pool)
    .await
    .expect("clear IODA consent");
    let no_consent = get_json(&app, &format!("{OUTAGES}?{RANGE}"), &jar, IP).await;
    assert_eq!(no_consent["total"], 2);
    assert_eq!(
        external_ids(&no_consent),
        vec!["cf:outage:pl", "cf:outage:asn"]
    );
    let no_consent_analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_eq!(by_source(&no_consent_analytics, "IODA")["outages"], 0);
    assert_eq!(
        by_source(&no_consent_analytics, "IODA")["data_available"],
        false
    );

    // Pending/disabled hides it again.
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = false, license_status = 'pending',
             consent_required = true,
             consent_reference = 'TEST-IODA-CONSENT',
             consent_date = '2026-12-01'
         WHERE key = 'IODA'",
    )
    .execute(&pool)
    .await
    .expect("restore pending IODA");
    let restored = get_json(&app, &format!("{OUTAGES}?{RANGE}"), &jar, IP).await;
    assert_eq!(restored["total"], 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_sources_hides_rows_zeroes_flags_and_restores_on_enable(pool: PgPool) {
    let (state, app, jar) =
        logged_in(&pool, IP, "network-outages-disable-admin", ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    set_source_gate(&state.db, "OONI", false, "approved").await;
    let no_ooni = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&no_ooni);
    assert_eq!(
        no_ooni["metrics_available"], true,
        "Cloudflare still approved"
    );
    assert_eq!(no_ooni["outages_available"], true);
    assert_eq!(no_ooni["ixp_traffic_available"], true);
    let metrics = no_ooni["by_metric"].as_array().expect("by_metric");
    assert_eq!(metrics.len(), 2);
    assert!(
        metrics.iter().all(|row| row["metric"] != "ANOMALY_INDEX"),
        "disabled OONI metrics hidden: {no_ooni}"
    );
    assert_eq!(by_source(&no_ooni, "OONI")["metrics"], 0);
    assert_eq!(by_source(&no_ooni, "OONI")["data_available"], false);
    assert_eq!(freshness(&no_ooni, "OONI")["enabled"], false);
    assert_eq!(freshness(&no_ooni, "OONI")["record_count"], 2);
    assert_eq!(no_ooni["totals"]["metric_points"], 4);
    assert_eq!(
        freshness(&no_ooni, "CLOUDFLARE_RADAR")["data_available"],
        true
    );

    set_source_gate(&state.db, "OONI", true, "approved").await;
    set_source_gate(&state.db, "CLOUDFLARE_RADAR", false, "approved").await;
    let no_cloudflare = get_json(&app, &format!("{OUTAGES}?{RANGE}"), &jar, IP).await;
    assert_eq!(no_cloudflare["total"], 0);
    assert_eq!(no_cloudflare["items"], json!([]));
    let cf_analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&cf_analytics);
    assert_eq!(cf_analytics["gated"], false);
    assert_eq!(cf_analytics["outages_available"], false);
    assert_eq!(
        cf_analytics["metrics_available"], true,
        "OONI still approved"
    );
    assert_eq!(cf_analytics["ixp_traffic_available"], true);
    assert_eq!(
        cf_analytics["totals"],
        json!({"outages": 0, "countries": 0, "asns": 0, "metric_points": 2})
    );
    assert_eq!(cf_analytics["outages"], json!([]));
    assert_eq!(
        cf_analytics["by_country"],
        json!([{
            "country_code": "PL",
            "country_name_pl": "Polska",
            "outages": 0,
            "asns": 0,
            "metric_points": 2
        }])
    );
    assert_eq!(
        cf_analytics["by_metric"]
            .as_array()
            .expect("by_metric")
            .len(),
        1
    );
    assert_eq!(cf_analytics["by_metric"][0]["metric"], "ANOMALY_INDEX");
    assert_eq!(by_source(&cf_analytics, "CLOUDFLARE_RADAR")["outages"], 0);
    assert_eq!(by_source(&cf_analytics, "CLOUDFLARE_RADAR")["metrics"], 0);
    assert_eq!(
        by_source(&cf_analytics, "CLOUDFLARE_RADAR")["data_available"],
        false
    );
    assert_eq!(
        freshness(&cf_analytics, "CLOUDFLARE_RADAR")["enabled"],
        false
    );
    assert_eq!(
        freshness(&cf_analytics, "CLOUDFLARE_RADAR")["record_count"],
        8
    );

    set_source_gate(&state.db, "CLOUDFLARE_RADAR", true, "approved").await;
    set_source_gate(&state.db, "PCH_IXP_DIRECTORY", false, "approved").await;
    let no_pch_ixp = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&no_pch_ixp);
    assert_eq!(no_pch_ixp["available"], false);
    assert_eq!(no_pch_ixp["gated"], true);
    assert_eq!(no_pch_ixp["samples"], json!([]));
    let notice = no_pch_ixp["notice"].as_str().expect("notice");
    assert!(notice.contains(PCH_TRAFFIC_UNIT_NOTICE));
    assert!(notice.contains(IXP_TRAFFIC_PENDING_NOTICE));

    let no_pch_analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&no_pch_analytics);
    assert_eq!(no_pch_analytics["gated"], false);
    assert_eq!(no_pch_analytics["ixp_traffic_available"], false);
    assert_eq!(no_pch_analytics["outages_available"], true);
    assert_eq!(no_pch_analytics["metrics_available"], true);
    assert_eq!(no_pch_analytics["ixp_samples"], json!([]));
    assert_eq!(no_pch_analytics["totals"]["outages"], 2);
    assert_eq!(no_pch_analytics["totals"]["metric_points"], 6);
    assert_eq!(
        by_source(&no_pch_analytics, "PCH_IXP_DIRECTORY")["ixp_samples"],
        0
    );
    assert_eq!(
        by_source(&no_pch_analytics, "PCH_IXP_DIRECTORY")["data_available"],
        false
    );
    assert_eq!(
        freshness(&no_pch_analytics, "PCH_IXP_DIRECTORY")["record_count"],
        6
    );

    set_source_gate(&state.db, "PCH_IXP_DIRECTORY", true, "approved").await;
    let restored = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_eq!(restored["available"], true);
    assert_eq!(restored["samples"].as_array().expect("samples").len(), 3);
    let restored_analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_eq!(restored_analytics["ixp_traffic_available"], true);
    assert_eq!(
        restored_analytics["ixp_samples"]
            .as_array()
            .expect("samples")
            .len(),
        3
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn all_outage_metric_and_traffic_sources_disabled_sets_gated_true(pool: PgPool) {
    let (state, app, jar) =
        logged_in(&pool, IP, "network-outages-allgated-admin", ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    for key in ["CLOUDFLARE_RADAR", "OONI", "PCH_IXP_DIRECTORY"] {
        set_source_gate(&state.db, key, false, "approved").await;
    }

    let outages = get_json(&app, &format!("{OUTAGES}?{RANGE}"), &jar, IP).await;
    assert_eq!(outages["total"], 0);
    assert_eq!(outages["items"], json!([]));

    let analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&analytics);
    assert_zero_analytics(&analytics);
    assert_eq!(
        analytics["notices"],
        json!([
            CLOUDFLARE_RADAR_SAMPLE_NOTICE,
            OONI_ANOMALY_NOTICE,
            PCH_TRAFFIC_UNIT_NOTICE,
            IXP_TRAFFIC_PENDING_NOTICE
        ])
    );
    assert_eq!(freshness(&analytics, "CLOUDFLARE_RADAR")["record_count"], 8);
    assert_eq!(
        freshness(&analytics, "CLOUDFLARE_RADAR")["data_available"],
        false
    );
    assert_eq!(
        freshness(&analytics, "PCH_IXP_DIRECTORY")["record_count"],
        6
    );
    assert_eq!(
        freshness(&analytics, "PCH_IXP_DIRECTORY")["data_available"],
        false
    );

    let ixp = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&ixp);
    assert_eq!(ixp["available"], false);
    assert_eq!(ixp["gated"], true);
    assert_eq!(ixp["samples"], json!([]));
    let notice = ixp["notice"].as_str().expect("notice");
    assert!(notice.contains(PCH_TRAFFIC_UNIT_NOTICE));
    assert!(notice.contains(IXP_TRAFFIC_PENDING_NOTICE));

    for key in ["CLOUDFLARE_RADAR", "OONI", "PCH_IXP_DIRECTORY"] {
        set_source_gate(&state.db, key, true, "approved").await;
    }
    let restored = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_eq!(restored["gated"], false);
    assert_eq!(restored["outages_available"], true);
    assert_eq!(restored["metrics_available"], true);
    assert_eq!(restored["ixp_traffic_available"], true);
    assert_eq!(
        restored["totals"],
        json!({"outages": 2, "countries": 2, "asns": 1, "metric_points": 6})
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn temp_approved_consent_traffic_source_is_visible_and_pending_ixp_optional_excluded(
    pool: PgPool,
) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-outages-temp-consent-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    insert_temp_consent_traffic_source(&pool, &fixtures).await;

    let ixp = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&ixp);
    assert_eq!(ixp["available"], true);
    let samples = ixp["samples"].as_array().expect("samples");
    assert_eq!(samples.len(), 4);
    assert!(
        samples
            .iter()
            .any(|row| row["source_key"] == "TEST_IXP_TRAFFIC"
                && row["sample_kind"] == "CUSTOMER_SCOPED")
    );
    assert!(
        samples
            .iter()
            .all(|row| row["source_key"] != "IXP_TRAFFIC_OPTIONAL"),
        "pending IXP_TRAFFIC_OPTIONAL stays hidden: {ixp}"
    );
    let analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_eq!(analytics["ixp_traffic_available"], true);
    assert_eq!(
        analytics["ixp_samples"].as_array().expect("samples").len(),
        4
    );
    assert!(
        analytics["ixp_samples"]
            .as_array()
            .expect("samples")
            .iter()
            .any(|row| row["source_key"] == "TEST_IXP_TRAFFIC")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ixp_traffic_admissibility_requires_complete_consent_and_excludes_ooni_samples(
    pool: PgPool,
) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-outages-admissibility-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    set_source_gate(&state.db, "PCH_IXP_DIRECTORY", false, "approved").await;

    let baseline = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_eq!(baseline["available"], false);
    assert_eq!(baseline["gated"], true);
    assert_eq!(baseline["samples"], json!([]));

    // OONI is approved+enabled, but a generic IXP traffic row under OONI must
    // not satisfy either availability or the sample query.
    insert_extra_ixp_sample(
        &pool,
        &fixtures,
        "OONI",
        "TRAFFIC_GBPS_AVG",
        "2026-12-03",
        "2026-12-04",
        777.0,
        "PUBLIC_STATS",
    )
    .await;
    let ooni_only = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_eq!(ooni_only["available"], false, "{ooni_only}");
    assert_eq!(ooni_only["gated"], true);
    assert_eq!(ooni_only["samples"], json!([]));
    let ooni_analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_eq!(
        ooni_analytics["gated"], false,
        "outages/metrics still available"
    );
    assert_eq!(ooni_analytics["ixp_traffic_available"], false);
    assert_eq!(ooni_analytics["ixp_samples"], json!([]));
    assert_eq!(by_source(&ooni_analytics, "OONI")["ixp_samples"], 0);

    // Temporary approved source missing all written-consent evidence.
    insert_temp_traffic_source(
        &pool,
        &fixtures,
        "TEST_IXP_INCOMPLETE",
        false,
        None,
        None,
        11.1,
        "CUSTOMER_SCOPED",
    )
    .await;
    for (label, expected_reference, expected_date) in [
        ("missing reference and date", None, None),
        ("missing date only", Some("REF-ONLY"), None),
        ("missing reference only", None, Some("2026-12-01")),
    ] {
        sqlx::query(
            "UPDATE source_catalog
             SET consent_reference = $1, consent_date = $2::date
             WHERE key = 'TEST_IXP_INCOMPLETE'",
        )
        .bind(expected_reference)
        .bind(expected_date)
        .execute(&pool)
        .await
        .expect("update incomplete consent evidence");
        let ixp = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
        assert_eq!(ixp["available"], false, "{label}: {ixp}");
        assert_eq!(ixp["gated"], true, "{label}: {ixp}");
        assert_eq!(ixp["samples"], json!([]), "{label}: {ixp}");
        let analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
        assert_eq!(
            analytics["ixp_traffic_available"], false,
            "{label}: {analytics}"
        );
        assert_eq!(analytics["ixp_samples"], json!([]), "{label}: {analytics}");
        assert!(
            analytics["by_source"]
                .as_array()
                .expect("by_source")
                .iter()
                .all(|row| row["source_key"] != "TEST_IXP_INCOMPLETE"),
            "{label}: temporary source must not enter canonical by_source: {analytics}"
        );
    }

    // Complete reference + date written-consent evidence is admissible even
    // when the temporary source leaves consent_required=false.
    sqlx::query(
        "UPDATE source_catalog
         SET consent_reference = 'COMPLETE-TEMP-REF', consent_date = '2026-12-01'::date
         WHERE key = 'TEST_IXP_INCOMPLETE'",
    )
    .execute(&pool)
    .await
    .expect("complete temporary consent evidence");
    let complete = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&complete);
    assert_eq!(complete["available"], true);
    assert_eq!(complete["gated"], false);
    let complete_samples = complete["samples"].as_array().expect("samples");
    assert_eq!(complete_samples.len(), 1, "{complete}");
    assert_eq!(complete_samples[0]["source_key"], "TEST_IXP_INCOMPLETE");
    assert_eq!(complete_samples[0]["value"], 11.1);
    assert_eq!(complete_samples[0]["sample_kind"], "CUSTOMER_SCOPED");
    assert!(
        complete_samples
            .iter()
            .all(|row| row["source_key"] != "OONI"),
        "OONI generic traffic row must remain excluded: {complete}"
    );
    let complete_analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_eq!(complete_analytics["ixp_traffic_available"], true);
    assert_eq!(
        complete_analytics["ixp_samples"]
            .as_array()
            .expect("samples")
            .len(),
        1
    );
    assert_eq!(
        complete_analytics["ixp_samples"][0]["source_key"],
        "TEST_IXP_INCOMPLETE"
    );
    assert_eq!(by_source(&complete_analytics, "OONI")["ixp_samples"], 0);

    // Restoring PCH shows PCH + admissible temporary samples only.
    set_source_gate(&state.db, "PCH_IXP_DIRECTORY", true, "approved").await;
    let restored = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_eq!(restored["available"], true);
    let restored_samples = restored["samples"].as_array().expect("samples");
    assert_eq!(restored_samples.len(), 4, "{restored}");
    assert_eq!(restored_samples[0]["source_key"], "TEST_IXP_INCOMPLETE");
    assert!(
        restored_samples
            .iter()
            .all(|row| row["source_key"] != "OONI"),
        "OONI generic traffic row must remain excluded: {restored}"
    );
    assert_eq!(
        restored_samples
            .iter()
            .filter(|row| row["source_key"] == "PCH_IXP_DIRECTORY")
            .count(),
        3
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn activating_ixp_optional_with_consent_shows_samples_and_omits_pending_notice(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        IP,
        "network-outages-ixp-active-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;

    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved',
             consent_required = true,
             consent_reference = 'TEST-IXP-AGREEMENT',
             consent_date = '2026-12-01'
         WHERE key = 'IXP_TRAFFIC_OPTIONAL'",
    )
    .execute(&state.db)
    .await
    .expect("activate IXP_TRAFFIC_OPTIONAL with consent");

    let ixp = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&ixp);
    assert_eq!(ixp["available"], true);
    let samples = ixp["samples"].as_array().expect("samples");
    assert_eq!(samples.len(), 4);
    assert!(
        samples
            .iter()
            .any(|row| row["source_key"] == "IXP_TRAFFIC_OPTIONAL" && row["value"] == 999.0)
    );
    let notice = ixp["notice"].as_str().expect("notice");
    assert!(notice.contains(PCH_TRAFFIC_UNIT_NOTICE));
    assert!(
        !notice.contains(IXP_TRAFFIC_PENDING_NOTICE),
        "pending notice omitted when IXP_TRAFFIC_OPTIONAL is active: {notice}"
    );

    let analytics = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_eq!(analytics["ixp_traffic_available"], true);
    assert_eq!(
        analytics["notices"],
        json!([
            CLOUDFLARE_RADAR_SAMPLE_NOTICE,
            OONI_ANOMALY_NOTICE,
            PCH_TRAFFIC_UNIT_NOTICE
        ])
    );
    assert_eq!(
        analytics["ixp_samples"].as_array().expect("samples").len(),
        4
    );
    assert_eq!(
        by_source(&analytics, "IXP_TRAFFIC_OPTIONAL")["ixp_samples"],
        1
    );
    assert_eq!(
        by_source(&analytics, "IXP_TRAFFIC_OPTIONAL")["data_available"],
        true
    );
    assert_eq!(
        freshness(&analytics, "IXP_TRAFFIC_OPTIONAL")["enabled"],
        true
    );
    assert_eq!(
        freshness(&analytics, "IXP_TRAFFIC_OPTIONAL")["license_status"],
        "approved"
    );
}
