//! Source catalog, freshness, and admin source API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test sources -- --ignored`

mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fetch_runtime_tables_and_freshness_seed_exist(pool: PgPool) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name
         FROM information_schema.tables
         WHERE table_schema = 'public'
           AND table_name IN ('fetch_cache', 'fetch_budget', 'source_freshness')
         ORDER BY table_name",
    )
    .fetch_all(&pool)
    .await
    .expect("fetch runtime tables");

    assert_eq!(
        tables,
        vec!["fetch_budget", "fetch_cache", "source_freshness"]
    );

    let catalog_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM source_catalog")
        .fetch_one(&pool)
        .await
        .expect("source catalog count");
    let freshness_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM source_freshness")
        .fetch_one(&pool)
        .await
        .expect("source freshness count");

    assert_eq!(
        freshness_rows, catalog_rows,
        "every catalog source gets a freshness row"
    );

    let freshness: String =
        sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = 'RRL'")
            .fetch_one(&pool)
            .await
            .expect("RRL freshness");
    assert_eq!(freshness, "DAILY");
}

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};

use common::{body_json, login_as_admin, request, send, state};

const IP_LIST: &str = "203.0.113.101";
const IP_FILTER: &str = "203.0.113.102";
const IP_SORT: &str = "203.0.113.103";
const IP_PATCH: &str = "203.0.113.104";
const IP_ANON: &str = "203.0.113.105";

