//! Wave 7 country coverage source-gate tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_coverage_gate -- --ignored`

mod common;

use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_coverage::{
    ANALYTICS, COVERAGE, PACKS, SOURCES, assert_no_coverage_forbidden, get_json, logged_in, seed,
    set_source_gate,
};

const IP: &str = "198.51.100.263";
const ADMIN_PASSWORD: &str = "network coverage gate password";

const SOURCE_KEYS: [&str; 4] = [
    "ANACOM_COVERAGE",
    "ARCEP_COVERAGE",
    "OFCOM_CONNECTED_NATIONS",
    "RTR_BROADBAND_ATLAS",
];

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items")
}

fn pack_keys(body: &Value) -> Vec<&str> {
    body.as_array()
        .expect("packs array")
        .iter()
        .map(|pack| pack["source_key"].as_str().expect("pack source_key"))
        .collect()
}

fn source_row<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .find(|row| row["source_key"] == key)
        .unwrap_or_else(|| panic!("missing by_source {key}: {body}"))
}

fn assert_zero_source(row: &Value) {
    assert_eq!(row["units"], 0, "{row}");
    assert_eq!(row["stats"], 0, "{row}");
    assert_eq!(row["latest_period"], Value::Null, "{row}");
    assert_eq!(row["data_available"], false, "{row}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pending_disabled_and_inactive_rows_are_hidden_everywhere(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-coverage-gate-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    // Hidden rows exist in storage but are filtered by the source/active gates.
    let stored_pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_coverage_stats s
         JOIN network_coverage_units u ON u.id = s.unit_id
         WHERE u.id = $1 AND s.active AND u.active",
    )
    .bind(fixtures.pending_unit)
    .fetch_one(&pool)
    .await
    .expect("stored pending coverage");
    assert_eq!(stored_pending, 1);
    let stored_disabled: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_coverage_stats s
         JOIN network_coverage_units u ON u.id = s.unit_id
         WHERE u.id = $1 AND s.active AND u.active",
    )
    .bind(fixtures.disabled_unit)
    .fetch_one(&pool)
    .await
    .expect("stored disabled coverage");
    assert_eq!(stored_disabled, 1);
    let stored_inactive: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_coverage_units WHERE id = $1 AND NOT active",
    )
    .bind(fixtures.inactive_unit)
    .fetch_one(&pool)
    .await
    .expect("stored inactive unit");
    assert_eq!(stored_inactive, 1);

    let list = get_json(&app, COVERAGE, &jar, IP).await;
    assert_no_coverage_forbidden(&list);
    assert_eq!(list["total"], 14);
    for item in items(&list) {
        assert!(
            !matches!(
                item["unit_code"].as_str(),
                Some("FR-INACTIVE-1" | "PL-PENDING-1" | "IT-DISABLED-1")
            ),
            "hidden coverage row leaked: {item}"
        );
        assert!(
            matches!(
                item["source_key"].as_str(),
                Some(
                    "ANACOM_COVERAGE"
                        | "ARCEP_COVERAGE"
                        | "OFCOM_CONNECTED_NATIONS"
                        | "RTR_BROADBAND_ATLAS"
                )
            ),
            "non-pack source leaked: {item}"
        );
    }

    let packs = get_json(&app, PACKS, &jar, IP).await;
    assert_no_coverage_forbidden(&packs);
    assert_eq!(pack_keys(&packs), SOURCE_KEYS);

    let analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_coverage_forbidden(&analytics);
    assert_eq!(analytics["gated"], false);
    assert_eq!(analytics["available"], true);
    assert_eq!(
        analytics["packs"]
            .as_array()
            .expect("packs")
            .iter()
            .map(|pack| pack["source_key"].as_str().expect("key"))
            .collect::<Vec<_>>(),
        SOURCE_KEYS
    );
    assert_eq!(
        analytics["by_country"]
            .as_array()
            .expect("countries")
            .iter()
            .map(|row| row["country_code"].as_str().expect("country"))
            .collect::<Vec<_>>(),
        vec!["AT", "FR", "GB", "PT"]
    );
    for row in analytics["by_country"].as_array().expect("countries") {
        assert!(!matches!(row["country_code"].as_str(), Some("PL" | "IT")));
    }

    // Pending/disabled source filter values are rejected, never silently exposed.
    for source in ["EU_BROADBAND_COVERAGE", "IT_AGCOM_COVERAGE"] {
        let response =
            common::network_coverage::get(&app, &format!("{COVERAGE}?source={source}"), &jar, IP)
                .await;
        assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_or_pending_each_pack_hides_rows_packs_and_analytics(pool: PgPool) {
    let (state, app, jar) =
        logged_in(&pool, IP, "network-coverage-disable-admin", ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    // (source, active latest rows, country)
    for (source_key, rows, country) in [
        ("ANACOM_COVERAGE", 3, "PT"),
        ("ARCEP_COVERAGE", 5, "FR"),
        ("OFCOM_CONNECTED_NATIONS", 3, "GB"),
        ("RTR_BROADBAND_ATLAS", 3, "AT"),
    ] {
        set_source_gate(&state.db, source_key, false, "approved").await;

        let list = get_json(&app, COVERAGE, &jar, IP).await;
        assert_eq!(list["total"], 14 - rows, "{source_key}");
        assert!(
            items(&list)
                .iter()
                .all(|item| item["source_key"] != source_key),
            "{source_key}"
        );
        let filtered = get_json(&app, &format!("{COVERAGE}?source={source_key}"), &jar, IP).await;
        assert_eq!(filtered["total"], 0, "{source_key}");
        assert_eq!(filtered["items"], json!([]), "{source_key}");

        let packs = get_json(&app, PACKS, &jar, IP).await;
        let keys = pack_keys(&packs);
        assert_eq!(keys.len(), 3, "{source_key}");
        assert!(!keys.contains(&source_key), "{source_key}: {keys:?}");

        let analytics = get_json(&app, ANALYTICS, &jar, IP).await;
        assert_eq!(analytics["gated"], false, "{source_key}");
        assert_eq!(analytics["available"], true, "{source_key}");
        assert_eq!(analytics["packs"].as_array().expect("packs").len(), 3);
        assert!(
            analytics["packs"]
                .as_array()
                .expect("packs")
                .iter()
                .all(|pack| pack["source_key"] != source_key)
        );
        assert!(
            analytics["by_country"]
                .as_array()
                .expect("countries")
                .iter()
                .all(|row| row["country_code"] != country),
            "{source_key}"
        );
        assert!(
            analytics["by_technology"]
                .as_array()
                .expect("tech")
                .iter()
                .all(|row| row["source_key"] != source_key),
            "{source_key}"
        );
        assert_zero_source(source_row(&analytics, source_key));

        let sources = get_json(&app, SOURCES, &jar, IP).await;
        let source = sources["sources"]
            .as_array()
            .expect("sources")
            .iter()
            .find(|row| row["key"] == source_key)
            .expect("source row");
        assert_eq!(source["data_available"], false, "{source_key}");

        set_source_gate(&state.db, source_key, true, "approved").await;
        let restored = get_json(&app, ANALYTICS, &jar, IP).await;
        assert_eq!(
            source_row(&restored, source_key)["data_available"],
            true,
            "{source_key}"
        );
    }

    // Pending license status hides an otherwise enabled source identically.
    set_source_gate(&state.db, "OFCOM_CONNECTED_NATIONS", true, "pending").await;
    let pending_list = get_json(&app, COVERAGE, &jar, IP).await;
    assert_eq!(pending_list["total"], 11);
    assert!(
        items(&pending_list)
            .iter()
            .all(|item| item["source_key"] != "OFCOM_CONNECTED_NATIONS")
    );
    let pending_packs = get_json(&app, PACKS, &jar, IP).await;
    assert_eq!(pending_packs.as_array().expect("packs").len(), 3);
    assert!(!pack_keys(&pending_packs).contains(&"OFCOM_CONNECTED_NATIONS"));
    let pending_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(
        pending_analytics["packs"].as_array().expect("packs").len(),
        3
    );
    assert_zero_source(source_row(&pending_analytics, "OFCOM_CONNECTED_NATIONS"));
    set_source_gate(&state.db, "OFCOM_CONNECTED_NATIONS", true, "approved").await;

    // All four disabled -> everything gated/zeroed, then a single enable restores.
    for key in SOURCE_KEYS {
        set_source_gate(&state.db, key, false, "approved").await;
    }
    let empty_list = get_json(&app, COVERAGE, &jar, IP).await;
    assert_no_coverage_forbidden(&empty_list);
    assert_eq!(empty_list["total"], 0);
    assert_eq!(empty_list["items"], json!([]));
    let empty_packs = get_json(&app, PACKS, &jar, IP).await;
    assert_eq!(empty_packs, json!([]));
    let empty_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_coverage_forbidden(&empty_analytics);
    assert_eq!(empty_analytics["gated"], true);
    assert_eq!(empty_analytics["available"], false);
    assert_eq!(empty_analytics["packs"], json!([]));
    assert_eq!(empty_analytics["by_country"], json!([]));
    assert_eq!(empty_analytics["by_technology"], json!([]));
    let by_source = empty_analytics["by_source"].as_array().expect("by_source");
    assert_eq!(by_source.len(), 4);
    assert_eq!(
        by_source
            .iter()
            .map(|row| row["source_key"].as_str().expect("key"))
            .collect::<Vec<_>>(),
        SOURCE_KEYS
    );
    for row in by_source {
        assert_zero_source(row);
    }
    let filtered_empty =
        get_json(&app, &format!("{COVERAGE}?source=ARCEP_COVERAGE"), &jar, IP).await;
    assert_eq!(filtered_empty["total"], 0);

    set_source_gate(&state.db, "ANACOM_COVERAGE", true, "approved").await;
    let partial_list = get_json(&app, COVERAGE, &jar, IP).await;
    assert_eq!(partial_list["total"], 3);
    let partial_packs = get_json(&app, PACKS, &jar, IP).await;
    assert_eq!(pack_keys(&partial_packs), vec!["ANACOM_COVERAGE"]);
    let partial_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(partial_analytics["available"], true);
    assert_eq!(partial_analytics["gated"], false);
    assert_eq!(
        partial_analytics["by_country"]
            .as_array()
            .expect("countries")
            .iter()
            .map(|row| row["country_code"].as_str().expect("country"))
            .collect::<Vec<_>>(),
        vec!["PT"]
    );
    assert_eq!(
        source_row(&partial_analytics, "ANACOM_COVERAGE")["units"],
        1
    );
    assert_eq!(
        source_row(&partial_analytics, "ANACOM_COVERAGE")["stats"],
        3
    );

    // Restore every pack and verify the read-only API left stored rows intact.
    for key in SOURCE_KEYS {
        set_source_gate(&state.db, key, true, "approved").await;
    }
    let restored_list = get_json(&app, COVERAGE, &jar, IP).await;
    assert_eq!(restored_list["total"], 14);
    let restored_packs = get_json(&app, PACKS, &jar, IP).await;
    assert_eq!(pack_keys(&restored_packs), SOURCE_KEYS);
    let restored_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(restored_analytics["gated"], false);
    assert_eq!(restored_analytics["available"], true);

    let units: i64 = sqlx::query_scalar("SELECT count(*) FROM network_coverage_units")
        .fetch_one(&pool)
        .await
        .expect("unit count");
    let stats: i64 = sqlx::query_scalar("SELECT count(*) FROM network_coverage_stats")
        .fetch_one(&pool)
        .await
        .expect("stat count");
    assert_eq!(units, 13);
    assert_eq!(stats, 20);
}
