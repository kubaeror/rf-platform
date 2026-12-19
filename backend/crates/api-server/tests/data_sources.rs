//! Public data-source catalog API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test data_sources -- --ignored`
//!
//! `GET /api/v1/data-sources` is available to every authenticated user. It
//! returns the safe public catalog fields only, keeps pending/disabled entries
//! as catalog metadata, validates `terms_url`, and never leaks internal
//! operational fields or secrets.

mod common;

use axum::Router;
use axum::http::header::CACHE_CONTROL;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;

use api_server::{Role, app};

use common::{CookieJar, body_json, login_ok, request, seed_user, send, state};

const IP_AUTH: &str = "198.51.104.200";
const IP_USER: &str = "198.51.104.201";

const URI: &str = "/api/v1/data-sources";

const ALLOWED_FIELDS: [&str; 11] = [
    "attribution",
    "category",
    "consent_required",
    "data_freshness",
    "enabled",
    "key",
    "last_success_at",
    "license",
    "license_status",
    "name",
    "terms_url",
];

const FORBIDDEN_FIELDS: [&str; 12] = [
    "api_key_env",
    "auth_mode",
    "bulk_source_url",
    "confidence",
    "consent_date",
    "consent_reference",
    "daily_budget",
    "key_free",
    "privacy_review",
    "refresh_interval_secs",
    "stale_after_secs",
    "acquisition_mode",
];

const FORBIDDEN_SENTINELS: [&str; 6] = [
    "ZZ_PENDING_KEY_ENV",
    "ZZ_PRIVACY_SENTINEL",
    "ZZ_CONFIDENCE_SENTINEL",
    "ZZ_BULK_TOKEN_SENTINEL",
    "ZZ_CONSENT_SENTINEL",
    "OPENCELLID_API_KEY",
];

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn seed_catalog_edges(pool: &PgPool) {
    // A disabled/pending source with HTTPS terms and forbidden internal values
    // filled with sentinels.
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, enabled, auth_mode,
             key_free, api_key_env, terms_url, license_status, consent_required,
             consent_reference, consent_date, privacy_review, data_freshness,
             refresh_interval_secs, daily_budget, bulk_source_url,
             stale_after_secs, confidence, acquisition_mode
         ) VALUES (
             'ZZ_PENDING', 'ZZ Pending source', 'EXTERNAL_STATIC', 'CC BY 4.0',
             'ZZ Pending attribution', false, 'RESTRICTED', false,
             'ZZ_PENDING_KEY_ENV', 'https://example.test/pending-terms', 'pending',
             true, 'ZZ_CONSENT_SENTINEL', '2026-12-18',
             'ZZ_PRIVACY_SENTINEL', 'MANUAL', 12345, 99,
             'https://bulk-secret.example.test/ZZ_BULK_TOKEN_SENTINEL', NULL,
             'ZZ_CONFIDENCE_SENTINEL', 'DROP'
         )",
    )
    .execute(pool)
    .await
    .expect("insert pending source");

    // An active/approved source with a successful freshness row and HTTP(S)
    // terms URL.
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, enabled, auth_mode,
             key_free, terms_url, license_status, data_freshness, daily_budget,
             confidence, acquisition_mode
         ) VALUES (
             'ZZ_ACTIVE', 'ZZ Active source', 'EXTERNAL_STATIC', 'CC BY 4.0',
             'ZZ Active attribution', true, 'FREE_KEY', false,
             'https://example.test/active-terms', 'approved', 'DAILY', 10,
             'HIGH', 'AUTO_KEY'
         )",
    )
    .execute(pool)
    .await
    .expect("insert active source");

    sqlx::query(
        "INSERT INTO source_freshness (source_key, last_success_at)
         VALUES ('ZZ_ACTIVE', '2026-12-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("insert active freshness");

    // A disabled, approved source whose stored terms URL must never be emitted.
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, enabled, terms_url, license_status,
             data_freshness
         ) VALUES (
             'ZZ_DISABLED_JS', 'ZZ Disabled javascript', 'EXTERNAL_STATIC',
             false, 'javascript:alert(1)', 'approved', 'MANUAL'
         )",
    )
    .execute(pool)
    .await
    .expect("insert disabled javascript source");
}