async fn get(app: &Router, uri: &str, jar: &common::CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn patch(
    app: &Router,
    uri: &str,
    jar: &common::CookieJar,
    ip: &str,
    body: Value,
) -> Response {
    send(app, request(Method::PATCH, uri, ip, jar, true, Some(body))).await
}

fn source_names(body: &Value) -> Vec<String> {
    body["sources"]
        .as_array()
        .expect("sources array")
        .iter()
        .map(|source| source["key"].as_str().expect("source key").to_string())
        .collect()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_list_is_admin_only_and_grouped_by_default(pool: PgPool) {
    let state = state(pool);
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "source-list",
        "source list password",
    )
    .await;

    let response = get(&app, "/api/v1/admin/sources", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let names = source_names(&body);
    assert_eq!(names.len(), 116);
    // Default order is category ASC, key ASC: AMATEUR sorts first.
    assert_eq!(names.first().map(String::as_str), Some("ALLSTAR"));
    assert_eq!(names.last().map(String::as_str), Some("RRL"));
    assert!(
        names.iter().any(|name| name == "ITU_DATAHUB_BANDWIDTH"),
        "the ITU DataHub bandwidth source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "BTS_MATCH"),
        "the derived BTS source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "GIOS"),
        "the GIOŚ air-quality source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "UKE_DAB"),
        "the UKE DAB+ source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "UKE_DVB"),
        "the UKE DVB-T/T2 source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "PZK"),
        "the PZK repeater source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "DVREF"),
        "the disabled DVRef source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "SIPAM"),
        "the SIPAM maritime source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "GFW"),
        "the disabled GFW source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "EFIS"),
        "the disabled EFIS spectrum source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "RIPE_ATLAS"),
        "the RIPE Atlas probe source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "PEERINGDB"),
        "the approved PeeringDB source is listed: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "OPENCELLID"),
        "the OpenCelliD source is listed: {names:?}"
    );
    assert!(body["sources"][0].get("api_key_env").is_some());

    let anonymous = request(
        Method::GET,
        "/api/v1/admin/sources",
        IP_ANON,
        &common::CookieJar::default(),
        false,
        None,
    );
    assert_eq!(
        send(&app, anonymous).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_list_filters_and_sort_are_validated(pool: PgPool) {
    let state = state(pool);
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTER,
        "source-filter",
        "source filter password",
    )
    .await;

    let response = get(
        &app,
        "/api/v1/admin/sources?category=LIVE_RF",
        &jar,
        IP_FILTER,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        source_names(&body_json(response).await),
        vec!["APRS_IS", "BRANDMEISTER", "FM_POLAND", "SONDEHUB", "WEBSDR"]
    );

    let response = get(
        &app,
        "/api/v1/admin/sources?category=AMATEUR",
        &jar,
        IP_FILTER,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        source_names(&body_json(response).await),
        vec!["ALLSTAR", "BRANDMEISTER_TALKGROUPS", "DVREF", "M17", "PZK"]
    );

    let response = get(
        &app,
        "/api/v1/admin/sources?category=MARITIME",
        &jar,
        IP_FILTER,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        source_names(&body_json(response).await),
        vec![
            "EMODNET_BATHY",
            "EMODNET_HA",
            "EMODNET_HABITATS",
            "GFW",
            "SIPAM"
        ]
    );

    let response = get(
        &app,
        "/api/v1/admin/sources?category=SPECTRUM",
        &jar,
        IP_FILTER,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(source_names(&body_json(response).await), vec!["EFIS"]);

    let response = get(
        &app,
        "/api/v1/admin/sources?category=CELLULAR",
        &jar,
        IP_FILTER,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(source_names(&body_json(response).await), vec!["OPENCELLID"]);

    let response = get(
        &app,
        "/api/v1/admin/sources?category=GEOSPATIAL",
        &jar,
        IP_FILTER,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        source_names(&body_json(response).await),
        vec!["OSM", "RIPE_ATLAS"]
    );

    let response = get(
        &app,
        "/api/v1/admin/sources?acquisition_mode=MANUAL_ONLY",
        &jar,
        IP_FILTER,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(source_names(&body_json(response).await), vec!["KRRIT"]);

    let response = get(
        &app,
        "/api/v1/admin/sources?sort=name&order=desc",
        &jar,
        IP_SORT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let names = source_names(&body_json(response).await);
    assert_eq!(names.first().map(String::as_str), Some("WRI_AQUEDUCT"));

    for query in [
        "category=NOPE",
        "category=BROADCAST",
        "auth_mode=NOPE",
        "acquisition_mode=NOPE",
        "sort=nope",
        "order=desc",
    ] {
        let response = get(
            &app,
            &format!("/api/v1/admin/sources?{query}"),
            &jar,
            IP_SORT,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_patch_enforces_license_and_reports_unknown(pool: PgPool) {
    let state = state(pool.clone());
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PATCH,
        "source-patch",
        "source patch password",
    )
    .await;

    sqlx::query(
        "INSERT INTO source_catalog (key, name, category, license_status, auth_mode, key_free)
         VALUES ('PENDING_SOURCE', 'Pending source', 'EXTERNAL_STATIC', 'pending', 'FREE_KEY', true)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let response = patch(
        &app,
        "/api/v1/admin/sources/PENDING_SOURCE",
        &jar,
        IP_PATCH,
        json!({ "enabled": true }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    let response = patch(
        &app,
        "/api/v1/admin/sources/PENDING_SOURCE",
        &jar,
        IP_PATCH,
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["enabled"], false);

    let response = patch(
        &app,
        "/api/v1/admin/sources/RRL",
        &jar,
        IP_PATCH,
        json!({ "enabled": true }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["enabled"], true);

    let response = patch(
        &app,
        "/api/v1/admin/sources/UNKNOWN",
        &jar,
        IP_PATCH,
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_detail_returns_freshness_and_404_for_unknown(pool: PgPool) {
    let state = state(pool);
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "source-detail",
        "source detail password",
    )
    .await;

    let response = get(&app, "/api/v1/admin/sources/RRL", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["key"], "RRL");
    assert_eq!(body["data_freshness"], "DAILY");
    assert_eq!(body["stale"], false);
    assert_eq!(body["acquisition_mode"], "AUTO_BULK");

    let response = get(&app, "/api/v1/admin/sources/REPEATERBOOK", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["acquisition_mode"], "SEMI_MANUAL");
    assert_eq!(body["manual_max_bytes"], 67_108_864_i64);
    assert_eq!(
        body["manual_file_types"],
        serde_json::json!(["csv", "json", "zip"])
    );

    let response = get(&app, "/api/v1/admin/sources/NOPE", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_enable_gate_rejects_unapproved_and_nonfree_modes(pool: PgPool) {
    let state = state(pool.clone());
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PATCH,
        "source-gate",
        "source gate password",
    )
    .await;

    let cases = [
        ("REJECTED_SOURCE", "rejected", "FREE_KEY", true),
        ("PAID_SOURCE", "approved", "PAID", true),
        ("RESTRICTED_SOURCE", "approved", "RESTRICTED", true),
        ("NO_API_SOURCE", "approved", "NO_API", true),
        ("NONFREE_SOURCE", "approved", "FREE_KEY", false),
    ];

    for (key, license_status, auth_mode, key_free) in cases {
        sqlx::query(
            "INSERT INTO source_catalog
                 (key, name, category, license_status, auth_mode, key_free)
             VALUES ($1, $1, 'EXTERNAL_STATIC', $2, $3, $4)",
        )
        .bind(key)
        .bind(license_status)
        .bind(auth_mode)
        .bind(key_free)
        .execute(&pool)
        .await
        .unwrap();

        let enabled = patch(
            &app,
            &format!("/api/v1/admin/sources/{key}"),
            &jar,
            IP_PATCH,
            json!({ "enabled": true }),
        )
        .await;
        assert_eq!(enabled.status(), StatusCode::CONFLICT, "{key} enable");

        let disabled = patch(
            &app,
            &format!("/api/v1/admin/sources/{key}"),
            &jar,
            IP_PATCH,
            json!({ "enabled": false }),
        )
        .await;
        assert_eq!(disabled.status(), StatusCode::OK, "{key} disable");
    }

    let response = get(&app, "/api/v1/admin/sources?enabled=false", &jar, IP_PATCH).await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed = source_names(&body_json(response).await);
    for (key, _, _, _) in cases {
        assert!(
            listed.contains(&key.to_string()),
            "disabled source {key} must stay visible"
        );
    }
}
