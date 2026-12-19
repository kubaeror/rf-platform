//! Wave 5 Task 11 BTS analytics API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test bts_analytics -- --ignored`
//!
//! The endpoint is authenticated and read-only. It aggregates only the derived
//! `bts_sites`/`bts_site_members` tables, gated on `BTS_MATCH` being enabled and
//! approved. A disabled, pending, or rejected gate answers 200 with
//! `gated=true`, zero totals, empty lists, and `freshness=null`. Raw rows are
//! never selected or exposed.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::bts;
use common::{CookieJar, body_json, login_as_admin, request, send, state};

const BTS_ANALYTICS: &str = "/api/v1/analytics/bts";
const RAW_SENTINEL: &str = "RAW_SECRET_BTS_ANALYTICS";

const IP_AUTH: &str = "198.51.100.180";
const IP_GATE: &str = "198.51.100.181";
const IP_AGGREGATES: &str = "198.51.100.182";
const IP_OPERATORS: &str = "198.51.100.183";
const IP_VALIDATION: &str = "198.51.100.184";
const IP_MISSING_FRESHNESS: &str = "198.51.100.185";
const IP_GATING: &str = "198.51.100.186";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn assert_no_raw(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize analytics");
    assert!(!serialized.contains("\"raw\""), "raw is not an API field");
    assert!(
        !serialized.contains(RAW_SENTINEL),
        "raw provenance must never reach the analytics response"
    );
}

async fn insert_operator(pool: &PgPool, name: &str) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name) VALUES ($1, lower($1)) RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("operator")
}

async fn insert_network_site(pool: &PgPool, label: &str, operator_id: i32) -> Uuid {
    let key = format!("{label:0<64}");
    sqlx::query_scalar(
        "INSERT INTO network_sites
             (business_key, source_type, operator_id, network_type, site_ref,
              location, teryt_code, row_hash)
         VALUES ($1, 'GSM', $2, 'LTE', $1,
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 '146501', $1)
         RETURNING id",
    )
    .bind(&key)
    .bind(operator_id)
    .fetch_one(pool)
    .await
    .expect("network site")
}

async fn insert_cell_site(pool: &PgPool, external_id: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, location,
              fetched_at, active, license, attribution, raw)
         VALUES ('OPENCELLID', $1, 'LTE', 260, 3, 100, 4103,
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 now(), true, 'CC BY-SA 4.0', 'OpenCelliD test', $2)
         RETURNING id",
    )
    .bind(external_id)
    .bind(serde_json::json!({ "marker": RAW_SENTINEL }))
    .fetch_one(pool)
    .await
    .expect("cell site")
}

#[allow(clippy::too_many_arguments)]
async fn insert_site(
    pool: &PgPool,
    site_key: &str,
    operator_key: &str,
    match_state: &str,
    location_precision: &str,
    location: Option<(f64, f64)>,
) {
    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location, location_precision, match_state,
              confidence, refreshed_at)
         VALUES ($1, $2,
                 CASE WHEN $3::float8 IS NULL THEN NULL
                      ELSE ST_SetSRID(ST_MakePoint($4::float8, $3::float8), 4326)::geography
                 END,
                 $5, $6, 90, now())",
    )
    .bind(site_key)
    .bind(operator_key)
    .bind(location.map(|(_, lat)| lat))
    .bind(location.map(|(lon, _)| lon))
    .bind(location_precision)
    .bind(match_state)
    .execute(pool)
    .await
    .expect("bts site");
}

async fn insert_uke_member(pool: &PgPool, site_key: &str, network_site_id: Uuid) {
    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, network_site_id, confidence, match_method)
         VALUES ($1, 'UKE', $2, 100, 'test')",
    )
    .bind(site_key)
    .bind(network_site_id)
    .execute(pool)
    .await
    .expect("UKE member");
}

async fn insert_cell_member(pool: &PgPool, site_key: &str, cell_site_id: i64) {
    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, cell_site_id, confidence, match_method)
         VALUES ($1, 'OPENCELLID', $2, 90, 'test')",
    )
    .bind(site_key)
    .bind(cell_site_id)
    .execute(pool)
    .await
    .expect("OpenCelliD member");
}