fn source<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["sources"]
        .as_array()
        .expect("sources array")
        .iter()
        .find(|source| source["key"] == key)
        .unwrap_or_else(|| panic!("missing source {key}: {body}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_sources_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, URI, &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn data_sources_returns_allowlisted_catalog_to_regular_users(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(
        &state.db,
        "catalog-user",
        "catalog user password",
        Role::User,
        true,
    )
    .await;

    let mut jar = CookieJar::default();
    let login_response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_USER,
        "catalog-user",
        "catalog user password",
    )
    .await;
    assert_eq!(login_response.status(), StatusCode::OK);

    seed_catalog_edges(&state.db).await;

    let response = get(&app, URI, &jar, IP_USER).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = body_json(response).await;

    assert!(
        body["generated_at"].as_str().is_some(),
        "generated_at must be an ISO timestamp: {body}"
    );
    let sources = body["sources"].as_array().expect("sources array");
    assert!(!sources.is_empty(), "seeded catalog must be returned");

    // The seeded catalog is present, including the custom pending/disabled
    // entries. A catalog is not gated data, so disabled sources stay listed.
    for key in [
        "RRL",
        "BRANDMEISTER",
        "BTS_MATCH",
        "ZZ_ACTIVE",
        "ZZ_PENDING",
        "ZZ_DISABLED_JS",
    ] {
        let _ = source(&body, key);
    }

    // Every source object has exactly the explicit safe-field allowlist.
    for item in sources {
        let object = item.as_object().expect("source object");
        let mut actual: Vec<&str> = object.keys().map(String::as_str).collect();
        actual.sort_unstable();
        let mut expected = ALLOWED_FIELDS.to_vec();
        expected.sort_unstable();
        assert_eq!(actual, expected, "unexpected source fields exposed: {item}");
    }

    // No forbidden field names or sentinel values reach the JSON.
    let serialized = serde_json::to_string(&body).expect("serialize response");
    for field in FORBIDDEN_FIELDS {
        assert!(
            !serialized.contains(&format!("\"{field}\"")),
            "forbidden field {field} leaked: {serialized}"
        );
    }
    for sentinel in FORBIDDEN_SENTINELS {
        assert!(
            !serialized.contains(sentinel),
            "secret/internal sentinel {sentinel} leaked: {serialized}"
        );
    }
    assert!(
        !serialized.contains("javascript:"),
        "unsafe terms URL leaked: {serialized}"
    );

    let active = source(&body, "ZZ_ACTIVE");
    assert_eq!(active["enabled"], true);
    assert_eq!(active["license_status"], "approved");
    assert_eq!(active["consent_required"], false);
    assert_eq!(active["license"], "CC BY 4.0");
    assert_eq!(active["attribution"], "ZZ Active attribution");
    assert_eq!(active["terms_url"], "https://example.test/active-terms");
    assert_eq!(active["data_freshness"], "DAILY");
    assert_eq!(active["last_success_at"], "2026-12-01T12:00:00Z");

    let pending = source(&body, "ZZ_PENDING");
    assert_eq!(pending["enabled"], false);
    assert_eq!(pending["license_status"], "pending");
    assert_eq!(pending["consent_required"], true);
    assert_eq!(pending["terms_url"], "https://example.test/pending-terms");
    assert_eq!(pending["data_freshness"], "MANUAL");
    assert!(pending["last_success_at"].is_null());

    let peeringdb = source(&body, "PEERINGDB");
    assert_eq!(peeringdb["name"], "PeeringDB");
    assert_eq!(peeringdb["category"], "NETWORK_INFRA");
    assert_eq!(peeringdb["enabled"], true);
    assert_eq!(peeringdb["license_status"], "approved");
    assert_eq!(peeringdb["consent_required"], false);
    assert_eq!(peeringdb["terms_url"], "https://www.peeringdb.com/aup");

    let disabled = source(&body, "ZZ_DISABLED_JS");
    assert_eq!(disabled["enabled"], false);
    assert_eq!(disabled["license_status"], "approved");
    assert!(disabled["license"].is_null());
    assert!(disabled["attribution"].is_null());
    assert!(
        disabled["terms_url"].is_null(),
        "non-http(s) terms URL must be sanitized to null"
    );

    // Sort order is category, name, key. The custom EXTERNAL_STATIC entries
    // must appear in that exact relative order.
    let keys: Vec<&str> = sources
        .iter()
        .map(|item| item["key"].as_str().expect("key string"))
        .collect();
    let active_index = keys.iter().position(|key| *key == "ZZ_ACTIVE").unwrap();
    let disabled_index = keys
        .iter()
        .position(|key| *key == "ZZ_DISABLED_JS")
        .unwrap();
    let pending_index = keys.iter().position(|key| *key == "ZZ_PENDING").unwrap();
    assert!(
        active_index < disabled_index && disabled_index < pending_index,
        "same-category sources must sort by name: {keys:?}"
    );

    // Sort order is category, name, key: categories are contiguous and the
    // custom same-category entries appear in name order.
    let categories: Vec<&str> = sources
        .iter()
        .map(|item| item["category"].as_str().expect("category"))
        .collect();
    let mut completed = std::collections::BTreeSet::new();
    for window in categories.windows(2) {
        if window[0] != window[1] {
            assert!(
                completed.insert(window[0]),
                "category {} appears in more than one block: {categories:?}",
                window[0]
            );
        }
    }

    let tuples: Vec<(&str, &str, &str)> = sources
        .iter()
        .map(|item| {
            (
                item["category"].as_str().expect("category"),
                item["name"].as_str().expect("name"),
                item["key"].as_str().expect("key"),
            )
        })
        .collect();
    let custom: Vec<&(&str, &str, &str)> = tuples
        .iter()
        .filter(|(_, _, key)| key.starts_with("ZZ_"))
        .collect();
    assert_eq!(
        custom,
        vec![
            &("EXTERNAL_STATIC", "ZZ Active source", "ZZ_ACTIVE"),
            &(
                "EXTERNAL_STATIC",
                "ZZ Disabled javascript",
                "ZZ_DISABLED_JS"
            ),
            &("EXTERNAL_STATIC", "ZZ Pending source", "ZZ_PENDING"),
        ],
        "same-category sources must sort by name then key"
    );
}