fn row<'a>(rows: &'a Value, key: &str, value: &str) -> &'a Value {
    rows.as_array()
        .expect("array")
        .iter()
        .find(|entry| entry[key] == value)
        .unwrap_or_else(|| panic!("missing {key}={value}: {rows}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_analytics_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);

    let response = get(&app, BTS_ANALYTICS, &CookieJar::default(), IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gated_source_returns_zero_snapshot_with_200(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "bts-analytics-gate-admin",
        "bts analytics gate password",
    )
    .await;

    insert_site(
        &state.db,
        "uke:0000000000000001",
        "orange",
        "MATCHED",
        "UKE_PERMIT",
        Some((21.0, 52.2)),
    )
    .await;
    sqlx::query(
        "UPDATE source_freshness
         SET last_attempt_at = now(), last_success_at = now()
         WHERE source_key = 'BTS_MATCH'",
    )
    .execute(&state.db)
    .await
    .expect("freshness");

    for (enabled, status) in [(false, "approved"), (true, "pending"), (true, "rejected")] {
        bts::set_bts_gate(&state.db, enabled, status).await;
        let response = get(&app, BTS_ANALYTICS, &jar, IP_GATE).await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "enabled={enabled} status={status}"
        );
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "analytics JSON is never cacheable"
        );
        let body = body_json(response).await;
        assert_no_raw(&body);
        assert!(body["generated_at"].as_str().is_some(), "{body}");
        assert_eq!(body["gated"], true, "{body}");
        assert_eq!(
            body["totals"],
            serde_json::json!({
                "sites": 0,
                "matched": 0,
                "uke_only": 0,
                "opencellid_only": 0,
                "ambiguous": 0,
                "uke_permits": 0,
                "opencellid_cells": 0,
            }),
            "{body}"
        );
        for list in [
            "by_operator",
            "by_match_state",
            "by_member_source",
            "by_location_precision",
        ] {
            assert_eq!(body[list], serde_json::json!([]), "{list}: {body}");
        }
        assert!(body["freshness"].is_null(), "{body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aggregates_derived_bts_tables_and_freshness(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AGGREGATES,
        "bts-analytics-aggregates-admin",
        "bts analytics aggregates password",
    )
    .await;

    let orange_id = insert_operator(&state.db, "Orange").await;
    let plus_id = insert_operator(&state.db, "Plus").await;
    let network_orange = insert_network_site(&state.db, "bts-analytics-orange", orange_id).await;
    let network_plus = insert_network_site(&state.db, "bts-analytics-plus", plus_id).await;
    let cell_matched = insert_cell_site(&state.db, "BTS-AN-MATCHED").await;
    let cell_only = insert_cell_site(&state.db, "BTS-AN-CELL-ONLY").await;
    let cell_ambiguous = insert_cell_site(&state.db, "BTS-AN-AMBIGUOUS").await;

    insert_site(
        &state.db,
        "uke:0000000000000011",
        "orange",
        "MATCHED",
        "UKE_PERMIT",
        Some((21.0, 52.2)),
    )
    .await;
    insert_site(
        &state.db,
        "uke:0000000000000012",
        "plus",
        "UKE_ONLY",
        "UKE_PERMIT",
        Some((21.1, 52.3)),
    )
    .await;
    insert_site(
        &state.db,
        "cell:101",
        "play",
        "OPENCELLID_ONLY",
        "ESTIMATED",
        Some((20.0, 51.0)),
    )
    .await;
    insert_site(
        &state.db,
        "cell:102",
        "orange",
        "AMBIGUOUS",
        "ESTIMATED",
        None,
    )
    .await;

    insert_uke_member(&state.db, "uke:0000000000000011", network_orange).await;
    insert_cell_member(&state.db, "uke:0000000000000011", cell_matched).await;
    insert_uke_member(&state.db, "uke:0000000000000012", network_plus).await;
    insert_cell_member(&state.db, "cell:101", cell_only).await;
    insert_cell_member(&state.db, "cell:102", cell_ambiguous).await;

    sqlx::query(
        "UPDATE source_freshness
         SET last_attempt_at = now(), last_success_at = now(),
             stale_after_secs = NULL
         WHERE source_key = 'BTS_MATCH'",
    )
    .execute(&state.db)
    .await
    .expect("fresh BTS_MATCH");

    let body = get_json(&app, BTS_ANALYTICS, &jar, IP_AGGREGATES).await;
    assert_no_raw(&body);
    assert!(body["generated_at"].as_str().is_some(), "{body}");
    assert_eq!(body["gated"], false, "{body}");
    assert_eq!(
        body["totals"],
        serde_json::json!({
            "sites": 4,
            "matched": 1,
            "uke_only": 1,
            "opencellid_only": 1,
            "ambiguous": 1,
            "uke_permits": 2,
            "opencellid_cells": 3,
        }),
        "{body}"
    );

    let match_states = &body["by_match_state"];
    assert_eq!(match_states.as_array().expect("match states").len(), 4);
    for (state, sites) in [
        ("MATCHED", 1),
        ("UKE_ONLY", 1),
        ("OPENCELLID_ONLY", 1),
        ("AMBIGUOUS", 1),
    ] {
        assert_eq!(row(match_states, "match_state", state)["sites"], sites);
    }

    let sources = &body["by_member_source"];
    assert_eq!(sources.as_array().expect("sources").len(), 2);
    assert_eq!(row(sources, "source_key", "UKE")["members"], 2);
    assert_eq!(row(sources, "source_key", "OPENCELLID")["members"], 3);

    let precision = &body["by_location_precision"];
    assert_eq!(
        row(precision, "location_precision", "UKE_PERMIT")["sites"],
        2
    );
    assert_eq!(
        row(precision, "location_precision", "ESTIMATED")["sites"],
        2
    );

    let operators = &body["by_operator"];
    let orange = row(operators, "operator_key", "orange");
    assert_eq!(orange["operator_name"], "Orange", "{body}");
    assert_eq!(orange["sites"], 2, "{body}");
    assert_eq!(orange["matched"], 1, "{body}");
    let plus = row(operators, "operator_key", "plus");
    assert_eq!(plus["operator_name"], "Plus", "{body}");
    assert_eq!(plus["sites"], 1, "{body}");
    assert_eq!(plus["matched"], 0, "{body}");
    let play = row(operators, "operator_key", "play");
    assert!(play["operator_name"].is_null(), "{body}");
    assert_eq!(play["sites"], 1, "{body}");
    assert_eq!(play["matched"], 0, "{body}");

    let freshness = &body["freshness"];
    assert_eq!(freshness["source"], "BTS_MATCH", "{body}");
    assert_eq!(freshness["data_freshness"], "HOURLY", "{body}");
    assert_eq!(freshness["stale"], false, "{body}");
    assert!(freshness["last_success_at"].as_str().is_some(), "{body}");

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now() - interval '3 hours'
         WHERE source_key = 'BTS_MATCH'",
    )
    .execute(&state.db)
    .await
    .expect("stale BTS_MATCH");

    let stale_body = get_json(&app, BTS_ANALYTICS, &jar, IP_AGGREGATES).await;
    assert_eq!(stale_body["freshness"]["stale"], true, "{stale_body}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn top_operators_are_ordered_and_capped_at_twenty(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_OPERATORS,
        "bts-analytics-operators-admin",
        "bts analytics operators password",
    )
    .await;

    let operator_id = insert_operator(&state.db, "Operators Test").await;
    for index in 1..=21 {
        let operator_key = format!("op-{index:02}");
        let site_key = format!("uke:000000000000{index:04}");
        insert_site(
            &state.db,
            &site_key,
            &operator_key,
            "UKE_ONLY",
            "UKE_PERMIT",
            None,
        )
        .await;
        let network_site =
            insert_network_site(&state.db, &format!("bts-op-{index:02}"), operator_id).await;
        insert_uke_member(&state.db, &site_key, network_site).await;
        if index == 1 {
            let cell = insert_cell_site(&state.db, "BTS-AN-OP-01-CELL").await;
            insert_cell_member(&state.db, &site_key, cell).await;
        }
    }
    let extra_site = "uke:0000000000009999";
    insert_site(
        &state.db,
        extra_site,
        "op-01",
        "UKE_ONLY",
        "UKE_PERMIT",
        None,
    )
    .await;
    let extra_network = insert_network_site(&state.db, "bts-op-extra", operator_id).await;
    insert_uke_member(&state.db, extra_site, extra_network).await;

    let body = get_json(&app, BTS_ANALYTICS, &jar, IP_OPERATORS).await;
    let operators = body["by_operator"].as_array().expect("by_operator");
    assert_eq!(operators.len(), 20, "{body}");
    assert_eq!(operators[0]["operator_key"], "op-01");
    assert_eq!(operators[0]["sites"], 2);
    assert_eq!(operators[0]["matched"], 1);
    for (index, expected) in (2..=20).enumerate() {
        let row = &operators[index + 1];
        assert_eq!(row["operator_key"], format!("op-{expected:02}"));
        assert_eq!(row["sites"], 1);
        assert_eq!(row["matched"], 0);
    }
    assert!(
        !operators.iter().any(|row| row["operator_key"] == "op-21"),
        "the 21st operator is truncated: {body}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_analytics_rejects_as_of_and_keeps_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "bts-analytics-validation-admin",
        "bts analytics validation password",
    )
    .await;

    for uri in [
        format!("{BTS_ANALYTICS}?as_of=2026-01-01"),
        format!("{BTS_ANALYTICS}?as_of="),
    ] {
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn missing_bts_match_freshness_row_returns_null_freshness(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MISSING_FRESHNESS,
        "bts-analytics-missing-freshness-admin",
        "bts analytics missing freshness password",
    )
    .await;

    insert_site(
        &state.db,
        "uke:0000000000000101",
        "orange",
        "UKE_ONLY",
        "UKE_PERMIT",
        Some((21.0, 52.2)),
    )
    .await;
    let operator_id = insert_operator(&state.db, "Orange").await;
    let network_site = insert_network_site(&state.db, "bts-missing-freshness", operator_id).await;
    insert_uke_member(&state.db, "uke:0000000000000101", network_site).await;
    sqlx::query("DELETE FROM source_freshness WHERE source_key = 'BTS_MATCH'")
        .execute(&state.db)
        .await
        .expect("delete BTS_MATCH freshness row");

    let body = get_json(&app, BTS_ANALYTICS, &jar, IP_MISSING_FRESHNESS).await;
    assert_no_raw(&body);
    assert_eq!(body["gated"], false, "{body}");
    assert_eq!(body["totals"]["sites"], 1, "{body}");
    assert!(body["freshness"].is_null(), "{body}");
}

async fn bts_list_total(app: &Router, jar: &CookieJar, ip: &str, query: &str) -> i64 {
    let uri = if query.is_empty() {
        "/api/v1/bts?bbox=17,49,22,53".to_string()
    } else {
        format!("/api/v1/bts?bbox=17,49,22,53&{query}")
    };
    let body = get_json(app, &uri, jar, ip).await;
    body["total"].as_i64().expect("bts total")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_analytics_gates_visible_members_like_canonical_bts(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATING,
        "bts-analytics-gating-admin",
        "bts analytics gating password",
    )
    .await;

    let orange_id = insert_operator(&state.db, "Orange").await;
    let plus_id = insert_operator(&state.db, "Plus").await;
    let network_orange = insert_network_site(&state.db, "bts-gating-orange", orange_id).await;
    let network_orange_2 = insert_network_site(&state.db, "bts-gating-orange-2", orange_id).await;
    let network_plus = insert_network_site(&state.db, "bts-gating-plus", plus_id).await;
    let cell_matched = insert_cell_site(&state.db, "BTS-GATE-MATCHED").await;
    let cell_only = insert_cell_site(&state.db, "BTS-GATE-CELL-ONLY").await;
    let cell_ambiguous = insert_cell_site(&state.db, "BTS-GATE-AMBIGUOUS").await;

    insert_site(
        &state.db,
        "uke:0000000000000201",
        "orange",
        "MATCHED",
        "UKE_PERMIT",
        Some((21.0, 52.2)),
    )
    .await;
    insert_site(
        &state.db,
        "uke:0000000000000202",
        "plus",
        "UKE_ONLY",
        "UKE_PERMIT",
        Some((21.1, 52.3)),
    )
    .await;
    insert_site(
        &state.db,
        "cell:201",
        "play",
        "OPENCELLID_ONLY",
        "ESTIMATED",
        Some((20.0, 51.0)),
    )
    .await;
    insert_site(
        &state.db,
        "cell:202",
        "play",
        "AMBIGUOUS",
        "ESTIMATED",
        Some((18.0, 51.0)),
    )
    .await;
    // Stored MATCHED with only a visible UKE member must re-derive UKE_ONLY.
    insert_site(
        &state.db,
        "uke:0000000000000203",
        "orange",
        "MATCHED",
        "UKE_PERMIT",
        Some((19.0, 50.0)),
    )
    .await;

    insert_uke_member(&state.db, "uke:0000000000000201", network_orange).await;
    insert_cell_member(&state.db, "uke:0000000000000201", cell_matched).await;
    insert_uke_member(&state.db, "uke:0000000000000202", network_plus).await;
    insert_cell_member(&state.db, "cell:201", cell_only).await;
    insert_cell_member(&state.db, "cell:202", cell_ambiguous).await;
    insert_uke_member(&state.db, "uke:0000000000000203", network_orange_2).await;

    sqlx::query(
        "UPDATE source_freshness
         SET last_attempt_at = now(), last_success_at = now(),
             stale_after_secs = NULL
         WHERE source_key = 'BTS_MATCH'",
    )
    .execute(&state.db)
    .await
    .expect("fresh BTS_MATCH");

    let body = get_json(&app, BTS_ANALYTICS, &jar, IP_GATING).await;
    assert_no_raw(&body);
    assert_eq!(body["gated"], false, "{body}");
    assert_eq!(
        body["totals"],
        serde_json::json!({
            "sites": 5,
            "matched": 1,
            "uke_only": 2,
            "opencellid_only": 1,
            "ambiguous": 1,
            "uke_permits": 3,
            "opencellid_cells": 3,
        }),
        "{body}"
    );
    assert_eq!(
        row(&body["by_match_state"], "match_state", "MATCHED")["sites"],
        1
    );
    assert_eq!(
        row(&body["by_match_state"], "match_state", "UKE_ONLY")["sites"],
        2
    );
    assert_eq!(
        row(&body["by_match_state"], "match_state", "OPENCELLID_ONLY")["sites"],
        1
    );
    assert_eq!(
        row(&body["by_match_state"], "match_state", "AMBIGUOUS")["sites"],
        1
    );
    let orange = row(&body["by_operator"], "operator_key", "orange");
    assert_eq!(orange["operator_name"], "Orange", "{body}");
    assert_eq!(orange["sites"], 2, "{body}");
    assert_eq!(orange["matched"], 1, "{body}");
    let plus = row(&body["by_operator"], "operator_key", "plus");
    assert_eq!(plus["operator_name"], "Plus", "{body}");
    assert_eq!(plus["sites"], 1, "{body}");
    let play = row(&body["by_operator"], "operator_key", "play");
    assert!(play["operator_name"].is_null(), "{body}");
    assert_eq!(play["sites"], 2, "{body}");
    assert_eq!(bts_list_total(&app, &jar, IP_GATING, "").await, 5);
    assert_eq!(bts_list_total(&app, &jar, IP_GATING, "source=uke").await, 3);
    assert_eq!(
        bts_list_total(&app, &jar, IP_GATING, "source=opencellid").await,
        3
    );

    for (enabled, status) in [(false, "approved"), (true, "pending"), (true, "rejected")] {
        bts::set_opencellid_gate(&state.db, enabled, status).await;
        let gated = get_json(&app, BTS_ANALYTICS, &jar, IP_GATING).await;
        assert_no_raw(&gated);
        assert_eq!(gated["gated"], false, "{gated}");
        assert_eq!(
            gated["totals"],
            serde_json::json!({
                "sites": 3,
                "matched": 0,
                "uke_only": 3,
                "opencellid_only": 0,
                "ambiguous": 0,
                "uke_permits": 3,
                "opencellid_cells": 0,
            }),
            "enabled={enabled} status={status}: {gated}"
        );
        let states = &gated["by_match_state"];
        assert_eq!(states.as_array().expect("match states").len(), 1, "{gated}");
        assert_eq!(row(states, "match_state", "UKE_ONLY")["sites"], 3);
        let sources = &gated["by_member_source"];
        assert_eq!(sources.as_array().expect("sources").len(), 1, "{gated}");
        assert_eq!(row(sources, "source_key", "UKE")["members"], 3);
        let precision = &gated["by_location_precision"];
        assert_eq!(precision.as_array().expect("precision").len(), 1, "{gated}");
        assert_eq!(
            row(precision, "location_precision", "UKE_PERMIT")["sites"],
            3
        );
        let orange = row(&gated["by_operator"], "operator_key", "orange");
        assert_eq!(orange["sites"], 2, "{gated}");
        assert_eq!(orange["matched"], 0, "{gated}");
        let plus = row(&gated["by_operator"], "operator_key", "plus");
        assert_eq!(plus["sites"], 1, "{gated}");
        assert!(
            gated["by_operator"]
                .as_array()
                .expect("operators")
                .iter()
                .all(|entry| entry["operator_key"] != "play"),
            "cell-only operator must disappear: {gated}"
        );
        assert_eq!(gated["freshness"]["source"], "BTS_MATCH", "{gated}");
        assert_eq!(bts_list_total(&app, &jar, IP_GATING, "").await, 3);
        assert_eq!(bts_list_total(&app, &jar, IP_GATING, "source=uke").await, 3);
        assert_eq!(
            bts_list_total(&app, &jar, IP_GATING, "source=opencellid").await,
            0
        );
    }

    bts::set_opencellid_gate(&state.db, true, "approved").await;
    let restored = get_json(&app, BTS_ANALYTICS, &jar, IP_GATING).await;
    assert_eq!(restored["totals"]["sites"], 5, "{restored}");
    assert_eq!(restored["totals"]["matched"], 1, "{restored}");
    assert_eq!(restored["totals"]["opencellid_cells"], 3, "{restored}");
    assert_eq!(bts_list_total(&app, &jar, IP_GATING, "").await, 5);
}
