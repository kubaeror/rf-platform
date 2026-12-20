//! Admin network data-quality, curation, audit, public-curation application,
//! MVT curation, and network favorites API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_curation_api -- --ignored`

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::mvt::{MvtLayer, MvtValue, mvt_layers};
use common::network_curation::{
    Fixture, assert_no_forbidden_keys, get, get_error, get_json, insert_rule, logged_in,
    logged_in_user, seed,
};
use common::{CookieJar, body_bytes, body_json, request, send};

const ADMIN_IP: &str = "198.51.100.241";
const USER_IP: &str = "198.51.100.242";
const OTHER_IP: &str = "198.51.100.243";
const ANON_IP: &str = "198.51.100.244";

fn tile_uri(layer: &str, z: u32, lon: f64, lat: f64) -> String {
    let n = (1_u32 << z) as f64;
    let x = (((lon + 180.0) / 360.0) * n).floor() as u32;
    let lat_rad = lat.to_radians();
    let y = ((1.0 - ((lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / std::f64::consts::PI)) / 2.0 * n)
        .floor() as u32;
    format!("/api/v1/map/tiles/{layer}/{z}/{x}/{y}.mvt")
}

async fn tile_layers(
    app: &Router,
    layer: &str,
    z: u32,
    lon: f64,
    lat: f64,
    jar: &CookieJar,
) -> Vec<MvtLayer> {
    let response = get(app, &tile_uri(layer, z, lon, lat), jar, ADMIN_IP).await;
    assert_eq!(response.status(), StatusCode::OK, "{layer}");
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/vnd.mapbox-vector-tile")
    );
    let bytes = body_bytes(response).await;
    mvt_layers(&bytes)
}

fn feature_with<'a>(
    layer: &'a MvtLayer,
    key: &str,
    expected: &str,
) -> Option<Vec<(&'a str, &'a MvtValue)>> {
    layer.features.iter().find_map(|tags| {
        let properties = layer.properties(tags);
        properties
            .iter()
            .any(|(candidate, value)| *candidate == key && value.as_str() == Some(expected))
            .then_some(properties)
    })
}

fn feature_by_id<'a>(
    layer: &'a MvtLayer,
    key: &str,
    expected: i64,
) -> Option<Vec<(&'a str, &'a MvtValue)>> {
    layer.features.iter().find_map(|tags| {
        let properties = layer.properties(tags);
        properties
            .iter()
            .any(|(candidate, value)| *candidate == key && value.as_i64() == Some(expected))
            .then_some(properties)
    })
}

fn mvt_layer<'a>(layers: &'a [MvtLayer], name: &str) -> &'a MvtLayer {
    layers
        .iter()
        .find(|layer| layer.name == name)
        .unwrap_or_else(|| panic!("missing layer {name}"))
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    jar: &CookieJar,
    ip: &str,
    with_csrf: bool,
    body: Option<Value>,
) -> axum::response::Response {
    send(app, request(method, uri, ip, jar, with_csrf, body)).await
}

async fn create_rule_via_api(
    app: &Router,
    jar: &CookieJar,
    body: Value,
) -> axum::response::Response {
    send_json(
        app,
        Method::POST,
        "/api/admin/network/curation",
        jar,
        ADMIN_IP,
        true,
        Some(body),
    )
    .await
}

fn item_id(body: &Value, id: i64) -> Option<&Value> {
    body["items"]
        .as_array()?
        .iter()
        .find(|item| item["id"].as_i64() == Some(id))
}

fn assert_no_curation_leak(body: &Value, reason_sentinel: &str, actor_id: Uuid) {
    let raw = body.to_string();
    assert!(
        !raw.contains(reason_sentinel),
        "curation reason leaked: {raw}"
    );
    assert!(!raw.contains(&actor_id.to_string()), "actor leaked: {raw}");
    for key in ["reason", "actor_user_id", "conflict_key"] {
        assert!(
            !raw.contains(&format!("\"{key}\"")),
            "public response must not include {key}: {raw}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_network_routes_require_admin_and_csrf(pool: PgPool) {
    let pool_for_user = pool.clone();
    let state = common::state(pool);
    let app = api_server::app(state.clone());
    let anonymous = CookieJar::default();
    let admin_endpoints = [
        "/api/admin/network/overview",
        "/api/admin/network/import-runs",
        "/api/admin/network/conflicts",
        "/api/admin/network/export?dataset=routes&format=csv",
        "/api/admin/network/rules",
        "/api/v1/admin/network/rules",
    ];
    for uri in admin_endpoints {
        let response = get(&app, uri, &anonymous, ANON_IP).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
    let post = send_json(
        &app,
        Method::POST,
        "/api/admin/network/curation",
        &anonymous,
        ANON_IP,
        false,
        Some(json!({"action":"SUPPRESS","entity_type":"CITY","entity_id":1,"reason":"x"})),
    )
    .await;
    assert_eq!(post.status(), StatusCode::UNAUTHORIZED);
    let delete = send_json(
        &app,
        Method::DELETE,
        "/api/admin/network/curation/1",
        &anonymous,
        ANON_IP,
        false,
        None,
    )
    .await;
    assert_eq!(delete.status(), StatusCode::UNAUTHORIZED);

    let (_user_state, app, user_jar, _) = logged_in_user(
        &pool_for_user,
        USER_IP,
        "network-curation-normal",
        "normal user password",
    )
    .await;
    for uri in admin_endpoints {
        let (status, body) = get_error(&app, uri, &user_jar, USER_IP).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
    }
    let post = send_json(
        &app,
        Method::POST,
        "/api/admin/network/curation",
        &user_jar,
        USER_IP,
        true,
        Some(json!({"action":"SUPPRESS","entity_type":"CITY","entity_id":1,"reason":"x"})),
    )
    .await;
    assert_eq!(post.status(), StatusCode::FORBIDDEN);
    let delete = send_json(
        &app,
        Method::DELETE,
        "/api/admin/network/curation/1",
        &user_jar,
        USER_IP,
        true,
        None,
    )
    .await;
    assert_eq!(delete.status(), StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_network_mutations_require_csrf(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-csrf-admin", "admin password 123").await;
    let missing_csrf = send_json(
        &app,
        Method::POST,
        "/api/admin/network/curation",
        &jar,
        ADMIN_IP,
        false,
        Some(json!({
            "action": "SUPPRESS",
            "entity_type": "FACILITY",
            "entity_id": fixture.facility_a,
            "reason": "csrf test",
        })),
    )
    .await;
    assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM network_curation_rules")
        .fetch_one(&state.db)
        .await
        .expect("count rules");
    assert_eq!(count, 0);

    let created = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "SUPPRESS",
            "entity_type": "FACILITY",
            "entity_id": fixture.facility_a,
            "reason": "csrf test",
        }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let rule = body_json(created).await;
    let id = rule["id"].as_i64().expect("rule id");
    let missing_csrf_delete = send_json(
        &app,
        Method::DELETE,
        &format!("/api/admin/network/curation/{id}"),
        &jar,
        ADMIN_IP,
        false,
        None,
    )
    .await;
    assert_eq!(missing_csrf_delete.status(), StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn overview_reports_freshness_counts_and_no_secrets(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-overview-admin",
        "admin password 123",
    )
    .await;

    // GEONAMES: fresh (last success 10s ago, stale_after 1209600).
    sqlx::query(
        "INSERT INTO source_freshness (source_key, data_freshness, last_success_at)
         VALUES ('GEONAMES', 'WEEKLY', now() - interval '10 seconds')
         ON CONFLICT (source_key) DO UPDATE SET last_success_at = EXCLUDED.last_success_at",
    )
    .execute(&state.db)
    .await
    .expect("seed GEONAMES freshness");
    // OSM: stale after 60s with last success 1 hour ago.
    sqlx::query("UPDATE source_catalog SET stale_after_secs = 60 WHERE key = 'OSM'")
        .execute(&state.db)
        .await
        .expect("set OSM stale window");
    sqlx::query(
        "INSERT INTO source_freshness (source_key, data_freshness, last_success_at)
         VALUES ('OSM', 'WEEKLY', now() - interval '1 hour')
         ON CONFLICT (source_key) DO UPDATE SET last_success_at = EXCLUDED.last_success_at",
    )
    .execute(&state.db)
    .await
    .expect("seed OSM freshness");
    // PEERINGDB: no freshness row -> UNKNOWN.
    sqlx::query("DELETE FROM source_freshness WHERE source_key = 'PEERINGDB'")
        .execute(&state.db)
        .await
        .expect("delete PEERINGDB freshness");

    sqlx::query(
        "INSERT INTO network_import_runs (
             source_key, import_kind, dataset_name, dataset_version, file_sha256,
             record_counts, status, error, started_at, finished_at
         ) VALUES (
             'OSM', 'ROUTES', 'osm-routes', '2026-12-18',
             'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
             '{\"routes\": 3}'::jsonb, 'FAILED',
             'token=SECRET_TOKEN admin@example.test https://secret.test/path',
             '2026-12-18T10:00:00Z', '2026-12-18T10:05:00Z'
         )",
    )
    .execute(&state.db)
    .await
    .expect("seed import run");

    insert_rule(
        &state.db,
        "SUPPRESS",
        "FACILITY",
        Some(fixture.facility_a),
        None,
        None,
        "overview rule",
    )
    .await;

    let body = get_json(&app, "/api/admin/network/overview", &jar, ADMIN_IP).await;
    assert_no_forbidden_keys(&body);
    assert!(body["generated_at"].is_string());
    let sources = body["sources"].as_array().expect("sources array");
    let source = |key: &str| {
        sources
            .iter()
            .find(|source| source["key"] == key)
            .unwrap_or_else(|| panic!("missing source {key}: {body}"))
    };

    let geonames = source("GEONAMES");
    assert_eq!(geonames["freshness_status"], "FRESH");
    assert!(geonames["age_seconds"].as_i64().is_some_and(|age| age >= 0));
    assert_eq!(geonames["stale_after_secs"], 1209600);
    assert_eq!(geonames["data_available"], true);
    assert!(geonames["record_count"].as_i64().unwrap_or(0) >= 3);
    assert!(geonames.get("consent_reference").is_none());
    assert!(geonames.get("api_key_env").is_none());

    let osm = source("OSM");
    assert_eq!(osm["freshness_status"], "STALE");
    assert_eq!(osm["stale_after_secs"], 60);
    assert!(osm["age_seconds"].as_i64().is_some_and(|age| age >= 3500));

    let peeringdb = source("PEERINGDB");
    assert_eq!(peeringdb["freshness_status"], "UNKNOWN");
    assert_eq!(peeringdb["age_seconds"], Value::Null);
    assert_eq!(peeringdb["last_success_at"], Value::Null);

    // record_count/data_available match the public network sources contract.
    let public_sources = get_json(&app, "/api/infra/v1/network/sources", &jar, ADMIN_IP).await;
    for public_source in public_sources["sources"]
        .as_array()
        .expect("public sources")
    {
        let key = public_source["key"].as_str().expect("key");
        let admin_source = source(key);
        assert_eq!(
            admin_source["record_count"], public_source["record_count"],
            "{key}"
        );
        assert_eq!(
            admin_source["data_available"], public_source["data_available"],
            "{key}"
        );
        assert_eq!(admin_source["license"], public_source["license"], "{key}");
        assert_eq!(
            admin_source["attribution"], public_source["attribution"],
            "{key}"
        );
        assert_eq!(
            admin_source["terms_url"], public_source["terms_url"],
            "{key}"
        );
    }

    let recent = body["import_runs_recent"].as_array().expect("recent runs");
    assert!(!recent.is_empty());
    let raw = serde_json::to_string(recent).expect("serialize recent");
    assert!(!raw.contains("SECRET_TOKEN"));
    assert!(!raw.contains("admin@example.test"));
    assert!(!raw.contains("secret.test"));
    assert_eq!(body["rules_count"], 1);
    assert!(body["conflicts_count"].as_i64().is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn import_runs_filter_paginate_sort_and_sanitize_errors(pool: PgPool) {
    let _fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-imports-admin",
        "admin password 123",
    )
    .await;
    let sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    for (source, status, started) in [
        ("OSM", "SUCCEEDED", "2026-12-01T10:00:00Z"),
        ("OSM", "FAILED", "2026-12-02T10:00:00Z"),
        ("GEONAMES", "SUCCEEDED", "2026-12-03T10:00:00Z"),
    ] {
        sqlx::query(
            "INSERT INTO network_import_runs (
                 source_key, import_kind, dataset_name, dataset_version, file_sha256,
                 record_counts, status, error, started_at, finished_at
             ) VALUES (
                 $1, 'ROUTES', 'dataset-' || $1 || '-' || $2, 'v1', $3,
                 '{\"rows\": 5}'::jsonb, $2,
                 CASE WHEN $2 = 'FAILED' THEN
                     'download https://example.test/x?token=SECRET123 failed for user@example.com password=hunter2'
                 ELSE NULL END,
                 $4::timestamptz, $4::timestamptz + interval '1 minute'
             )",
        )
        .bind(source)
        .bind(status)
        .bind(sha)
        .bind(started)
        .execute(&state.db)
        .await
        .expect("insert import run");
    }

    let all = get_json(&app, "/api/admin/network/import-runs", &jar, ADMIN_IP).await;
    assert_eq!(all["total"], 3);
    assert_eq!(all["limit"], 50);
    assert_eq!(all["offset"], 0);
    let items = all["items"].as_array().expect("items");
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["source_key"], "GEONAMES");
    assert_eq!(items[1]["source_key"], "OSM");
    assert_eq!(items[1]["status"], "FAILED");
    assert_eq!(items[2]["status"], "SUCCEEDED");
    assert_eq!(items[1]["file_sha256"], sha);
    assert_eq!(items[1]["record_counts"]["rows"], 5);
    assert!(items[0].get("error").is_none() || items[0]["error"].is_null());

    let failed = &items[1];
    let error = failed["error"].as_str().expect("sanitized error");
    assert!(error.contains("download"), "{error}");
    for forbidden in [
        "example.test",
        "SECRET123",
        "user@example.com",
        "@",
        "hunter2",
        "password=hunter2",
        "token=SECRET123",
    ] {
        assert!(
            !error.contains(forbidden),
            "sanitized error leaks {forbidden}: {error}"
        );
    }
    assert_no_forbidden_keys(&all);

    let filtered = get_json(
        &app,
        "/api/admin/network/import-runs?source=OSM&status=FAILED",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["items"][0]["status"], "FAILED");

    let page = get_json(
        &app,
        "/api/admin/network/import-runs?limit=1&offset=1",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["items"].as_array().expect("items").len(), 1);
    assert_eq!(page["items"][0]["status"], "FAILED");

    for query in [
        "limit=0",
        "limit=201",
        "limit=abc",
        "offset=-1",
        "offset=abc",
        "status=BOGUS",
    ] {
        let uri = format!("/api/admin/network/import-runs?{query}");
        let (status, body) = get_error(&app, &uri, &jar, ADMIN_IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn conflicts_are_deterministic_hashed_and_exclude_curated_or_dismissed(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-conflicts-admin",
        "admin password 123",
    )
    .await;

    let first = get_json(&app, "/api/admin/network/conflicts", &jar, ADMIN_IP).await;
    let second = get_json(&app, "/api/admin/network/conflicts", &jar, ADMIN_IP).await;
    assert_eq!(first, second, "conflict candidates must be deterministic");
    assert_no_forbidden_keys(&first);
    let candidates = first.as_array().expect("candidates array");
    assert!(candidates.len() <= 100);
    assert!(!candidates.is_empty());

    let city_conflict = candidates
        .iter()
        .find(|candidate| {
            candidate["entity_type"] == "CITY"
                && candidate["entities"]
                    .as_array()
                    .expect("entities")
                    .iter()
                    .any(|entity| entity["id"] == fixture.pl_city)
                && candidate["entities"]
                    .as_array()
                    .expect("entities")
                    .iter()
                    .any(|entity| entity["id"] == fixture.dup_city)
        })
        .unwrap_or_else(|| panic!("missing city duplicate conflict: {first}"));
    let key = city_conflict["conflict_key"].as_str().expect("key");
    assert_eq!(key.len(), 64, "sha256 hex key");
    assert!(key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(city_conflict["reason"].as_str().is_some());
    let city_ids: Vec<i64> = city_conflict["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .map(|entity| entity["id"].as_i64().expect("id"))
        .collect();
    let mut sorted = city_ids.clone();
    sorted.sort_unstable();
    assert_eq!(city_ids, sorted, "entities sorted by id");

    assert!(candidates.iter().any(|candidate| {
        candidate["entity_type"] == "FACILITY"
            && candidate["entities"]
                .as_array()
                .expect("entities")
                .iter()
                .any(|entity| entity["id"] == fixture.facility_a)
            && candidate["entities"]
                .as_array()
                .expect("entities")
                .iter()
                .any(|entity| entity["id"] == fixture.facility_b)
    }));
    assert!(candidates.iter().any(|candidate| {
        candidate["entity_type"] == "ROUTE"
            && candidate["entities"]
                .as_array()
                .expect("entities")
                .iter()
                .any(|entity| entity["id"] == fixture.route_a)
            && candidate["entities"]
                .as_array()
                .expect("entities")
                .iter()
                .any(|entity| entity["id"] == fixture.route_b)
    }));

    // Dismiss the city conflict: it disappears from the list.
    insert_rule(
        &state.db,
        "DISMISS_CONFLICT",
        "CONFLICT",
        None,
        None,
        Some(key),
        "dismiss",
    )
    .await;
    let after_dismiss = get_json(&app, "/api/admin/network/conflicts", &jar, ADMIN_IP).await;
    assert!(
        !after_dismiss
            .as_array()
            .expect("candidates")
            .iter()
            .any(|candidate| candidate["conflict_key"] == key),
        "dismissed conflict must be excluded"
    );

    // Suppress facility_a: conflicts involving it disappear.
    insert_rule(
        &state.db,
        "SUPPRESS",
        "FACILITY",
        Some(fixture.facility_a),
        None,
        None,
        "suppress",
    )
    .await;
    let after_suppress = get_json(&app, "/api/admin/network/conflicts", &jar, ADMIN_IP).await;
    assert!(
        !after_suppress
            .as_array()
            .expect("candidates")
            .iter()
            .any(|candidate| {
                candidate["entity_type"] == "FACILITY"
                    && candidate["entities"]
                        .as_array()
                        .expect("entities")
                        .iter()
                        .any(|entity| entity["id"] == fixture.facility_a)
            }),
        "suppressed entity must be excluded from conflicts"
    );

    // Merge route_a into route_target: merged source is excluded.
    insert_rule(
        &state.db,
        "MERGE",
        "ROUTE",
        Some(fixture.route_a),
        Some(fixture.route_target),
        None,
        "merge",
    )
    .await;
    let after_merge = get_json(&app, "/api/admin/network/conflicts", &jar, ADMIN_IP).await;
    assert!(
        !after_merge
            .as_array()
            .expect("candidates")
            .iter()
            .any(|candidate| {
                candidate["entity_type"] == "ROUTE"
                    && candidate["entities"]
                        .as_array()
                        .expect("entities")
                        .iter()
                        .any(|entity| entity["id"] == fixture.route_a)
            }),
        "merged source entity must be excluded from conflicts"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn create_and_delete_curation_rules_validate_audit_and_conflict(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-curation-admin",
        "admin password 123",
    )
    .await;
    let admin_id: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE username = 'network-curation-admin'")
            .fetch_one(&state.db)
            .await
            .expect("admin id");

    // Validation matrix.
    let invalid_bodies = [
        (
            "bad action",
            json!({"action":"DELETE","entity_type":"CITY","entity_id":fixture.pl_city,"reason":"x"}),
        ),
        (
            "bad entity type",
            json!({"action":"SUPPRESS","entity_type":"BOGUS","entity_id":fixture.pl_city,"reason":"x"}),
        ),
        (
            "suppress conflict entity type",
            json!({"action":"SUPPRESS","entity_type":"CONFLICT","entity_id":1,"reason":"x"}),
        ),
        (
            "missing entity id",
            json!({"action":"SUPPRESS","entity_type":"CITY","reason":"x"}),
        ),
        (
            "zero entity id",
            json!({"action":"SUPPRESS","entity_type":"CITY","entity_id":0,"reason":"x"}),
        ),
        (
            "unknown entity",
            json!({"action":"SUPPRESS","entity_type":"CITY","entity_id":999999,"reason":"x"}),
        ),
        (
            "suppress target",
            json!({"action":"SUPPRESS","entity_type":"CITY","entity_id":fixture.pl_city,"target_id":fixture.de_city,"reason":"x"}),
        ),
        (
            "suppress conflict key",
            json!({"action":"SUPPRESS","entity_type":"CITY","entity_id":fixture.pl_city,"conflict_key":"k","reason":"x"}),
        ),
        (
            "merge missing target",
            json!({"action":"MERGE","entity_type":"CITY","entity_id":fixture.pl_city,"reason":"x"}),
        ),
        (
            "merge self",
            json!({"action":"MERGE","entity_type":"CITY","entity_id":fixture.pl_city,"target_id":fixture.pl_city,"reason":"x"}),
        ),
        (
            "merge unknown target",
            json!({"action":"MERGE","entity_type":"CITY","entity_id":fixture.pl_city,"target_id":999999,"reason":"x"}),
        ),
        (
            "merge target wrong type",
            json!({"action":"MERGE","entity_type":"CITY","entity_id":fixture.pl_city,"target_id":fixture.facility_a,"reason":"x"}),
        ),
        (
            "dismiss missing key",
            json!({"action":"DISMISS_CONFLICT","entity_type":"CONFLICT","reason":"x"}),
        ),
        (
            "dismiss with entity",
            json!({"action":"DISMISS_CONFLICT","entity_type":"CONFLICT","entity_id":1,"conflict_key":"k","reason":"x"}),
        ),
        (
            "empty reason",
            json!({"action":"SUPPRESS","entity_type":"CITY","entity_id":fixture.pl_city,"reason":"   "}),
        ),
        (
            "long reason",
            json!({"action":"SUPPRESS","entity_type":"CITY","entity_id":fixture.pl_city,"reason":"x".repeat(501)}),
        ),
    ];
    for (label, body) in invalid_bodies {
        let response = create_rule_via_api(&app, &jar, body).await;
        let status = response.status();
        let error = body_json(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{label}: {error}");
        assert!(error["error"]["code"].is_string(), "{label}: {error}");
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM network_curation_rules")
        .fetch_one(&state.db)
        .await
        .expect("count rules");
    assert_eq!(count, 0, "invalid requests must not insert rules");

    // Create a valid rule with a trimmed padded reason.
    let response = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "SUPPRESS",
            "entity_type": "FACILITY",
            "entity_id": fixture.facility_a,
            "reason": "  Critical infrastructure sensitivity  ",
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let rule = body_json(response).await;
    let rule_id = rule["id"].as_i64().expect("id");
    assert_eq!(rule["action"], "SUPPRESS");
    assert_eq!(rule["entity_type"], "FACILITY");
    assert_eq!(rule["entity_id"], fixture.facility_a);
    assert_eq!(rule["target_id"], Value::Null);
    assert_eq!(rule["conflict_key"], Value::Null);
    assert_eq!(rule["reason"], "Critical infrastructure sensitivity");
    assert_eq!(rule["actor_user_id"], admin_id.to_string());
    assert_eq!(rule["active"], true);
    assert!(rule["created_at"].is_string());
    assert!(rule["updated_at"].is_string());

    let audit: (String, String, Option<String>, Value) = sqlx::query_as(
        "SELECT action, target_type, target_id, detail FROM admin_audit_log
         WHERE action = 'NETWORK_CURATION_CREATE'
         ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&state.db)
    .await
    .expect("curation create audit row");
    assert_eq!(audit.0, "NETWORK_CURATION_CREATE");
    assert_eq!(audit.1, "network_curation_rules");
    assert_eq!(audit.2.as_deref(), Some(rule_id.to_string().as_str()));
    let detail = audit.3.to_string();
    for forbidden in ["Critical infrastructure", "password", "token", "secret"] {
        assert!(
            !detail.to_lowercase().contains(&forbidden.to_lowercase()),
            "{detail}"
        );
    }

    // Duplicate active rule -> 409 safe message.
    let duplicate = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "SUPPRESS",
            "entity_type": "FACILITY",
            "entity_id": fixture.facility_a,
            "reason": "duplicate",
        }),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let duplicate_body = body_json(duplicate).await;
    assert_eq!(
        duplicate_body["error"]["message"],
        "an active curation rule already exists"
    );
    assert!(
        !duplicate_body
            .to_string()
            .contains("network_curation_active_uq")
    );

    // Merge and dismiss validate and create.
    for body in [
        json!({
            "action": "MERGE",
            "entity_type": "ROUTE",
            "entity_id": fixture.route_a,
            "target_id": fixture.route_target,
            "reason": "Duplicate route",
        }),
        json!({
            "action": "APPROXIMATE",
            "entity_type": "LANDING",
            "entity_id": fixture.landing_a,
            "reason": "Sensitive landing",
        }),
        json!({
            "action": "DISMISS_CONFLICT",
            "entity_type": "CONFLICT",
            "conflict_key": "abc123def456",
            "reason": "Not a duplicate",
        }),
    ] {
        let response = create_rule_via_api(&app, &jar, body).await;
        assert_eq!(response.status(), StatusCode::CREATED);
    }

    // DELETE deactivates, audits, and 404s for inactive/missing ids.
    let response = send_json(
        &app,
        Method::DELETE,
        &format!("/api/admin/network/curation/{rule_id}"),
        &jar,
        ADMIN_IP,
        true,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let removed = body_json(response).await;
    assert_eq!(removed["id"], rule_id);
    assert_eq!(removed["active"], false);
    assert_eq!(removed["reason"], "Critical infrastructure sensitivity");

    let audit_remove: (String, String, Option<String>) = sqlx::query_as(
        "SELECT action, target_type, target_id FROM admin_audit_log
         WHERE action = 'NETWORK_CURATION_REMOVE'
         ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&state.db)
    .await
    .expect("curation remove audit row");
    assert_eq!(audit_remove.0, "NETWORK_CURATION_REMOVE");
    assert_eq!(audit_remove.1, "network_curation_rules");
    assert_eq!(
        audit_remove.2.as_deref(),
        Some(rule_id.to_string().as_str())
    );

    let second_delete = send_json(
        &app,
        Method::DELETE,
        &format!("/api/admin/network/curation/{rule_id}"),
        &jar,
        ADMIN_IP,
        true,
        None,
    )
    .await;
    assert_eq!(second_delete.status(), StatusCode::NOT_FOUND);
    let missing_delete = send_json(
        &app,
        Method::DELETE,
        "/api/admin/network/curation/999999",
        &jar,
        ADMIN_IP,
        true,
        None,
    )
    .await;
    assert_eq!(missing_delete.status(), StatusCode::NOT_FOUND);

    // Deactivated rule can be recreated.
    let recreated = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "SUPPRESS",
            "entity_type": "FACILITY",
            "entity_id": fixture.facility_a,
            "reason": "recreate",
        }),
    )
    .await;
    assert_eq!(recreated.status(), StatusCode::CREATED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn curation_applies_to_public_api_mvt_and_restores_after_removal(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-apply-admin", "admin password 123").await;
    let admin_id: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE username = 'network-apply-admin'")
            .fetch_one(&state.db)
            .await
            .expect("admin id");
    let reason = "SECRET_CURATION_REASON";

    // Baseline tiles and lists.
    let baseline_facs = tile_layers(&app, "network_facilities", 5, 21.02, 52.235, &jar).await;
    assert!(
        feature_with(
            mvt_layer(&baseline_facs, "network_facilities"),
            "name",
            "Data Center One"
        )
        .is_some()
    );

    // SUPPRESS facility_a: hidden from API, detail, and MVT.
    let suppress_id = insert_rule(
        &state.db,
        "SUPPRESS",
        "FACILITY",
        Some(fixture.facility_a),
        None,
        None,
        reason,
    )
    .await;
    let facilities = get_json(&app, "/api/infra/v1/network/facilities", &jar, ADMIN_IP).await;
    assert!(item_id(&facilities, fixture.facility_a).is_none());
    assert!(item_id(&facilities, fixture.facility_b).is_some());
    assert_no_curation_leak(&facilities, reason, admin_id);
    let (status, _) = get_error(
        &app,
        &format!("/api/infra/v1/network/facilities/{}", fixture.facility_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let suppressed_tile = tile_layers(&app, "network_facilities", 5, 21.02, 52.235, &jar).await;
    let facilities_layer = mvt_layer(&suppressed_tile, "network_facilities");
    assert!(
        feature_with(facilities_layer, "name", "Data Center One").is_none(),
        "suppressed facility must be absent from MVT"
    );
    assert!(feature_with(facilities_layer, "name", "data center one").is_some());

    // APPROXIMATE facility_target: API null coordinates and CITY precision,
    // detail matches, and MVT hides the exact point.
    let approx_id = insert_rule(
        &state.db,
        "APPROXIMATE",
        "FACILITY",
        Some(fixture.facility_target),
        None,
        None,
        reason,
    )
    .await;
    let facilities = get_json(&app, "/api/infra/v1/network/facilities", &jar, ADMIN_IP).await;
    let approx_facility =
        item_id(&facilities, fixture.facility_target).expect("facility target visible");
    assert_eq!(approx_facility["lat"], Value::Null);
    assert_eq!(approx_facility["lon"], Value::Null);
    assert_eq!(approx_facility["location_precision"], "CITY");
    assert_no_curation_leak(&facilities, reason, admin_id);
    let detail = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/facilities/{}",
            fixture.facility_target
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(detail["facility"]["lat"], Value::Null);
    assert_eq!(detail["facility"]["lon"], Value::Null);
    assert_eq!(detail["facility"]["location_precision"], "CITY");
    assert_no_curation_leak(&detail, reason, admin_id);
    let approx_tile = tile_layers(&app, "network_facilities", 5, 21.1, 52.26, &jar).await;
    let approx_layer = mvt_layer(&approx_tile, "network_facilities");
    assert!(
        feature_with(approx_layer, "name", "Target Data Center").is_none(),
        "approximate facility must hide exact geometry in MVT"
    );

    // APPROXIMATE landing_a.
    let landing_approx_id = insert_rule(
        &state.db,
        "APPROXIMATE",
        "LANDING",
        Some(fixture.landing_a),
        None,
        None,
        reason,
    )
    .await;
    let landings = get_json(&app, "/api/infra/v1/network/landings", &jar, ADMIN_IP).await;
    let landing = item_id(&landings, fixture.landing_a).expect("landing visible");
    assert_eq!(landing["lat"], Value::Null);
    assert_eq!(landing["lon"], Value::Null);
    assert_eq!(landing["location_precision"], "CITY");
    let landing_tile = tile_layers(&app, "network_landing_points", 5, 21.025, 52.231, &jar).await;
    assert!(
        feature_with(
            mvt_layer(&landing_tile, "network_landing_points"),
            "name",
            "Landing Alpha"
        )
        .is_none(),
        "approximate landing must hide exact geometry in MVT"
    );

    // APPROXIMATE city: API coordinates null and MVT hidden.
    let city_approx_id = insert_rule(
        &state.db,
        "APPROXIMATE",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        reason,
    )
    .await;
    let cities = get_json(&app, "/api/infra/v1/network/cities", &jar, ADMIN_IP).await;
    let city = item_id(&cities, fixture.pl_city).expect("city visible");
    assert_eq!(city["lat"], Value::Null);
    assert_eq!(city["lon"], Value::Null);
    let city_tile = tile_layers(&app, "network_cities", 5, 21.0122, 52.2297, &jar).await;
    assert!(
        feature_by_id(
            mvt_layer(&city_tile, "network_cities"),
            "city_id",
            fixture.pl_city
        )
        .is_none(),
        "approximate city must hide exact geometry in MVT"
    );

    // MERGE route_a -> route_target: source hidden, target values resolved.
    let merge_rule = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "MERGE",
            "entity_type": "ROUTE",
            "entity_id": fixture.route_a,
            "target_id": fixture.route_target,
            "reason": reason,
        }),
    )
    .await;
    assert_eq!(merge_rule.status(), StatusCode::CREATED);
    let merge_rule = body_json(merge_rule).await;
    let merge_id = merge_rule["id"].as_i64().expect("merge id");
    let routes = get_json(
        &app,
        "/api/infra/v1/network/routes?limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(item_id(&routes, fixture.route_a).is_none());
    assert!(item_id(&routes, fixture.route_b).is_some());
    assert!(item_id(&routes, fixture.route_target).is_some());
    assert_no_curation_leak(&routes, reason, admin_id);
    let resolved = get_json(
        &app,
        &format!("/api/infra/v1/network/routes/{}", fixture.route_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(resolved["route"]["id"], fixture.route_target);
    assert_eq!(resolved["route"]["name"], "Target Fiber");
    assert_no_curation_leak(&resolved, reason, admin_id);

    let route_tile = tile_layers(&app, "network_routes", 5, 21.0122, 52.2297, &jar).await;
    let route_layer = mvt_layer(&route_tile, "network_routes");
    assert!(
        feature_with(route_layer, "name", "North Fiber, \"A\"").is_none(),
        "merged source route must be absent from MVT"
    );
    assert!(feature_with(route_layer, "name", "Target Fiber").is_some());
    assert!(feature_with(route_layer, "name", "North Fiber A").is_some());

    // SUPPRESS ASN: hidden from ASN API and ASN-presence MVT.
    let asn_suppress_id = insert_rule(
        &state.db,
        "SUPPRESS",
        "ASN",
        Some(fixture.asn_a),
        None,
        None,
        reason,
    )
    .await;
    let asns = get_json(&app, "/api/infra/v1/network/asns", &jar, ADMIN_IP).await;
    assert!(
        !asns["items"]
            .as_array()
            .expect("asns")
            .iter()
            .any(|item| item["id"] == fixture.asn_a),
        "suppressed ASN must be absent from API"
    );
    let asn_tile = tile_layers(&app, "network_asn_presence", 5, 21.0122, 52.2297, &jar).await;
    if let Some(layer) = asn_tile
        .iter()
        .find(|layer| layer.name == "network_asn_presence")
    {
        assert!(
            feature_with(layer, "name", "Operator Alpha ASN").is_none(),
            "suppressed ASN must be absent from MVT"
        );
    }

    // Remove rules via DELETE; public API and MVT restored.
    for id in [
        suppress_id,
        approx_id,
        landing_approx_id,
        city_approx_id,
        merge_id,
        asn_suppress_id,
    ] {
        let response = send_json(
            &app,
            Method::DELETE,
            &format!("/api/admin/network/curation/{id}"),
            &jar,
            ADMIN_IP,
            true,
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "delete rule {id}");
    }
    let facilities = get_json(&app, "/api/infra/v1/network/facilities", &jar, ADMIN_IP).await;
    let restored = item_id(&facilities, fixture.facility_target).expect("restored facility");
    assert!(restored["lat"].as_f64().is_some());
    assert!(restored["lon"].as_f64().is_some());
    assert_eq!(restored["location_precision"], "EXACT_PUBLIC");
    assert!(item_id(&facilities, fixture.facility_a).is_some());
    let restored_tile = tile_layers(&app, "network_facilities", 5, 21.02, 52.235, &jar).await;
    assert!(
        feature_with(
            mvt_layer(&restored_tile, "network_facilities"),
            "name",
            "Data Center One"
        )
        .is_some()
    );
    let routes = get_json(
        &app,
        "/api/infra/v1/network/routes?limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(item_id(&routes, fixture.route_a).is_some());
    let resolved = get_json(
        &app,
        &format!("/api/infra/v1/network/routes/{}", fixture.route_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(resolved["route"]["id"], fixture.route_a);
    let cities = get_json(&app, "/api/infra/v1/network/cities", &jar, ADMIN_IP).await;
    let city = item_id(&cities, fixture.pl_city).expect("restored city");
    assert!(city["lat"].as_f64().is_some());
    let asns = get_json(&app, "/api/infra/v1/network/asns", &jar, ADMIN_IP).await;
    assert!(
        asns["items"]
            .as_array()
            .expect("asns")
            .iter()
            .any(|item| item["id"] == fixture.asn_a)
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn favorites_support_network_entity_types_with_isolation_and_validation(pool: PgPool) {
    let fixture: Fixture = seed(&pool).await;
    let (state, app, owner_jar, _owner_id) = logged_in_user(
        &pool,
        USER_IP,
        "network-fav-owner",
        "owner favorite password",
    )
    .await;
    let (_other_state, _other_app, other_jar, _) = logged_in_user(
        &pool,
        OTHER_IP,
        "network-fav-other",
        "other favorite password",
    )
    .await;

    let network_types: Vec<(&str, i64)> = vec![
        ("NETWORK_CITY", fixture.pl_city),
        ("NETWORK_ROUTE", fixture.route_a),
        ("NETWORK_IXP", fixture.ixp_a),
        ("NETWORK_ASN", fixture.asn_a),
        ("NETWORK_LANDING", fixture.landing_a),
        ("NETWORK_FACILITY", fixture.facility_a),
    ];

    for (entity_type, entity_id) in &network_types {
        let uri = format!("/api/v1/me/favorites/{entity_type}/{entity_id}");
        let response = send_json(&app, Method::PUT, &uri, &owner_jar, USER_IP, true, None).await;
        assert_eq!(response.status(), StatusCode::CREATED, "{entity_type}");
        let item = body_json(response).await;
        assert_eq!(item["entity_type"], *entity_type);
        assert_eq!(item["entity_key"], entity_id.to_string());
        assert!(
            item["label"]
                .as_str()
                .is_some_and(|label| !label.is_empty()),
            "{item}"
        );
        assert_eq!(item["available"], true, "{item}");
        assert_no_forbidden_keys(&item);

        let duplicate = send_json(&app, Method::PUT, &uri, &owner_jar, USER_IP, true, None).await;
        assert_eq!(
            duplicate.status(),
            StatusCode::OK,
            "{entity_type} duplicate"
        );
        let duplicate_body = body_json(duplicate).await;
        assert_eq!(duplicate_body["created_at"], item["created_at"]);
        assert_eq!(duplicate_body["label"], item["label"]);
    }

    let all = get_json(&app, "/api/v1/me/favorites", &owner_jar, USER_IP).await;
    assert_eq!(
        all["items"].as_array().expect("items").len(),
        network_types.len()
    );
    assert_no_forbidden_keys(&all);
    for (entity_type, entity_id) in &network_types {
        let filtered = get_json(
            &app,
            &format!("/api/v1/me/favorites?entity_type={entity_type}"),
            &owner_jar,
            USER_IP,
        )
        .await;
        let items = filtered["items"].as_array().expect("items");
        assert_eq!(items.len(), 1, "{entity_type}");
        assert_eq!(items[0]["entity_key"], entity_id.to_string());
    }

    // Isolation: another user sees none and cannot delete the owner's rows.
    let other_list = get_json(&app, "/api/v1/me/favorites", &other_jar, OTHER_IP).await;
    assert!(other_list["items"].as_array().expect("items").is_empty());
    let some_uri = format!("/api/v1/me/favorites/NETWORK_CITY/{}", fixture.pl_city);
    let other_delete = send_json(
        &app,
        Method::DELETE,
        &some_uri,
        &other_jar,
        OTHER_IP,
        true,
        None,
    )
    .await;
    assert_eq!(other_delete.status(), StatusCode::NO_CONTENT);
    let owner_list = get_json(&app, "/api/v1/me/favorites", &owner_jar, USER_IP).await;
    assert_eq!(
        owner_list["items"].as_array().expect("items").len(),
        network_types.len()
    );

    // Invalid type/key/missing entity validation.
    let invalid_type = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/me/favorites/NETWORK_COUNTRY/{}", fixture.pl_city),
        &owner_jar,
        USER_IP,
        true,
        None,
    )
    .await;
    assert_eq!(invalid_type.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body_json(invalid_type).await["error"]["code"],
        "invalid_entity_type"
    );
    let invalid_key = send_json(
        &app,
        Method::PUT,
        "/api/v1/me/favorites/NETWORK_CITY/not-a-number",
        &owner_jar,
        USER_IP,
        true,
        None,
    )
    .await;
    assert_eq!(invalid_key.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body_json(invalid_key).await["error"]["code"],
        "invalid_favorite_entity_key"
    );
    let missing = send_json(
        &app,
        Method::PUT,
        "/api/v1/me/favorites/NETWORK_CITY/999999",
        &owner_jar,
        USER_IP,
        true,
        None,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        body_json(missing).await["error"]["code"],
        "favorite_entity_not_found"
    );

    // Owner delete is idempotent and removes only that row.
    let delete = send_json(
        &app,
        Method::DELETE,
        &some_uri,
        &owner_jar,
        USER_IP,
        true,
        None,
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
    let after_delete = get_json(
        &app,
        "/api/v1/me/favorites?entity_type=NETWORK_CITY",
        &owner_jar,
        USER_IP,
    )
    .await;
    assert!(after_delete["items"].as_array().expect("items").is_empty());
    let delete_again = send_json(
        &app,
        Method::DELETE,
        &some_uri,
        &owner_jar,
        USER_IP,
        true,
        None,
    )
    .await;
    assert_eq!(delete_again.status(), StatusCode::NO_CONTENT);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_favorites")
        .fetch_one(&state.db)
        .await
        .expect("count favorites");
    assert_eq!(count, (network_types.len() - 1) as i64);
}

async fn deactivate_rule(pool: &PgPool, id: i64) {
    sqlx::query("UPDATE network_curation_rules SET active = false WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .expect("deactivate rule");
}

fn favorite_item<'a>(body: &'a Value, entity_type: &str, entity_key: &str) -> Option<&'a Value> {
    body["items"]
        .as_array()?
        .iter()
        .find(|item| item["entity_type"] == entity_type && item["entity_key"] == entity_key)
}

fn response_contains_id(body: &Value, id: i64) -> bool {
    body["items"]
        .as_array()
        .map(|items| items.iter().any(|item| item["id"].as_i64() == Some(id)))
        .unwrap_or(false)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_bbox_filter_hides_approximate_city_and_restores(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-bbox-curation",
        "admin password 123",
    )
    .await;
    let bbox_uri = "/api/infra/v1/network/cities?bbox=21.008,52.225,21.016,52.234";
    let baseline = get_json(&app, bbox_uri, &jar, ADMIN_IP).await;
    assert!(
        response_contains_id(&baseline, fixture.pl_city),
        "baseline bbox should include Warszawa: {baseline}"
    );

    let rule_id = insert_rule(
        &state.db,
        "APPROXIMATE",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "SECRET_APPROX_REASON",
    )
    .await;
    let hidden = get_json(&app, bbox_uri, &jar, ADMIN_IP).await;
    assert!(
        !response_contains_id(&hidden, fixture.pl_city),
        "approximate city must not be locatable via bbox: {hidden}"
    );
    assert!(!hidden.to_string().contains("SECRET_APPROX_REASON"));

    deactivate_rule(&state.db, rule_id).await;
    let restored = get_json(&app, bbox_uri, &jar, ADMIN_IP).await;
    assert!(response_contains_id(&restored, fixture.pl_city));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn graph_api_applies_route_city_and_landing_curation_and_restores(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-graph-curation",
        "admin password 123",
    )
    .await;
    let paths_uri = format!(
        "/api/infra/v1/network/graph/paths?from_city_id={}&to_city_id={}",
        fixture.pl_city, fixture.de_city
    );
    let route_failure_uri =
        |id: i64| format!("/api/infra/v1/network/graph/resilience?fail_route_id={id}");
    let city_failure_uri =
        |id: i64| format!("/api/infra/v1/network/graph/resilience?fail_city_id={id}");
    let landing_failure_uri =
        |id: i64| format!("/api/infra/v1/network/graph/resilience?fail_landing_id={id}");

    let baseline = get_json(&app, &paths_uri, &jar, ADMIN_IP).await;
    let baseline_paths = baseline["paths"].as_array().expect("paths");
    assert!(!baseline_paths.is_empty(), "{baseline}");
    assert!(baseline_paths.iter().any(|path| {
        path["segments"]
            .as_array()
            .expect("segments")
            .iter()
            .any(|segment| {
                segment["route_id"] == fixture.route_a && segment["geometry"].is_object()
            })
    }));

    // APPROXIMATE route hides exact geometry in path segments.
    let approx_route = insert_rule(
        &state.db,
        "APPROXIMATE",
        "ROUTE",
        Some(fixture.route_target),
        None,
        None,
        "route approx",
    )
    .await;
    let approx_paths = get_json(&app, &paths_uri, &jar, ADMIN_IP).await;
    let approx_segments: Vec<&Value> = approx_paths["paths"]
        .as_array()
        .expect("paths")
        .iter()
        .flat_map(|path| path["segments"].as_array().expect("segments"))
        .filter(|segment| segment["route_id"] == fixture.route_target)
        .collect();
    assert!(!approx_segments.is_empty(), "{approx_paths}");
    assert!(
        approx_segments
            .iter()
            .all(|segment| segment["geometry"] == Value::Null),
        "approximate route must return null geometry: {approx_paths}"
    );
    deactivate_rule(&state.db, approx_route).await;

    // SUPPRESS route removes it from paths and resilience lookup.
    let suppress_route = insert_rule(
        &state.db,
        "SUPPRESS",
        "ROUTE",
        Some(fixture.route_b),
        None,
        None,
        "route suppress",
    )
    .await;
    let suppressed_paths = get_json(&app, &paths_uri, &jar, ADMIN_IP).await;
    let raw = suppressed_paths.to_string();
    assert!(!raw.contains("North Fiber A"), "{raw}");
    assert!(
        suppressed_paths["paths"]
            .as_array()
            .expect("paths")
            .iter()
            .flat_map(|path| path["segments"].as_array().expect("segments"))
            .all(|segment| segment["route_id"] != fixture.route_b)
    );
    let (status, _) = get_error(&app, &route_failure_uri(fixture.route_b), &jar, ADMIN_IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    deactivate_rule(&state.db, suppress_route).await;

    // MERGE route redirects source id/name to target values.
    let merge_route = insert_rule(
        &state.db,
        "MERGE",
        "ROUTE",
        Some(fixture.route_a),
        Some(fixture.route_target),
        None,
        "route merge",
    )
    .await;
    let merged_paths = get_json(&app, &paths_uri, &jar, ADMIN_IP).await;
    let merged_segments: Vec<&Value> = merged_paths["paths"]
        .as_array()
        .expect("paths")
        .iter()
        .flat_map(|path| path["segments"].as_array().expect("segments"))
        .collect();
    assert!(
        merged_segments
            .iter()
            .all(|segment| segment["route_id"] != fixture.route_a
                && segment["route_name"] != "North Fiber, \"A\""),
        "{merged_paths}"
    );
    assert!(
        merged_segments
            .iter()
            .any(|segment| segment["route_name"] == "Target Fiber"),
        "{merged_paths}"
    );
    let merged_failure = get_json(&app, &route_failure_uri(fixture.route_a), &jar, ADMIN_IP).await;
    assert_eq!(
        merged_failure["removed"]["id_code"],
        fixture.route_target.to_string()
    );
    assert_eq!(merged_failure["removed"]["name"], "Target Fiber");
    deactivate_rule(&state.db, merge_route).await;

    // SUPPRESS city excludes it from graph endpoints.
    let suppress_city = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.de_city),
        None,
        None,
        "city suppress",
    )
    .await;
    let (status, _) = get_error(&app, &paths_uri, &jar, ADMIN_IP).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = get_error(&app, &city_failure_uri(fixture.de_city), &jar, ADMIN_IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    deactivate_rule(&state.db, suppress_city).await;

    // MERGE city resolves resilience target values.
    let merge_city = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "city merge",
    )
    .await;
    let merged_city_failure =
        get_json(&app, &city_failure_uri(fixture.pl_city), &jar, ADMIN_IP).await;
    assert_eq!(
        merged_city_failure["removed"]["id_code"],
        fixture.de_city.to_string()
    );
    assert_eq!(merged_city_failure["removed"]["name"], "Berlin");
    deactivate_rule(&state.db, merge_city).await;

    // SUPPRESS / MERGE landing and APPROXIMATE city behave consistently.
    let suppress_landing = insert_rule(
        &state.db,
        "SUPPRESS",
        "LANDING",
        Some(fixture.landing_a),
        None,
        None,
        "landing suppress",
    )
    .await;
    let (status, _) = get_error(
        &app,
        &landing_failure_uri(fixture.landing_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    deactivate_rule(&state.db, suppress_landing).await;

    let merge_landing = insert_rule(
        &state.db,
        "MERGE",
        "LANDING",
        Some(fixture.landing_a),
        Some(fixture.landing_target),
        None,
        "landing merge",
    )
    .await;
    let merged_landing_failure = get_json(
        &app,
        &landing_failure_uri(fixture.landing_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(
        merged_landing_failure["removed"]["id_code"],
        fixture.landing_target.to_string()
    );
    assert_eq!(merged_landing_failure["removed"]["name"], "Landing Target");
    deactivate_rule(&state.db, merge_landing).await;

    let approx_city = insert_rule(
        &state.db,
        "APPROXIMATE",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "city approx",
    )
    .await;
    let approx_city_paths = get_json(&app, &paths_uri, &jar, ADMIN_IP).await;
    assert!(
        !approx_city_paths["paths"]
            .as_array()
            .expect("paths")
            .is_empty(),
        "approximate city still participates in logical paths"
    );
    deactivate_rule(&state.db, approx_city).await;

    // Restored baseline after deactivating all rules.
    let restored = get_json(&app, &paths_uri, &jar, ADMIN_IP).await;
    assert!(
        restored["paths"]
            .as_array()
            .expect("paths")
            .iter()
            .any(|path| {
                path["segments"]
                    .as_array()
                    .expect("segments")
                    .iter()
                    .any(|segment| {
                        segment["route_id"] == fixture.route_a && segment["geometry"].is_object()
                    })
            })
    );
    let restored_failure =
        get_json(&app, &route_failure_uri(fixture.route_a), &jar, ADMIN_IP).await;
    assert_eq!(
        restored_failure["removed"]["id_code"],
        fixture.route_a.to_string()
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outages_and_bandwidth_apply_city_and_ixp_curation(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-outage-curation",
        "admin password 123",
    )
    .await;

    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', consent_required = false
         WHERE key IN ('CLOUDFLARE_RADAR', 'PCH_IXP_DIRECTORY', 'MLAB_NDT', 'PEERINGDB')",
    )
    .execute(&state.db)
    .await
    .expect("enable outage/bandwidth sources");

    let outage_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, city_id, ixp_id,
             severity, detected_at, active
         ) VALUES (
             'CLOUDFLARE_RADAR', 'test:curation:outage', 'Curation outage',
             'COUNTRY', 'PL', $1, $2, 'HIGH', now() - interval '1 hour', true
         ) RETURNING id",
    )
    .bind(fixture.pl_city)
    .bind(fixture.ixp_a)
    .fetch_one(&state.db)
    .await
    .expect("insert curation outage");

    sqlx::query(
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_id, ixp_external_id, metric, period_start, period_end,
             value, sample_kind, active
         ) VALUES (
             'PCH_IXP_DIRECTORY', $1, 'test:ixp:a', 'TRAFFIC_GBPS_AVG',
             current_date - 1, current_date, 123.456, 'PUBLIC_STATS', true
         )",
    )
    .bind(fixture.ixp_a)
    .execute(&state.db)
    .await
    .expect("insert curation ixp sample");

    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, city_id, city_name, operator_id,
             operator_key, operator_name, network_kind, period_start,
             period_end, sample_count, median_download_mbps, active
         ) VALUES (
             'MLAB_NDT', 'PL', $1, 'Warszawa', $2, 'asn:64500',
             'Operator Alpha', 'ALL', current_date - 30, current_date,
             200, 100.0, true
         )",
    )
    .bind(fixture.pl_city)
    .bind(fixture.operator_a)
    .execute(&state.db)
    .await
    .expect("insert curation performance sample");

    let outage_uri = "/api/infra/v1/network/outages";
    let analytics_uri = "/api/v1/analytics/network/outages";
    let ixp_traffic_uri = "/api/v1/analytics/network/ixp-traffic";
    let bandwidth_uri = "/api/v1/analytics/network/bandwidth?country=PL";

    let find_outage = |body: &Value| -> Value {
        body["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|item| item["id"] == outage_id)
            .unwrap_or_else(|| panic!("missing outage {outage_id}: {body}"))
            .clone()
    };
    let find_analytics_outage = |body: &Value| -> Value {
        body["outages"]
            .as_array()
            .expect("outages")
            .iter()
            .find(|item| item["id"] == outage_id)
            .unwrap_or_else(|| panic!("missing analytic outage {outage_id}: {body}"))
            .clone()
    };
    let find_sample = |body: &Value, key: &str| -> Value {
        body[key]
            .as_array()
            .unwrap_or_else(|| panic!("missing samples array {key}: {body}"))
            .iter()
            .find(|sample| sample["ixp_external_id"] == "test:ixp:a")
            .unwrap_or_else(|| panic!("missing sample: {body}"))
            .clone()
    };

    // Baseline relations are visible.
    let baseline_outage = find_outage(&get_json(&app, outage_uri, &jar, ADMIN_IP).await);
    assert_eq!(baseline_outage["city_id"], fixture.pl_city);
    assert_eq!(baseline_outage["city_name"], "Warszawa");
    assert_eq!(baseline_outage["ixp_id"], fixture.ixp_a);
    let baseline_analytics = get_json(&app, analytics_uri, &jar, ADMIN_IP).await;
    let analytic_outage = find_analytics_outage(&baseline_analytics);
    assert_eq!(analytic_outage["city_name"], "Warszawa");
    assert_eq!(analytic_outage["ixp_id"], fixture.ixp_a);
    let baseline_analytics_sample = find_sample(&baseline_analytics, "ixp_samples");
    assert_eq!(baseline_analytics_sample["ixp_id"], fixture.ixp_a);
    assert_eq!(baseline_analytics_sample["ixp_name"], "IXP Alpha");
    let baseline_traffic_sample = find_sample(
        &get_json(&app, ixp_traffic_uri, &jar, ADMIN_IP).await,
        "samples",
    );
    assert_eq!(baseline_traffic_sample["ixp_name"], "IXP Alpha");

    // SUPPRESS city and IXP hides names/relations.
    let suppress_city = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "outage city suppress",
    )
    .await;
    let suppress_ixp = insert_rule(
        &state.db,
        "SUPPRESS",
        "IXP",
        Some(fixture.ixp_a),
        None,
        None,
        "outage ixp suppress",
    )
    .await;
    let suppressed_outage = find_outage(&get_json(&app, outage_uri, &jar, ADMIN_IP).await);
    assert_eq!(suppressed_outage["city_id"], Value::Null);
    assert_eq!(suppressed_outage["city_name"], Value::Null);
    assert_eq!(suppressed_outage["ixp_id"], Value::Null);
    let suppressed_analytics = get_json(&app, analytics_uri, &jar, ADMIN_IP).await;
    let suppressed_analytic_outage = find_analytics_outage(&suppressed_analytics);
    assert_eq!(suppressed_analytic_outage["city_name"], Value::Null);
    assert_eq!(suppressed_analytic_outage["ixp_id"], Value::Null);
    let suppressed_analytic_sample = find_sample(&suppressed_analytics, "ixp_samples");
    assert_eq!(suppressed_analytic_sample["ixp_id"], Value::Null);
    assert_eq!(suppressed_analytic_sample["ixp_name"], Value::Null);
    let suppressed_traffic = get_json(&app, ixp_traffic_uri, &jar, ADMIN_IP).await;
    let suppressed_traffic_sample = find_sample(&suppressed_traffic, "samples");
    assert_eq!(suppressed_traffic_sample["ixp_name"], Value::Null);
    assert_eq!(suppressed_traffic_sample["ixp_id"], Value::Null);
    assert!(!suppressed_analytics.to_string().contains("Warszawa"));
    assert!(!suppressed_analytics.to_string().contains("IXP Alpha"));
    deactivate_rule(&state.db, suppress_city).await;
    deactivate_rule(&state.db, suppress_ixp).await;

    // Bandwidth: IXP/city/operator suppression and merge resolution.
    let bandwidth = get_json(&app, bandwidth_uri, &jar, ADMIN_IP).await;
    assert_eq!(bandwidth["declared_ixp"]["ixp_count"], 1);
    assert_eq!(
        bandwidth["declared_ixp"]["top_ixps"][0]["name"],
        "IXP Alpha"
    );
    assert_eq!(
        bandwidth["declared_ixp"]["top_ixps"][0]["city_name"],
        "Warszawa"
    );
    assert_eq!(bandwidth["measured"][0]["city_name"], "Warszawa");
    assert_eq!(bandwidth["measured"][0]["operator_name"], "Operator Alpha");

    let suppress_band_city = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "bandwidth city suppress",
    )
    .await;
    let suppress_band_operator = insert_rule(
        &state.db,
        "SUPPRESS",
        "OPERATOR",
        Some(fixture.operator_a),
        None,
        None,
        "bandwidth operator suppress",
    )
    .await;
    let suppressed_bandwidth = get_json(&app, bandwidth_uri, &jar, ADMIN_IP).await;
    assert_eq!(
        suppressed_bandwidth["declared_ixp"]["top_ixps"][0]["city_name"],
        Value::Null
    );
    assert_eq!(suppressed_bandwidth["measured"][0]["city_id"], Value::Null);
    assert_eq!(
        suppressed_bandwidth["measured"][0]["city_name"],
        Value::Null
    );
    assert_eq!(
        suppressed_bandwidth["measured"][0]["operator_id"],
        Value::Null
    );
    assert_eq!(
        suppressed_bandwidth["measured"][0]["operator_name"],
        Value::Null
    );
    let suppress_band_ixp = insert_rule(
        &state.db,
        "SUPPRESS",
        "IXP",
        Some(fixture.ixp_a),
        None,
        None,
        "bandwidth ixp suppress",
    )
    .await;
    let suppressed_ixp_bandwidth = get_json(&app, bandwidth_uri, &jar, ADMIN_IP).await;
    assert_eq!(suppressed_ixp_bandwidth["declared_ixp"]["ixp_count"], 0);
    assert_eq!(
        suppressed_ixp_bandwidth["declared_ixp"]["top_ixps"],
        json!([])
    );
    deactivate_rule(&state.db, suppress_band_city).await;
    deactivate_rule(&state.db, suppress_band_operator).await;
    deactivate_rule(&state.db, suppress_band_ixp).await;

    let merge_band_city = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "bandwidth city merge",
    )
    .await;
    let merge_band_operator = insert_rule(
        &state.db,
        "MERGE",
        "OPERATOR",
        Some(fixture.operator_a),
        Some(fixture.operator_target),
        None,
        "bandwidth operator merge",
    )
    .await;
    let merged_bandwidth = get_json(&app, bandwidth_uri, &jar, ADMIN_IP).await;
    assert_eq!(
        merged_bandwidth["declared_ixp"]["top_ixps"][0]["city_name"],
        "Berlin"
    );
    assert_eq!(merged_bandwidth["measured"][0]["city_id"], fixture.de_city);
    assert_eq!(merged_bandwidth["measured"][0]["city_name"], "Berlin");
    assert_eq!(
        merged_bandwidth["measured"][0]["operator_id"],
        fixture.operator_target
    );
    assert_eq!(
        merged_bandwidth["measured"][0]["operator_name"],
        "Operator Target"
    );
    deactivate_rule(&state.db, merge_band_city).await;
    deactivate_rule(&state.db, merge_band_operator).await;

    // Outage merge resolves target city/IXP relations.
    let merge_outage_city = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "outage city merge",
    )
    .await;
    let merge_outage_ixp = insert_rule(
        &state.db,
        "MERGE",
        "IXP",
        Some(fixture.ixp_a),
        Some(fixture.ixp_target),
        None,
        "outage ixp merge",
    )
    .await;
    let merged_outage = find_outage(&get_json(&app, outage_uri, &jar, ADMIN_IP).await);
    assert_eq!(merged_outage["city_id"], fixture.de_city);
    assert_eq!(merged_outage["city_name"], "Berlin");
    assert_eq!(merged_outage["ixp_id"], fixture.ixp_target);
    let merged_analytics = get_json(&app, analytics_uri, &jar, ADMIN_IP).await;
    let merged_sample = find_sample(&merged_analytics, "ixp_samples");
    assert_eq!(merged_sample["ixp_id"], fixture.ixp_target);
    assert_eq!(merged_sample["ixp_name"], "IXP Target");
    deactivate_rule(&state.db, merge_outage_city).await;
    deactivate_rule(&state.db, merge_outage_ixp).await;

    let restored_outage = find_outage(&get_json(&app, outage_uri, &jar, ADMIN_IP).await);
    assert_eq!(restored_outage["city_name"], "Warszawa");
    assert_eq!(restored_outage["ixp_id"], fixture.ixp_a);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_prefix_peering_and_analytics_apply_asn_curation(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-routing-curation",
        "admin password 123",
    )
    .await;

    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status, source_key,
             observed_at, active
         ) VALUES
             ('198.51.101.0/24', 4, 64500, $1, 'UNKNOWN', 'ROUTEVIEWS', '2026-01-01', true),
             ('198.51.102.0/24', 4, 64501, $2, 'UNKNOWN', 'ROUTEVIEWS', '2026-01-02', true)",
    )
    .bind(fixture.asn_a)
    .bind(fixture.asn_target)
    .execute(&state.db)
    .await
    .expect("insert prefixes");

    sqlx::query(
        "INSERT INTO network_peering_edges (
             from_asn_id, to_asn_id, relationship, source_key, observed_at,
             collectors_count, active
         ) VALUES ($1, $2, 'UPSTREAM', 'ROUTEVIEWS', '2026-01-03', 2, true)",
    )
    .bind(fixture.asn_a)
    .bind(fixture.asn_target)
    .execute(&state.db)
    .await
    .expect("insert peering edge");

    let prefixes_uri = "/api/infra/v1/network/prefixes";
    let peering_uri = "/api/infra/v1/network/peering";
    let analytics_uri = "/api/v1/analytics/network/routing";

    let prefix_item = |body: &Value, prefix: &str| -> Value {
        body["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|item| item["prefix"] == prefix)
            .unwrap_or_else(|| panic!("missing prefix {prefix}: {body}"))
            .clone()
    };
    let baseline_prefix = prefix_item(
        &get_json(&app, prefixes_uri, &jar, ADMIN_IP).await,
        "198.51.101.0/24",
    );
    assert_eq!(baseline_prefix["origin_name"], "Operator Alpha ASN");
    let baseline_peering = get_json(&app, peering_uri, &jar, ADMIN_IP).await;
    assert_eq!(baseline_peering["total"], 1);
    assert_eq!(
        baseline_peering["items"][0]["from_name"],
        "Operator Alpha ASN"
    );
    let baseline_analytics = get_json(&app, analytics_uri, &jar, ADMIN_IP).await;
    assert_eq!(baseline_analytics["totals"]["asns"], 2);
    assert_eq!(baseline_analytics["totals"]["edges"], 1);

    let suppress_asn = insert_rule(
        &state.db,
        "SUPPRESS",
        "ASN",
        Some(fixture.asn_a),
        None,
        None,
        "asn suppress",
    )
    .await;
    let suppressed_prefix = prefix_item(
        &get_json(&app, prefixes_uri, &jar, ADMIN_IP).await,
        "198.51.101.0/24",
    );
    assert_eq!(suppressed_prefix["origin_name"], Value::Null);
    let suppressed_peering = get_json(&app, peering_uri, &jar, ADMIN_IP).await;
    assert_eq!(suppressed_peering["total"], 0);
    assert!(
        !suppressed_peering
            .to_string()
            .contains("Operator Alpha ASN")
    );
    let suppressed_analytics = get_json(&app, analytics_uri, &jar, ADMIN_IP).await;
    assert_eq!(suppressed_analytics["totals"]["asns"], 1);
    assert_eq!(suppressed_analytics["totals"]["edges"], 0);
    assert_eq!(suppressed_analytics["totals"]["peering_edges"], 0);
    deactivate_rule(&state.db, suppress_asn).await;

    let merge_asn = insert_rule(
        &state.db,
        "MERGE",
        "ASN",
        Some(fixture.asn_a),
        Some(fixture.asn_target),
        None,
        "asn merge",
    )
    .await;
    let merged_prefix = prefix_item(
        &get_json(&app, prefixes_uri, &jar, ADMIN_IP).await,
        "198.51.101.0/24",
    );
    assert_eq!(merged_prefix["origin_name"], "Operator Target ASN");
    assert_eq!(merged_prefix["origin_asn"], 64501);
    let merged_asns = get_json(&app, "/api/infra/v1/network/asns", &jar, ADMIN_IP).await;
    let asns: Vec<i64> = merged_asns["items"]
        .as_array()
        .expect("asns")
        .iter()
        .map(|item| item["asn"].as_i64().expect("asn"))
        .collect();
    assert_eq!(asns, vec![64501]);
    let merged_analytics = get_json(&app, analytics_uri, &jar, ADMIN_IP).await;
    assert_eq!(merged_analytics["totals"]["asns"], 1);
    deactivate_rule(&state.db, merge_asn).await;

    let restored_prefix = prefix_item(
        &get_json(&app, prefixes_uri, &jar, ADMIN_IP).await,
        "198.51.101.0/24",
    );
    assert_eq!(restored_prefix["origin_name"], "Operator Alpha ASN");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn analytics_totals_exclude_suppressed_and_merged_entities(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-analytics-curation",
        "admin password 123",
    )
    .await;

    let baseline = get_json(&app, "/api/v1/analytics/network", &jar, ADMIN_IP).await;
    assert_eq!(baseline["totals"]["cities"], 3);
    assert_eq!(baseline["totals"]["facilities"], 3);
    assert_eq!(baseline["totals"]["ixps"], 2);
    assert_eq!(baseline["totals"]["operators"], 2);
    assert_eq!(baseline["totals"]["ixp_members"], 1);
    assert_eq!(baseline["totals"]["declared_ixp_speed_mbps"], 100000);
    let baseline_backbone =
        get_json(&app, "/api/v1/analytics/network/backbone", &jar, ADMIN_IP).await;
    assert_eq!(baseline_backbone["totals"]["routes"], 3);
    assert_eq!(baseline_backbone["totals"]["landing_points"], 2);
    assert_eq!(baseline_backbone["totals"]["segments"], 3);

    let mut rule_ids = Vec::new();
    for (entity_type, id) in [
        ("CITY", fixture.dup_city),
        ("FACILITY", fixture.facility_a),
        ("IXP", fixture.ixp_a),
        ("OPERATOR", fixture.operator_a),
        ("ROUTE", fixture.route_a),
        ("LANDING", fixture.landing_a),
    ] {
        rule_ids.push(
            insert_rule(
                &state.db,
                "SUPPRESS",
                entity_type,
                Some(id),
                None,
                None,
                "analytics suppress",
            )
            .await,
        );
    }

    let suppressed = get_json(&app, "/api/v1/analytics/network", &jar, ADMIN_IP).await;
    assert_eq!(suppressed["totals"]["cities"], 2);
    assert_eq!(suppressed["totals"]["facilities"], 2);
    assert_eq!(suppressed["totals"]["ixps"], 1);
    assert_eq!(suppressed["totals"]["operators"], 1);
    assert_eq!(suppressed["totals"]["ixp_members"], 0);
    assert_eq!(suppressed["totals"]["declared_ixp_speed_mbps"], 0);
    assert!(
        !suppressed["top_cities"]
            .as_array()
            .expect("top cities")
            .iter()
            .any(|city| city["id"] == fixture.dup_city)
    );
    let pl_country = suppressed["by_country"]
        .as_array()
        .expect("by_country")
        .iter()
        .find(|row| row["country_code"] == "PL")
        .expect("PL row");
    assert_eq!(pl_country["cities"], 1);
    assert_eq!(pl_country["facilities"], 2);
    assert_eq!(pl_country["ixps"], 1);
    assert_eq!(pl_country["operators"], 1);

    let suppressed_backbone =
        get_json(&app, "/api/v1/analytics/network/backbone", &jar, ADMIN_IP).await;
    assert_eq!(suppressed_backbone["totals"]["routes"], 2);
    assert_eq!(suppressed_backbone["totals"]["landing_points"], 1);
    assert_eq!(suppressed_backbone["totals"]["segments"], 2);

    for id in rule_ids {
        deactivate_rule(&state.db, id).await;
    }
    let restored = get_json(&app, "/api/v1/analytics/network", &jar, ADMIN_IP).await;
    assert_eq!(restored["totals"]["cities"], 3);
    assert_eq!(restored["totals"]["facilities"], 3);
    assert_eq!(restored["totals"]["ixps"], 2);
    assert_eq!(restored["totals"]["operators"], 2);
    let restored_backbone =
        get_json(&app, "/api/v1/analytics/network/backbone", &jar, ADMIN_IP).await;
    assert_eq!(restored_backbone["totals"]["routes"], 3);
    assert_eq!(restored_backbone["totals"]["landing_points"], 2);

    // MERGE hides the source and retains the visible target consistently.
    let mut merge_ids = Vec::new();
    for (entity_type, id, target) in [
        ("CITY", fixture.dup_city, fixture.pl_city),
        ("FACILITY", fixture.facility_a, fixture.facility_target),
        ("IXP", fixture.ixp_a, fixture.ixp_target),
        ("OPERATOR", fixture.operator_a, fixture.operator_target),
        ("ROUTE", fixture.route_a, fixture.route_target),
        ("LANDING", fixture.landing_a, fixture.landing_target),
    ] {
        merge_ids.push(
            insert_rule(
                &state.db,
                "MERGE",
                entity_type,
                Some(id),
                Some(target),
                None,
                "analytics merge",
            )
            .await,
        );
    }
    let merged = get_json(&app, "/api/v1/analytics/network", &jar, ADMIN_IP).await;
    assert_eq!(merged["totals"]["cities"], 2);
    assert_eq!(merged["totals"]["facilities"], 2);
    assert_eq!(merged["totals"]["ixps"], 1);
    assert_eq!(merged["totals"]["operators"], 1);
    assert_eq!(merged["totals"]["ixp_members"], 0);
    assert!(
        !merged["top_cities"]
            .as_array()
            .expect("top cities")
            .iter()
            .any(|city| city["id"] == fixture.dup_city)
    );
    let merged_pl = merged["by_country"]
        .as_array()
        .expect("by_country")
        .iter()
        .find(|row| row["country_code"] == "PL")
        .expect("PL merged row");
    assert_eq!(merged_pl["cities"], 1);
    assert_eq!(merged_pl["facilities"], 2);
    assert_eq!(merged_pl["ixps"], 1);
    assert_eq!(merged_pl["operators"], 1);
    let merged_backbone =
        get_json(&app, "/api/v1/analytics/network/backbone", &jar, ADMIN_IP).await;
    assert_eq!(merged_backbone["totals"]["routes"], 2);
    assert_eq!(merged_backbone["totals"]["landing_points"], 1);
    assert_eq!(merged_backbone["totals"]["segments"], 2);
    for id in merge_ids {
        deactivate_rule(&state.db, id).await;
    }
    let restored_after_merge = get_json(&app, "/api/v1/analytics/network", &jar, ADMIN_IP).await;
    assert_eq!(restored_after_merge["totals"]["cities"], 3);
    assert_eq!(restored_after_merge["totals"]["facilities"], 3);
    assert_eq!(restored_after_merge["totals"]["ixps"], 2);
    assert_eq!(restored_after_merge["totals"]["operators"], 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn favorites_apply_curation_and_source_gating_to_add_and_projection(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar, _) = logged_in_user(
        &pool,
        USER_IP,
        "network-fav-gate-user",
        "favorite gate password",
    )
    .await;

    let facility_uri = format!(
        "/api/v1/me/favorites/NETWORK_FACILITY/{}",
        fixture.facility_a
    );
    let route_uri = format!("/api/v1/me/favorites/NETWORK_ROUTE/{}", fixture.route_a);
    let route_b_uri = format!("/api/v1/me/favorites/NETWORK_ROUTE/{}", fixture.route_b);
    let response = send_json(&app, Method::PUT, &facility_uri, &jar, USER_IP, true, None).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = send_json(&app, Method::PUT, &route_uri, &jar, USER_IP, true, None).await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let suppress_id = insert_rule(
        &state.db,
        "SUPPRESS",
        "FACILITY",
        Some(fixture.facility_a),
        None,
        None,
        "fav suppress",
    )
    .await;
    let blocked = send_json(&app, Method::PUT, &facility_uri, &jar, USER_IP, true, None).await;
    assert_eq!(blocked.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        body_json(blocked).await["error"]["code"],
        "favorite_entity_not_found"
    );
    let list = get_json(
        &app,
        "/api/v1/me/favorites?entity_type=NETWORK_FACILITY",
        &jar,
        USER_IP,
    )
    .await;
    let item = favorite_item(&list, "NETWORK_FACILITY", &fixture.facility_a.to_string())
        .expect("stale favorite row remains");
    assert_eq!(item["available"], false);
    assert_eq!(item["label"], Value::Null);
    assert_eq!(item["subtitle"], Value::Null);
    deactivate_rule(&state.db, suppress_id).await;
    let restored = get_json(
        &app,
        "/api/v1/me/favorites?entity_type=NETWORK_FACILITY",
        &jar,
        USER_IP,
    )
    .await;
    let item = favorite_item(
        &restored,
        "NETWORK_FACILITY",
        &fixture.facility_a.to_string(),
    )
    .expect("favorite restored");
    assert_eq!(item["available"], true);
    assert_eq!(item["label"], "Data Center One");

    // Source gate hides existing network favorite and blocks guessed IDs.
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OSM'")
        .execute(&state.db)
        .await
        .expect("disable OSM");
    let list = get_json(
        &app,
        "/api/v1/me/favorites?entity_type=NETWORK_ROUTE",
        &jar,
        USER_IP,
    )
    .await;
    let item = favorite_item(&list, "NETWORK_ROUTE", &fixture.route_a.to_string())
        .expect("gated favorite row remains");
    assert_eq!(item["available"], false);
    assert_eq!(item["label"], Value::Null);
    let blocked = send_json(&app, Method::PUT, &route_b_uri, &jar, USER_IP, true, None).await;
    assert_eq!(blocked.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        body_json(blocked).await["error"]["code"],
        "favorite_entity_not_found"
    );
    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'OSM'")
        .execute(&state.db)
        .await
        .expect("re-enable OSM");
    let restored_route = send_json(&app, Method::PUT, &route_uri, &jar, USER_IP, true, None).await;
    assert_eq!(restored_route.status(), StatusCode::OK);
    let item = body_json(restored_route).await;
    assert_eq!(item["available"], true);
    assert_eq!(item["label"], "North Fiber, \"A\"");

    // MERGE source is hidden from favorite add/projection; target stays usable.
    let merge_id = insert_rule(
        &state.db,
        "MERGE",
        "ROUTE",
        Some(fixture.route_a),
        Some(fixture.route_target),
        None,
        "fav merge",
    )
    .await;
    let list = get_json(
        &app,
        "/api/v1/me/favorites?entity_type=NETWORK_ROUTE",
        &jar,
        USER_IP,
    )
    .await;
    let item = favorite_item(&list, "NETWORK_ROUTE", &fixture.route_a.to_string())
        .expect("merged favorite row remains");
    assert_eq!(item["available"], false);
    assert_eq!(item["label"], Value::Null);
    let blocked = send_json(&app, Method::PUT, &route_uri, &jar, USER_IP, true, None).await;
    assert_eq!(blocked.status(), StatusCode::NOT_FOUND);
    let target_uri = format!(
        "/api/v1/me/favorites/NETWORK_ROUTE/{}",
        fixture.route_target
    );
    let target = send_json(&app, Method::PUT, &target_uri, &jar, USER_IP, true, None).await;
    assert_eq!(target.status(), StatusCode::CREATED);
    deactivate_rule(&state.db, merge_id).await;
    let restored = send_json(&app, Method::PUT, &route_uri, &jar, USER_IP, true, None).await;
    assert_eq!(restored.status(), StatusCode::OK);
    assert_eq!(body_json(restored).await["label"], "North Fiber, \"A\"");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_merge_chain_counts_detail_filters_and_analytics(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-routing-merge-r2",
        "admin password 123",
    )
    .await;

    // Link asn_a to operator_a/ixp_a/city pl via fixture; add prefixes, peering edge,
    // and observation referencing asn_a.
    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status, source_key,
             observed_at, active
         ) VALUES
             ('198.51.121.0/24', 4, 64500, $1, 'UNKNOWN', 'ROUTEVIEWS', '2026-01-01', true),
             ('198.51.122.0/24', 4, 64501, $2, 'UNKNOWN', 'ROUTEVIEWS', '2026-01-02', true)",
    )
    .bind(fixture.asn_a)
    .bind(fixture.asn_target)
    .execute(&state.db)
    .await
    .expect("insert curation prefixes");

    sqlx::query(
        "INSERT INTO network_peering_edges (
             from_asn_id, to_asn_id, relationship, source_key, observed_at,
             collectors_count, active
         ) VALUES ($1, $2, 'UPSTREAM', 'ROUTEVIEWS', '2026-01-03', 2, true)",
    )
    .bind(fixture.asn_a)
    .bind(fixture.asn_target)
    .execute(&state.db)
    .await
    .expect("insert curation peering edge");

    sqlx::query(
        "INSERT INTO network_peering_edges (
             from_asn_id, to_asn_id, relationship, source_key, observed_at,
             collectors_count, active
         ) VALUES ($1, $2, 'PEER', 'OSM', '2026-03-01', 1, true)",
    )
    .bind(fixture.asn_a)
    .bind(fixture.asn_target)
    .execute(&state.db)
    .await
    .expect("insert merged-source peering edge");

    sqlx::query(
        "INSERT INTO network_routing_observations (
             source_key, collector, peer_asn, prefix, as_path, origin_asn,
             observed_at, active
         ) VALUES (
             'ROUTEVIEWS', 'test-collector', 64501, '198.51.121.0/24',
             ARRAY[64501, 64500]::bigint[], 64500, '2026-01-04T00:00:00Z', true
         )",
    )
    .execute(&state.db)
    .await
    .expect("insert curation observation");

    // Baseline summary/detail/analytics.
    let baseline_list = get_json(&app, "/api/infra/v1/network/asns", &jar, ADMIN_IP).await;
    let alpha = baseline_list["items"]
        .as_array()
        .expect("asns")
        .iter()
        .find(|item| item["asn"] == 64500)
        .expect("asn alpha");
    assert_eq!(alpha["ixp_count"], 1);
    assert_eq!(alpha["city_count"], 1);
    assert_eq!(alpha["prefix_count_v4"], 1);
    let baseline_detail = get_json(&app, "/api/infra/v1/network/asns/64500", &jar, ADMIN_IP).await;
    assert_eq!(baseline_detail["ixps"][0]["city_name"], "Warszawa");
    assert_eq!(
        baseline_detail["ixps"][0]["city_name"].as_str(),
        Some("Warszawa")
    );

    // Hidden IXP/city/operator are excluded from summary counts and presence.
    let suppress_ixp = insert_rule(
        &state.db,
        "SUPPRESS",
        "IXP",
        Some(fixture.ixp_a),
        None,
        None,
        "routing ixp suppress",
    )
    .await;
    let suppress_city = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "routing city suppress",
    )
    .await;
    let hidden_list = get_json(&app, "/api/infra/v1/network/asns", &jar, ADMIN_IP).await;
    let hidden_alpha = hidden_list["items"]
        .as_array()
        .expect("asns")
        .iter()
        .find(|item| item["asn"] == 64500)
        .expect("asn alpha");
    assert_eq!(hidden_alpha["ixp_count"], 0);
    assert_eq!(hidden_alpha["city_count"], 0);
    let hidden_detail = get_json(&app, "/api/infra/v1/network/asns/64500", &jar, ADMIN_IP).await;
    assert!(hidden_detail["ixps"].as_array().expect("ixps").is_empty());
    deactivate_rule(&state.db, suppress_ixp).await;
    deactivate_rule(&state.db, suppress_city).await;

    // City suppression without IXP suppression hides denormalized city fallback.
    let suppress_city_only = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "routing city only suppress",
    )
    .await;
    let city_hidden_detail =
        get_json(&app, "/api/infra/v1/network/asns/64500", &jar, ADMIN_IP).await;
    let ixps = city_hidden_detail["ixps"].as_array().expect("ixps");
    assert_eq!(ixps.len(), 1, "{city_hidden_detail}");
    assert_eq!(ixps[0]["city_name"], Value::Null);
    assert!(!city_hidden_detail.to_string().contains("Warszawa"));
    deactivate_rule(&state.db, suppress_city_only).await;

    // Operator merge resolves operator_id/name on ASN summary.
    let merge_operator = insert_rule(
        &state.db,
        "MERGE",
        "OPERATOR",
        Some(fixture.operator_a),
        Some(fixture.operator_target),
        None,
        "routing operator merge",
    )
    .await;
    let op_merged_list = get_json(&app, "/api/infra/v1/network/asns", &jar, ADMIN_IP).await;
    let op_merged_alpha = op_merged_list["items"]
        .as_array()
        .expect("asns")
        .iter()
        .find(|item| item["asn"] == 64500)
        .expect("asn alpha");
    assert_eq!(op_merged_alpha["operator_id"], fixture.operator_target);
    assert_eq!(op_merged_alpha["operator_name"], "Operator Target");
    deactivate_rule(&state.db, merge_operator).await;

    // Operator suppression hides operator metadata.
    let suppress_operator = insert_rule(
        &state.db,
        "SUPPRESS",
        "OPERATOR",
        Some(fixture.operator_a),
        None,
        None,
        "routing operator suppress",
    )
    .await;
    let op_hidden_list = get_json(&app, "/api/infra/v1/network/asns", &jar, ADMIN_IP).await;
    let op_hidden_alpha = op_hidden_list["items"]
        .as_array()
        .expect("asns")
        .iter()
        .find(|item| item["asn"] == 64500)
        .expect("asn alpha");
    assert_eq!(op_hidden_alpha["operator_id"], Value::Null);
    assert_eq!(op_hidden_alpha["operator_name"], Value::Null);
    deactivate_rule(&state.db, suppress_operator).await;

    // MERGE ASN source->target: target inherits source prefixes, target filter
    // and detail include source prefixes, and analytics keeps country attribution.
    let merge_asn = insert_rule(
        &state.db,
        "MERGE",
        "ASN",
        Some(fixture.asn_a),
        Some(fixture.asn_target),
        None,
        "routing asn merge",
    )
    .await;
    let merged_list = get_json(&app, "/api/infra/v1/network/asns", &jar, ADMIN_IP).await;
    let merged_target = merged_list["items"]
        .as_array()
        .expect("asns")
        .iter()
        .find(|item| item["asn"] == 64501)
        .expect("asn target");
    assert_eq!(merged_target["prefix_count_v4"], 2, "{merged_list}");
    assert_eq!(
        merged_target["observed_at"], "2026-03-01",
        "{merged_target}"
    );
    assert!(
        merged_target["sources"]
            .as_array()
            .expect("sources")
            .iter()
            .any(|source| source == "OSM"),
        "merged-source peering source must be inherited: {merged_target}"
    );
    assert!(
        merged_list["items"]
            .as_array()
            .expect("asns")
            .iter()
            .all(|item| item["asn"] != 64500)
    );

    let by_target = get_json(
        &app,
        "/api/infra/v1/network/prefixes?origin_asn=64501",
        &jar,
        ADMIN_IP,
    )
    .await;
    let prefixes: Vec<&str> = by_target["items"]
        .as_array()
        .expect("prefixes")
        .iter()
        .map(|item| item["prefix"].as_str().expect("prefix"))
        .collect();
    assert!(prefixes.contains(&"198.51.121.0/24"), "{by_target}");
    assert!(prefixes.contains(&"198.51.122.0/24"), "{by_target}");
    assert!(
        by_target["items"]
            .as_array()
            .expect("prefixes")
            .iter()
            .all(|item| item["origin_asn"] == 64501)
    );

    let by_source = get_json(
        &app,
        "/api/infra/v1/network/prefixes?origin_asn=64500",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(by_source["total"], 0, "{by_source}");

    let target_detail = get_json(&app, "/api/infra/v1/network/asns/64501", &jar, ADMIN_IP).await;
    let detail_prefixes: Vec<&str> = target_detail["prefixes"]
        .as_array()
        .expect("prefixes")
        .iter()
        .map(|item| item["prefix"].as_str().expect("prefix"))
        .collect();
    assert!(
        detail_prefixes.contains(&"198.51.121.0/24"),
        "{target_detail}"
    );
    assert!(
        detail_prefixes.contains(&"198.51.122.0/24"),
        "{target_detail}"
    );

    let analytics = get_json(
        &app,
        "/api/v1/analytics/network/routing?country=PL",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(analytics["totals"]["prefixes_v4"], 2, "{analytics}");
    assert_eq!(analytics["totals"]["observations"], 1, "{analytics}");
    let pl = analytics["by_country"]
        .as_array()
        .expect("by_country")
        .iter()
        .find(|row| row["country_code"] == "PL")
        .expect("PL analytics row");
    assert_eq!(pl["prefixes_v4"], 2);
    assert_eq!(pl["observations"], 1);
    let routeviews = analytics["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .find(|row| row["source_key"] == "ROUTEVIEWS")
        .expect("ROUTEVIEWS row");
    assert_eq!(routeviews["prefixes"], 2);
    assert_eq!(routeviews["observations"], 1);
    deactivate_rule(&state.db, merge_asn).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bandwidth_city_filter_resolves_merge_without_source_oracle(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-bandwidth-filter-r2",
        "admin password 123",
    )
    .await;
    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'approved', consent_required = false
         WHERE key = 'MLAB_NDT'",
    )
    .execute(&state.db)
    .await
    .expect("enable MLAB_NDT");
    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, city_id, city_name, operator_id,
             operator_key, operator_name, network_kind, period_start,
             period_end, sample_count, median_download_mbps, active
         ) VALUES (
             'MLAB_NDT', 'PL', $1, 'Warszawa', $2, 'asn:64500',
             'Operator Alpha', 'ALL', current_date - 30, current_date,
             200, 100.0, true
         )",
    )
    .bind(fixture.pl_city)
    .bind(fixture.operator_a)
    .execute(&state.db)
    .await
    .expect("insert bandwidth sample");

    let merge_city = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "bandwidth city merge filter",
    )
    .await;
    let target_uri = format!(
        "/api/v1/analytics/network/bandwidth?country=PL&city_id={}",
        fixture.de_city
    );
    let target_filtered = get_json(&app, &target_uri, &jar, ADMIN_IP).await;
    let measured = target_filtered["measured"].as_array().expect("measured");
    assert_eq!(measured.len(), 1, "{target_filtered}");
    assert_eq!(measured[0]["city_id"], fixture.de_city);
    assert_eq!(measured[0]["city_name"], "Berlin");

    let source_uri = format!(
        "/api/v1/analytics/network/bandwidth?country=PL&city_id={}",
        fixture.pl_city
    );
    let source_filtered = get_json(&app, &source_uri, &jar, ADMIN_IP).await;
    assert!(
        source_filtered["measured"]
            .as_array()
            .expect("measured")
            .is_empty(),
        "merged source id must not act as filter oracle: {source_filtered}"
    );
    deactivate_rule(&state.db, merge_city).await;

    let suppress_city = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "bandwidth city suppress filter",
    )
    .await;
    let suppressed_filtered = get_json(&app, &source_uri, &jar, ADMIN_IP).await;
    assert!(
        suppressed_filtered["measured"]
            .as_array()
            .expect("measured")
            .is_empty(),
        "suppressed city id must not match: {suppressed_filtered}"
    );
    deactivate_rule(&state.db, suppress_city).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn curation_rejects_merge_chains_cycles_and_second_merge(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-merge-invariant-r2",
        "admin password 123",
    )
    .await;
    let first = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "MERGE",
            "entity_type": "ROUTE",
            "entity_id": fixture.route_a,
            "target_id": fixture.route_target,
            "reason": "merge first",
        }),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let first_rule = body_json(first).await;
    let first_id = first_rule["id"].as_i64().expect("rule id");

    for (label, entity_id, target_id) in [
        ("chain target->other", fixture.route_target, fixture.route_b),
        ("cycle back to source", fixture.route_b, fixture.route_a),
        (
            "second merge from same source",
            fixture.route_a,
            fixture.route_b,
        ),
        (
            "merge into already-merged target",
            fixture.route_target,
            fixture.route_b,
        ),
    ] {
        let response = create_rule_via_api(
            &app,
            &jar,
            json!({
                "action": "MERGE",
                "entity_type": "ROUTE",
                "entity_id": entity_id,
                "target_id": target_id,
                "reason": label,
            }),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::CONFLICT,
            "{label}: {}",
            body_json(response).await
        );
    }

    // Fan-in: a second source may merge into the same canonical target.
    let fan_in = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "MERGE",
            "entity_type": "ROUTE",
            "entity_id": fixture.route_b,
            "target_id": fixture.route_target,
            "reason": "fan-in second source",
        }),
    )
    .await;
    assert_eq!(
        fan_in.status(),
        StatusCode::CREATED,
        "{}",
        body_json(fan_in).await
    );
    let fan_in_id = sqlx::query_scalar::<_, i64>(
        "SELECT id FROM network_curation_rules
         WHERE active AND action = 'MERGE' AND entity_type = 'ROUTE'
           AND entity_id = $1 AND target_id = $2 ORDER BY id DESC LIMIT 1",
    )
    .bind(fixture.route_b)
    .bind(fixture.route_target)
    .fetch_one(&state.db)
    .await
    .expect("fan-in rule id");
    let filtered = get_json(
        &app,
        "/api/infra/v1/network/routes?limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        filtered["items"]
            .as_array()
            .expect("routes")
            .iter()
            .all(|route| route["id"] != fixture.route_b),
        "{filtered}"
    );

    for id in [first_id, fan_in_id] {
        let delete = send_json(
            &app,
            Method::DELETE,
            &format!("/api/admin/network/curation/{id}"),
            &jar,
            ADMIN_IP,
            true,
            None,
        )
        .await;
        assert_eq!(delete.status(), StatusCode::OK);
    }

    let second = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "MERGE",
            "entity_type": "ROUTE",
            "entity_id": fixture.route_target,
            "target_id": fixture.route_b,
            "reason": "merge after deactivation",
        }),
    )
    .await;
    assert_eq!(second.status(), StatusCode::CREATED);
}

fn mvt_prop<'a>(properties: &'a [(&'a str, &'a MvtValue)], key: &str) -> Option<&'a MvtValue> {
    properties
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map(|(_, value)| *value)
}

fn mvt_feature<'a>(layer: &'a MvtLayer, key: &str, expected: &str) -> Vec<(&'a str, &'a MvtValue)> {
    feature_with(layer, key, expected)
        .unwrap_or_else(|| panic!("missing feature {key}={expected} in {}", layer.name))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn public_child_curation_counts_joins_routes_connectivity_depth_and_mvt(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-gaps-r2", "admin password 123").await;

    sqlx::query("UPDATE network_facilities SET operator_id = $1 WHERE id = $2")
        .bind(fixture.operator_a)
        .bind(fixture.facility_a)
        .execute(&state.db)
        .await
        .expect("link facility operator");
    sqlx::query("UPDATE network_ixps SET operator_id = $1 WHERE id = $2")
        .bind(fixture.operator_a)
        .bind(fixture.ixp_a)
        .execute(&state.db)
        .await
        .expect("link ixp operator");
    sqlx::query(
        "INSERT INTO network_route_landings (route_id, landing_id, source_key, sequence, active)
         VALUES ($1, $2, 'OSM', 0, true)",
    )
    .bind(fixture.route_a)
    .bind(fixture.landing_a)
    .execute(&state.db)
    .await
    .expect("link route landing");
    for (facility_id, metric, value, unit, provenance) in [
        (fixture.facility_a, "IT_POWER_KW", 100.0_f64, "kW", "SOURCE"),
        (
            fixture.facility_a,
            "GRID_PROXIMITY",
            1.0_f64,
            "km",
            "DERIVED",
        ),
        (
            fixture.facility_target,
            "IT_POWER_KW",
            200.0_f64,
            "kW",
            "SOURCE",
        ),
        (
            fixture.facility_target,
            "GRID_PROXIMITY",
            2.0_f64,
            "km",
            "DERIVED",
        ),
    ] {
        if metric == "GRID_PROXIMITY" {
            sqlx::query(
                "INSERT INTO network_facility_context (
                     facility_id, source_key, context_type, value, unit, period_year,
                     provenance, active
                 ) VALUES ($1, 'OSM', $2, $3, $4, 2025, $5, true)",
            )
            .bind(facility_id)
            .bind(metric)
            .bind(value)
            .bind(unit)
            .bind(provenance)
            .execute(&state.db)
            .await
            .expect("insert facility context");
        } else {
            sqlx::query(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year,
                     provenance, active
                 ) VALUES ($1, 'OSM', $2, $3, $4, 2025, $5, true)",
            )
            .bind(facility_id)
            .bind(metric)
            .bind(value)
            .bind(unit)
            .bind(provenance)
            .execute(&state.db)
            .await
            .expect("insert facility energy");
        }
    }

    let facilities = get_json(&app, "/api/infra/v1/network/facilities", &jar, ADMIN_IP).await;
    let facility = item_id(&facilities, fixture.facility_a).expect("facility");
    assert_eq!(facility["city_id"], fixture.pl_city);
    assert_eq!(facility["city_name"], "Warszawa");
    assert_eq!(facility["operator_name"], "Operator Alpha");
    let ixps = get_json(&app, "/api/infra/v1/network/ixps", &jar, ADMIN_IP).await;
    let ixp = item_id(&ixps, fixture.ixp_a).expect("ixp");
    assert_eq!(ixp["city_id"], fixture.pl_city);
    assert_eq!(ixp["city_name"], "Warszawa");
    assert_eq!(ixp["operator_name"], "Operator Alpha");
    let operators = get_json(&app, "/api/infra/v1/network/operators", &jar, ADMIN_IP).await;
    let operator = item_id(&operators, fixture.operator_a).expect("operator");
    assert_eq!(operator["facility_count"], 1);
    assert_eq!(operator["ixp_count"], 1);
    assert_eq!(operator["declared_ixp_speed_mbps"], 100000);
    let routes = get_json(
        &app,
        "/api/infra/v1/network/routes?limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(
        item_id(&routes, fixture.route_a).expect("route")["landing_count"],
        1
    );

    // MVT city child counters and operator names use curated relations.
    let baseline_tile = tile_layers(&app, "network_cities", 5, 21.0122, 52.2297, &jar).await;
    let city_props = feature_by_id(
        mvt_layer(&baseline_tile, "network_cities"),
        "city_id",
        fixture.pl_city,
    )
    .expect("city feature");
    assert_eq!(
        mvt_prop(&city_props, "facility_count").and_then(MvtValue::as_i64),
        Some(3)
    );
    assert_eq!(
        mvt_prop(&city_props, "ixp_count").and_then(MvtValue::as_i64),
        Some(2)
    );
    assert_eq!(
        mvt_prop(&city_props, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(100000)
    );
    let baseline_fac_tile = tile_layers(&app, "network_facilities", 5, 21.02, 52.235, &jar).await;
    let fac_props = mvt_feature(
        mvt_layer(&baseline_fac_tile, "network_facilities"),
        "name",
        "Data Center One",
    );
    assert_eq!(
        mvt_prop(&fac_props, "operator_name").and_then(MvtValue::as_str),
        Some("Operator Alpha")
    );

    let depth_uri = "/api/v1/analytics/network/facility-depth";
    let baseline_depth = get_json(&app, depth_uri, &jar, ADMIN_IP).await;
    assert_eq!(baseline_depth["reported_facilities"], 2);
    let energy_metric = |body: &Value| -> i64 {
        body["energy_metrics"]
            .as_array()
            .expect("energy metrics")
            .iter()
            .find(|row| row["metric"] == "IT_POWER_KW")
            .expect("IT_POWER_KW")["count"]
            .as_i64()
            .expect("count")
    };
    assert_eq!(energy_metric(&baseline_depth), 2);

    let suppress_fac = insert_rule(
        &state.db,
        "SUPPRESS",
        "FACILITY",
        Some(fixture.facility_a),
        None,
        None,
        "gaps facility suppress",
    )
    .await;
    let suppress_ixp = insert_rule(
        &state.db,
        "SUPPRESS",
        "IXP",
        Some(fixture.ixp_a),
        None,
        None,
        "gaps ixp suppress",
    )
    .await;
    let suppress_landing = insert_rule(
        &state.db,
        "SUPPRESS",
        "LANDING",
        Some(fixture.landing_a),
        None,
        None,
        "gaps landing suppress",
    )
    .await;
    let suppressed_city_tile = tile_layers(&app, "network_cities", 5, 21.0122, 52.2297, &jar).await;
    let city_props = feature_by_id(
        mvt_layer(&suppressed_city_tile, "network_cities"),
        "city_id",
        fixture.pl_city,
    )
    .expect("city feature");
    assert_eq!(
        mvt_prop(&city_props, "facility_count").and_then(MvtValue::as_i64),
        Some(2),
        "only facility_b and target remain visible"
    );
    assert_eq!(
        mvt_prop(&city_props, "ixp_count").and_then(MvtValue::as_i64),
        Some(1),
        "only ixp_target remains visible"
    );
    assert_eq!(
        mvt_prop(&city_props, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(0)
    );
    // Child suppression removes the counts from the linked visible operator.
    let child_suppressed_operators =
        get_json(&app, "/api/infra/v1/network/operators", &jar, ADMIN_IP).await;
    let linked_operator =
        item_id(&child_suppressed_operators, fixture.operator_a).expect("operator alpha");
    assert_eq!(linked_operator["facility_count"], 0);
    assert_eq!(linked_operator["ixp_count"], 0);
    assert_eq!(linked_operator["declared_ixp_speed_mbps"], 0);
    let suppress_operator = insert_rule(
        &state.db,
        "SUPPRESS",
        "OPERATOR",
        Some(fixture.operator_a),
        None,
        None,
        "gaps operator suppress",
    )
    .await;
    let suppressed_operators =
        get_json(&app, "/api/infra/v1/network/operators", &jar, ADMIN_IP).await;
    assert!(
        item_id(&suppressed_operators, fixture.operator_a).is_none(),
        "suppressed operator must be absent"
    );
    assert!(
        !suppressed_operators.to_string().contains("Operator Alpha"),
        "suppressed operator name must not leak"
    );
    let operator_target =
        item_id(&suppressed_operators, fixture.operator_target).expect("operator target");
    assert_eq!(operator_target["facility_count"], 0);
    assert_eq!(operator_target["ixp_count"], 0);
    assert_eq!(operator_target["declared_ixp_speed_mbps"], 0);
    let suppressed_routes = get_json(
        &app,
        "/api/infra/v1/network/routes?limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(
        item_id(&suppressed_routes, fixture.route_a).expect("route")["landing_count"],
        0
    );
    let suppressed_detail = get_json(
        &app,
        &format!("/api/infra/v1/network/routes/{}", fixture.route_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        suppressed_detail["landings"]
            .as_array()
            .expect("landings")
            .is_empty()
    );

    let suppress_city = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "gaps city suppress",
    )
    .await;
    let suppressed_facilities =
        get_json(&app, "/api/infra/v1/network/facilities", &jar, ADMIN_IP).await;
    let suppressed_facility =
        item_id(&suppressed_facilities, fixture.facility_b).expect("facility_b");
    assert_eq!(suppressed_facility["city_id"], Value::Null);
    assert_eq!(suppressed_facility["city_name"], Value::Null);
    let suppressed_ixps = get_json(&app, "/api/infra/v1/network/ixps", &jar, ADMIN_IP).await;
    let suppressed_ixp = item_id(&suppressed_ixps, fixture.ixp_target).expect("ixp target");
    assert_eq!(suppressed_ixp["city_id"], Value::Null);
    assert_eq!(suppressed_ixp["city_name"], Value::Null);
    let suppressed_landings =
        get_json(&app, "/api/infra/v1/network/landings", &jar, ADMIN_IP).await;
    let suppressed_landing =
        item_id(&suppressed_landings, fixture.landing_target).expect("landing target");
    assert_eq!(suppressed_landing["city_id"], Value::Null);
    assert_eq!(suppressed_landing["city_name"], Value::Null);

    // Facility depth analytics exclude hidden facility parent rows.
    let depth_uri = "/api/v1/analytics/network/facility-depth";
    let suppressed_depth = get_json(&app, depth_uri, &jar, ADMIN_IP).await;
    assert_eq!(suppressed_depth["reported_facilities"], 1);
    assert_eq!(energy_metric(&suppressed_depth), 1);

    // MVT facility operator_name hides suppressed operator; suppressed facility absent.
    let op_hidden_tile = tile_layers(&app, "network_facilities", 5, 21.02, 52.235, &jar).await;
    let hidden_layer = mvt_layer(&op_hidden_tile, "network_facilities");
    assert!(feature_with(hidden_layer, "name", "Data Center One").is_none());
    let other_facility_props = mvt_feature(hidden_layer, "name", "data center one");
    assert_eq!(
        mvt_prop(&other_facility_props, "operator_name").and_then(MvtValue::as_str),
        None
    );

    for id in [
        suppress_fac,
        suppress_ixp,
        suppress_operator,
        suppress_landing,
        suppress_city,
    ] {
        deactivate_rule(&state.db, id).await;
    }

    // MERGE city resolves facility/IXP/landing/segment/connectivity target values.
    sqlx::query("UPDATE network_facilities SET operator_id = $1 WHERE id = $2")
        .bind(fixture.operator_a)
        .bind(fixture.facility_a)
        .execute(&state.db)
        .await
        .expect("relink facility operator");
    sqlx::query("UPDATE network_ixps SET operator_id = $1 WHERE id = $2")
        .bind(fixture.operator_a)
        .bind(fixture.ixp_a)
        .execute(&state.db)
        .await
        .expect("relink ixp operator");
    let merge_city = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "gaps city merge",
    )
    .await;
    let merged_facilities =
        get_json(&app, "/api/infra/v1/network/facilities", &jar, ADMIN_IP).await;
    let facility = item_id(&merged_facilities, fixture.facility_a).expect("facility merged city");
    assert_eq!(facility["city_id"], fixture.de_city);
    assert_eq!(facility["city_name"], "Berlin");
    let merged_ixps = get_json(&app, "/api/infra/v1/network/ixps", &jar, ADMIN_IP).await;
    let ixp = item_id(&merged_ixps, fixture.ixp_a).expect("ixp merged city");
    assert_eq!(ixp["city_id"], fixture.de_city);
    assert_eq!(ixp["city_name"], "Berlin");
    let merged_landings = get_json(&app, "/api/infra/v1/network/landings", &jar, ADMIN_IP).await;
    let landing = item_id(&merged_landings, fixture.landing_a).expect("landing merged city");
    assert_eq!(landing["city_id"], fixture.de_city);
    assert_eq!(landing["city_name"], "Berlin");
    let route_detail = get_json(
        &app,
        &format!("/api/infra/v1/network/routes/{}", fixture.route_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(route_detail["segments"][0]["from_city_id"], fixture.de_city);
    assert_eq!(route_detail["segments"][0]["from_city_name"], "Berlin");
    let connectivity = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixture.pl_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        !connectivity["routes"]
            .as_array()
            .expect("routes")
            .is_empty()
    );
    for connection in connectivity["routes"].as_array().expect("routes") {
        assert_eq!(connection["other_city_id"], fixture.de_city);
        assert_eq!(connection["other_city_name"], "Berlin");
    }
    deactivate_rule(&state.db, merge_city).await;

    // MERGE operator resolves MVT facility operator_name.
    let merge_operator = insert_rule(
        &state.db,
        "MERGE",
        "OPERATOR",
        Some(fixture.operator_a),
        Some(fixture.operator_target),
        None,
        "gaps operator merge",
    )
    .await;
    let merged_op_tile = tile_layers(&app, "network_facilities", 5, 21.02, 52.235, &jar).await;
    let merged_op_props = mvt_feature(
        mvt_layer(&merged_op_tile, "network_facilities"),
        "name",
        "Data Center One",
    );
    assert_eq!(
        mvt_prop(&merged_op_props, "operator_name").and_then(MvtValue::as_str),
        Some("Operator Target")
    );
    deactivate_rule(&state.db, merge_operator).await;

    // MERGE facility A->target keeps only non-merged parent analytics rows.
    let merge_facility = insert_rule(
        &state.db,
        "MERGE",
        "FACILITY",
        Some(fixture.facility_a),
        Some(fixture.facility_target),
        None,
        "gaps facility merge depth",
    )
    .await;
    let merged_depth = get_json(&app, depth_uri, &jar, ADMIN_IP).await;
    assert_eq!(merged_depth["reported_facilities"], 1);
    assert_eq!(energy_metric(&merged_depth), 1);
    deactivate_rule(&state.db, merge_facility).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_filters_merge_counters_search_and_route_landing_curation(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-filters-r3", "admin password 123").await;

    sqlx::query("UPDATE network_facilities SET city_id = $1, operator_id = $2 WHERE id = $3")
        .bind(fixture.dup_city)
        .bind(fixture.operator_a)
        .bind(fixture.facility_a)
        .execute(&state.db)
        .await
        .expect("update facility a");
    sqlx::query("UPDATE network_facilities SET city_id = $1, operator_id = $2 WHERE id = $3")
        .bind(fixture.dup_city)
        .bind(fixture.operator_a)
        .bind(fixture.facility_b)
        .execute(&state.db)
        .await
        .expect("update facility b");
    sqlx::query("UPDATE network_facilities SET operator_id = $1 WHERE id = $2")
        .bind(fixture.operator_target)
        .bind(fixture.facility_target)
        .execute(&state.db)
        .await
        .expect("link facility target operator");
    sqlx::query("UPDATE network_ixps SET city_id = $1, operator_id = $2 WHERE id = $3")
        .bind(fixture.dup_city)
        .bind(fixture.operator_a)
        .bind(fixture.ixp_a)
        .execute(&state.db)
        .await
        .expect("update ixp a");
    sqlx::query("UPDATE network_landing_points SET city_id = $1 WHERE id = $2")
        .bind(fixture.dup_city)
        .bind(fixture.landing_a)
        .execute(&state.db)
        .await
        .expect("update landing a");
    // Route/landing junction relations.
    sqlx::query(
        "INSERT INTO network_route_landings (route_id, landing_id, source_key, sequence, active)
         VALUES ($1, $2, 'OSM', 0, true), ($3, $4, 'OSM', 0, true)",
    )
    .bind(fixture.route_a)
    .bind(fixture.landing_a)
    .bind(fixture.route_target)
    .bind(fixture.landing_target)
    .execute(&state.db)
    .await
    .expect("insert route landings");
    sqlx::query(
        "UPDATE network_route_segments
         SET from_country_code = 'FR', to_country_code = 'FR'
         WHERE id = $1",
    )
    .bind(fixture.seg_target)
    .execute(&state.db)
    .await
    .expect("make route target segment FR");

    // MERGE dup_city -> pl_city: target filters include source-linked rows,
    // target city counters inherit source children, source city filter is empty.
    let merge_dup = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.dup_city),
        Some(fixture.pl_city),
        None,
        "filters dup city merge",
    )
    .await;
    let facilities = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/facilities?city_id={}",
            fixture.pl_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    for id in [
        fixture.facility_a,
        fixture.facility_b,
        fixture.facility_target,
    ] {
        assert!(
            item_id(&facilities, id).is_some(),
            "facility {id}: {facilities}"
        );
    }
    let source_facilities = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/facilities?city_id={}",
            fixture.dup_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(source_facilities["total"], 0, "{source_facilities}");

    let ixps = get_json(
        &app,
        &format!("/api/infra/v1/network/ixps?city_id={}", fixture.pl_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(item_id(&ixps, fixture.ixp_a).is_some(), "{ixps}");
    assert!(item_id(&ixps, fixture.ixp_target).is_some(), "{ixps}");
    let source_ixps = get_json(
        &app,
        &format!("/api/infra/v1/network/ixps?city_id={}", fixture.dup_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(source_ixps["total"], 0, "{source_ixps}");

    let landings = get_json(
        &app,
        &format!("/api/infra/v1/network/landings?city_id={}", fixture.pl_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        item_id(&landings, fixture.landing_a).is_some(),
        "{landings}"
    );
    assert!(
        item_id(&landings, fixture.landing_target).is_some(),
        "{landings}"
    );
    let source_landings = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/landings?city_id={}",
            fixture.dup_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(source_landings["total"], 0, "{source_landings}");

    let operators = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/operators?city_id={}",
            fixture.pl_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        item_id(&operators, fixture.operator_a).is_some(),
        "{operators}"
    );
    let source_operators = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/operators?city_id={}",
            fixture.dup_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(source_operators["total"], 0, "{source_operators}");

    let cities = get_json(
        &app,
        "/api/infra/v1/network/cities?q=warszawa",
        &jar,
        ADMIN_IP,
    )
    .await;
    let city = item_id(&cities, fixture.pl_city).expect("pl target city");
    assert_eq!(city["facility_count"], 3, "{city}");
    assert_eq!(city["ixp_count"], 2, "{city}");
    assert_eq!(city["declared_ixp_speed_mbps"], 100000, "{city}");
    assert_eq!(city["operator_count"], 2, "{city}");
    assert!(item_id(&cities, fixture.dup_city).is_none(), "{cities}");
    deactivate_rule(&state.db, merge_dup).await;

    // Operator merge counters include facilities/IXPs/members linked to source.
    let before_op_merge = get_json(&app, "/api/infra/v1/network/operators", &jar, ADMIN_IP).await;
    let alpha = item_id(&before_op_merge, fixture.operator_a).expect("operator alpha");
    assert_eq!(alpha["facility_count"], 2);
    assert_eq!(alpha["ixp_count"], 1);
    assert_eq!(alpha["declared_ixp_speed_mbps"], 100000);
    let merge_operator = insert_rule(
        &state.db,
        "MERGE",
        "OPERATOR",
        Some(fixture.operator_a),
        Some(fixture.operator_target),
        None,
        "filters operator merge",
    )
    .await;
    let merged_operators = get_json(&app, "/api/infra/v1/network/operators", &jar, ADMIN_IP).await;
    assert!(item_id(&merged_operators, fixture.operator_a).is_none());
    let target = item_id(&merged_operators, fixture.operator_target).expect("operator target");
    assert_eq!(target["facility_count"], 3, "{target}");
    assert_eq!(target["ixp_count"], 1, "{target}");
    assert_eq!(target["declared_ixp_speed_mbps"], 100000, "{target}");
    deactivate_rule(&state.db, merge_operator).await;

    // MERGE pl_city -> de_city: displayed names resolve and source filter is empty.
    let merge_pl = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "filters pl city merge",
    )
    .await;
    let berlin_facilities = get_json(
        &app,
        "/api/infra/v1/network/facilities?q=berlin",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        item_id(&berlin_facilities, fixture.facility_target).is_some(),
        "{berlin_facilities}"
    );
    let target = item_id(&berlin_facilities, fixture.facility_target).expect("facility target");
    assert_eq!(target["city_id"], fixture.de_city);
    assert_eq!(target["city_name"], "Berlin");
    let warsaw_facilities = get_json(
        &app,
        "/api/infra/v1/network/facilities?q=warszawa",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        item_id(&warsaw_facilities, fixture.facility_target).is_none(),
        "hidden/target city name must not match source city name: {warsaw_facilities}"
    );
    let berlin_ixps = get_json(&app, "/api/infra/v1/network/ixps?q=berlin", &jar, ADMIN_IP).await;
    let target_ixp = item_id(&berlin_ixps, fixture.ixp_target).expect("ixp target");
    assert_eq!(target_ixp["city_id"], fixture.de_city);
    assert_eq!(target_ixp["city_name"], "Berlin");
    let warsaw_ixps = get_json(
        &app,
        "/api/infra/v1/network/ixps?q=warszawa",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(item_id(&warsaw_ixps, fixture.ixp_target).is_none());
    let de_landings = get_json(
        &app,
        &format!("/api/infra/v1/network/landings?city_id={}", fixture.de_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    let target_landing = item_id(&de_landings, fixture.landing_target).expect("landing target");
    assert_eq!(target_landing["city_id"], fixture.de_city);
    assert_eq!(target_landing["city_name"], "Berlin");
    let pl_landings = get_json(
        &app,
        &format!("/api/infra/v1/network/landings?city_id={}", fixture.pl_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(pl_landings["total"], 0, "{pl_landings}");
    let de_operators = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/operators?city_id={}",
            fixture.de_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(item_id(&de_operators, fixture.operator_target).is_some());
    let pl_operators = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/operators?city_id={}",
            fixture.pl_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(pl_operators["total"], 0, "{pl_operators}");
    deactivate_rule(&state.db, merge_pl).await;

    // SUPPRESS pl_city: city_id filters no longer match linked rows.
    let pl_facilities = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/facilities?city_id={}",
            fixture.pl_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(pl_facilities["total"].as_i64().unwrap_or(0) >= 1);
    let pl_ixps = get_json(
        &app,
        &format!("/api/infra/v1/network/ixps?city_id={}", fixture.pl_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(pl_ixps["total"].as_i64().unwrap_or(0) >= 1);
    let pl_landings = get_json(
        &app,
        &format!("/api/infra/v1/network/landings?city_id={}", fixture.pl_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(pl_landings["total"].as_i64().unwrap_or(0) >= 1);
    let pl_operators = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/operators?city_id={}",
            fixture.pl_city
        ),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(pl_operators["total"].as_i64().unwrap_or(0) >= 1);
    let suppress_pl = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "filters city suppress",
    )
    .await;
    for uri in [
        format!(
            "/api/infra/v1/network/facilities?city_id={}",
            fixture.pl_city
        ),
        format!("/api/infra/v1/network/ixps?city_id={}", fixture.pl_city),
        format!("/api/infra/v1/network/landings?city_id={}", fixture.pl_city),
        format!(
            "/api/infra/v1/network/operators?city_id={}",
            fixture.pl_city
        ),
    ] {
        let body = get_json(&app, &uri, &jar, ADMIN_IP).await;
        assert_eq!(body["total"], 0, "hidden city oracle {uri}: {body}");
    }
    let hidden_q = get_json(
        &app,
        "/api/infra/v1/network/facilities?q=warszawa",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        item_id(&hidden_q, fixture.facility_target).is_none(),
        "hidden city name must not be searchable: {hidden_q}"
    );
    deactivate_rule(&state.db, suppress_pl).await;

    // Route landing junction resolution and landing visibility in country
    // filter/export.
    let routes = get_json(
        &app,
        "/api/infra/v1/network/routes?limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(
        item_id(&routes, fixture.route_a).expect("route a")["landing_count"],
        1
    );
    let route_pl = get_json(
        &app,
        "/api/infra/v1/network/routes?country=PL&limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        item_id(&route_pl, fixture.route_target).is_some(),
        "{route_pl}"
    );
    let merge_landing = insert_rule(
        &state.db,
        "MERGE",
        "LANDING",
        Some(fixture.landing_a),
        Some(fixture.landing_target),
        None,
        "filters landing merge",
    )
    .await;
    let routes = get_json(
        &app,
        "/api/infra/v1/network/routes?limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(
        item_id(&routes, fixture.route_a).expect("route a")["landing_count"],
        1
    );
    let detail = get_json(
        &app,
        &format!("/api/infra/v1/network/routes/{}", fixture.route_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    let landings = detail["landings"].as_array().expect("route landings");
    assert_eq!(landings.len(), 1, "{detail}");
    assert_eq!(landings[0]["id"], fixture.landing_target);
    let suppress_landing = insert_rule(
        &state.db,
        "SUPPRESS",
        "LANDING",
        Some(fixture.landing_target),
        None,
        None,
        "filters landing suppress",
    )
    .await;
    let routes = get_json(
        &app,
        "/api/infra/v1/network/routes?limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(
        item_id(&routes, fixture.route_b).expect("route b")["landing_count"],
        0
    );
    let detail = get_json(
        &app,
        &format!("/api/infra/v1/network/routes/{}", fixture.route_a),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(detail["landings"].as_array().expect("landings").is_empty());
    let route_pl = get_json(
        &app,
        "/api/infra/v1/network/routes?country=PL&limit=100",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        item_id(&route_pl, fixture.route_target).is_none(),
        "suppressed landing must not satisfy route country filter: {route_pl}"
    );
    let export = get_json(
        &app,
        "/api/admin/network/export?dataset=routes&format=geojson&country=PL",
        &jar,
        ADMIN_IP,
    )
    .await;
    assert!(
        export["features"]
            .as_array()
            .expect("features")
            .iter()
            .all(|feature| feature["properties"]["id"] != fixture.route_target),
        "suppressed landing must not satisfy export route country filter: {export}"
    );
    deactivate_rule(&state.db, suppress_landing).await;
    deactivate_rule(&state.db, merge_landing).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn mvt_privacy_curation_boundaries_outages_and_derived_locations(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-mvt-privacy-r3",
        "admin password 123",
    )
    .await;

    let boundary_pl: i64 = sqlx::query_scalar(
        "INSERT INTO network_city_boundaries (
             city_id, source_key, external_id, boundary_type, name, country_code,
             geom, active
         ) VALUES (
             $1, 'OSM', 'test:boundary:warsaw', 'ADMIN', 'Warsaw Boundary', 'PL',
             ST_SetSRID(
                 ST_GeomFromText(
                     'MULTIPOLYGON(((21.0 52.2, 21.1 52.2, 21.1 52.3, 21.0 52.2)))'
                 ),
                 4326
             ),
             true
         ) RETURNING id",
    )
    .bind(fixture.pl_city)
    .fetch_one(&state.db)
    .await
    .expect("insert PL boundary");
    let boundary_de: i64 = sqlx::query_scalar(
        "INSERT INTO network_city_boundaries (
             city_id, source_key, external_id, boundary_type, name, country_code,
             geom, active
         ) VALUES (
             $1, 'OSM', 'test:boundary:berlin', 'ADMIN', 'Berlin Boundary', 'DE',
             ST_SetSRID(
                 ST_GeomFromText(
                     'MULTIPOLYGON(((13.35 52.47, 13.45 52.47, 13.45 52.57, 13.35 52.47)))'
                 ),
                 4326
             ),
             true
         ) RETURNING id",
    )
    .bind(fixture.de_city)
    .fetch_one(&state.db)
    .await
    .expect("insert DE boundary");
    let event_city_pl: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, city_id,
             detected_at, active
         ) VALUES (
             'OSM', 'test:outage:city', 'Outage City Event', 'COUNTRY', 'PL', $1,
             '2026-09-30T10:00:00Z', true
         ) RETURNING id",
    )
    .bind(fixture.pl_city)
    .fetch_one(&state.db)
    .await
    .expect("insert city outage");
    let event_ixp_target: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, ixp_id,
             detected_at, active
         ) VALUES (
             'OSM', 'test:outage:ixp-target', 'Outage IXP Target Event', 'COUNTRY', 'PL', $1,
             '2026-09-30T11:00:00Z', true
         ) RETURNING id",
    )
    .bind(fixture.ixp_target)
    .fetch_one(&state.db)
    .await
    .expect("insert ixp target outage");
    let event_ixp_a: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, ixp_id,
             detected_at, active
         ) VALUES (
             'OSM', 'test:outage:ixp-a', 'Outage IXP Alpha Event', 'COUNTRY', 'PL', $1,
             '2026-09-30T12:00:00Z', true
         ) RETURNING id",
    )
    .bind(fixture.ixp_a)
    .fetch_one(&state.db)
    .await
    .expect("insert ixp alpha outage");
    // City-derived IXP location (own location absent) for approximate/suppress
    // and merge resolution assertions.
    sqlx::query(
        "UPDATE network_ixps SET location = NULL, location_precision = 'CITY' WHERE id = $1",
    )
    .bind(fixture.ixp_target)
    .execute(&state.db)
    .await
    .expect("clear ixp target location");

    // Baseline: boundary and events render at Warsaw.
    let warsaw_boundaries =
        tile_layers(&app, "network_city_boundaries", 8, 21.05, 52.25, &jar).await;
    assert!(
        feature_by_id(
            mvt_layer(&warsaw_boundaries, "network_city_boundaries"),
            "boundary_id",
            boundary_pl
        )
        .is_some()
    );
    let warsaw_events = tile_layers(&app, "network_outage_events", 8, 21.0122, 52.2297, &jar).await;
    let event_layer = mvt_layer(&warsaw_events, "network_outage_events");
    assert!(feature_by_id(event_layer, "event_id", event_city_pl).is_some());
    assert!(feature_by_id(event_layer, "event_id", event_ixp_target).is_some());
    assert!(feature_by_id(event_layer, "event_id", event_ixp_a).is_some());

    // APPROXIMATE city: no boundary, no city-derived event or IXP coordinate.
    let approx_city = insert_rule(
        &state.db,
        "APPROXIMATE",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "mvt privacy city approx",
    )
    .await;
    let warsaw_boundaries =
        tile_layers(&app, "network_city_boundaries", 8, 21.05, 52.25, &jar).await;
    assert!(
        warsaw_boundaries
            .iter()
            .all(|layer| feature_by_id(layer, "boundary_id", boundary_pl).is_none()),
        "approximate city boundary must not render"
    );
    let warsaw_events = tile_layers(&app, "network_outage_events", 8, 21.0122, 52.2297, &jar).await;
    let event_layer = mvt_layer(&warsaw_events, "network_outage_events");
    assert!(feature_by_id(event_layer, "event_id", event_city_pl).is_none());
    assert!(feature_by_id(event_layer, "event_id", event_ixp_target).is_none());
    let ixps = get_json(&app, "/api/infra/v1/network/ixps", &jar, ADMIN_IP).await;
    let ixp_target = item_id(&ixps, fixture.ixp_target).expect("ixp target");
    assert_eq!(ixp_target["lat"], Value::Null);
    assert_eq!(ixp_target["lon"], Value::Null);
    let ixp_tile = tile_layers(&app, "network_ixps", 8, 21.0122, 52.2297, &jar).await;
    assert!(
        ixp_tile
            .iter()
            .all(|layer| feature_by_id(layer, "ixp_id", fixture.ixp_target).is_none()),
        "city-derived IXP tile point must not render for approximate city"
    );
    deactivate_rule(&state.db, approx_city).await;

    // SUPPRESS city: boundary and city-derived events/coordinates disappear.
    let suppress_city = insert_rule(
        &state.db,
        "SUPPRESS",
        "CITY",
        Some(fixture.pl_city),
        None,
        None,
        "mvt privacy city suppress",
    )
    .await;
    let warsaw_boundaries =
        tile_layers(&app, "network_city_boundaries", 8, 21.05, 52.25, &jar).await;
    assert!(
        warsaw_boundaries
            .iter()
            .all(|layer| feature_by_id(layer, "boundary_id", boundary_pl).is_none())
    );
    let warsaw_events = tile_layers(&app, "network_outage_events", 8, 21.0122, 52.2297, &jar).await;
    let event_layer = mvt_layer(&warsaw_events, "network_outage_events");
    assert!(feature_by_id(event_layer, "event_id", event_city_pl).is_none());
    assert!(feature_by_id(event_layer, "event_id", event_ixp_target).is_none());
    let ixps = get_json(&app, "/api/infra/v1/network/ixps", &jar, ADMIN_IP).await;
    let ixp_target = item_id(&ixps, fixture.ixp_target).expect("ixp target");
    assert_eq!(ixp_target["city_id"], Value::Null);
    assert_eq!(ixp_target["city_name"], Value::Null);
    assert_eq!(ixp_target["lat"], Value::Null);
    assert_eq!(ixp_target["lon"], Value::Null);
    deactivate_rule(&state.db, suppress_city).await;

    // MERGE pl_city -> de_city: source boundary hidden, events/IXP coordinates
    // resolve to Berlin target.
    let merge_city = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "mvt privacy city merge",
    )
    .await;
    let warsaw_boundaries =
        tile_layers(&app, "network_city_boundaries", 8, 21.05, 52.25, &jar).await;
    assert!(
        warsaw_boundaries
            .iter()
            .all(|layer| feature_by_id(layer, "boundary_id", boundary_pl).is_none()),
        "merged city boundary must not render at source"
    );
    let berlin_boundaries =
        tile_layers(&app, "network_city_boundaries", 8, 13.405, 52.52, &jar).await;
    assert!(
        feature_by_id(
            mvt_layer(&berlin_boundaries, "network_city_boundaries"),
            "boundary_id",
            boundary_de
        )
        .is_some()
    );
    let warsaw_events = tile_layers(&app, "network_outage_events", 8, 21.0122, 52.2297, &jar).await;
    assert!(
        warsaw_events.iter().all(
            |layer| feature_by_id(layer, "event_id", event_city_pl).is_none()
                && feature_by_id(layer, "event_id", event_ixp_target).is_none()
        ),
        "merged city source events must not stay at source"
    );
    let berlin_events = tile_layers(&app, "network_outage_events", 8, 13.405, 52.52, &jar).await;
    let event_layer = mvt_layer(&berlin_events, "network_outage_events");
    assert!(feature_by_id(event_layer, "event_id", event_city_pl).is_some());
    assert!(feature_by_id(event_layer, "event_id", event_ixp_target).is_some());
    let ixps = get_json(&app, "/api/infra/v1/network/ixps", &jar, ADMIN_IP).await;
    let ixp_target = item_id(&ixps, fixture.ixp_target).expect("ixp target");
    assert_eq!(ixp_target["city_id"], fixture.de_city);
    assert_eq!(ixp_target["city_name"], "Berlin");
    assert!(ixp_target["lat"].as_f64().is_some());
    let berlin_ixps = tile_layers(&app, "network_ixps", 8, 13.405, 52.52, &jar).await;
    let target_props = feature_by_id(
        mvt_layer(&berlin_ixps, "network_ixps"),
        "ixp_id",
        fixture.ixp_target,
    )
    .expect("merged x derived IXP tile feature");
    assert_eq!(
        mvt_prop(&target_props, "city_id").and_then(MvtValue::as_i64),
        Some(fixture.de_city)
    );
    assert_eq!(
        mvt_prop(&target_props, "city_name").and_then(MvtValue::as_str),
        Some("Berlin")
    );
    deactivate_rule(&state.db, merge_city).await;

    // SUPPRESS / APPROXIMATE IXP: outage point using that IXP is omitted.
    let suppress_ixp = insert_rule(
        &state.db,
        "SUPPRESS",
        "IXP",
        Some(fixture.ixp_a),
        None,
        None,
        "mvt privacy ixp suppress",
    )
    .await;
    let warsaw_events = tile_layers(&app, "network_outage_events", 8, 21.0122, 52.2297, &jar).await;
    assert!(
        warsaw_events
            .iter()
            .all(|layer| feature_by_id(layer, "event_id", event_ixp_a).is_none()),
        "suppressed IXP outage must not render"
    );
    deactivate_rule(&state.db, suppress_ixp).await;
    let approx_ixp = insert_rule(
        &state.db,
        "APPROXIMATE",
        "IXP",
        Some(fixture.ixp_a),
        None,
        None,
        "mvt privacy ixp approx",
    )
    .await;
    let warsaw_events = tile_layers(&app, "network_outage_events", 8, 21.0122, 52.2297, &jar).await;
    assert!(
        warsaw_events
            .iter()
            .all(|layer| feature_by_id(layer, "event_id", event_ixp_a).is_none()),
        "approximate IXP outage must not render"
    );
    deactivate_rule(&state.db, approx_ixp).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn mvt_dynamic_layers_resolve_merge_and_operator_prefix_curation(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-mvt-merge-r3",
        "admin password 123",
    )
    .await;

    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', consent_required = false
         WHERE key = 'MLAB_NDT'",
    )
    .execute(&state.db)
    .await
    .expect("enable MLAB_NDT");
    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, city_id, operator_key, network_kind,
             period_start, period_end, sample_count, median_download_mbps,
             median_upload_mbps, median_latency_ms, active
         ) VALUES (
             'MLAB_NDT', 'PL', $1, '', 'FIXED', '2026-09-01', '2026-09-30', 100,
             100.0, 50.0, 10.0, true
         )",
    )
    .bind(fixture.pl_city)
    .execute(&state.db)
    .await
    .expect("insert source city performance sample");
    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status, source_key,
             observed_at, active
         ) VALUES ('198.51.121.0/24', 4, 64500, $1, 'UNKNOWN', 'ROUTEVIEWS', '2026-01-01', true)",
    )
    .bind(fixture.asn_a)
    .execute(&state.db)
    .await
    .expect("insert asn source prefix");

    let merge_city = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "mvt merge city",
    )
    .await;

    // Facility/IXP/landing tiles expose resolved target city id/name.
    let facility_tile = tile_layers(&app, "network_facilities", 5, 21.02, 52.23, &jar).await;
    let facility_props = feature_by_id(
        mvt_layer(&facility_tile, "network_facilities"),
        "facility_id",
        fixture.facility_a,
    )
    .expect("facility tile feature");
    assert_eq!(
        mvt_prop(&facility_props, "city_id").and_then(MvtValue::as_i64),
        Some(fixture.de_city)
    );
    assert_eq!(
        mvt_prop(&facility_props, "city_name").and_then(MvtValue::as_str),
        Some("Berlin")
    );
    let ixp_tile = tile_layers(&app, "network_ixps", 5, 21.03, 52.23, &jar).await;
    let ixp_props = feature_by_id(
        mvt_layer(&ixp_tile, "network_ixps"),
        "ixp_id",
        fixture.ixp_a,
    )
    .expect("ixp tile feature");
    assert_eq!(
        mvt_prop(&ixp_props, "city_id").and_then(MvtValue::as_i64),
        Some(fixture.de_city)
    );
    assert_eq!(
        mvt_prop(&ixp_props, "city_name").and_then(MvtValue::as_str),
        Some("Berlin")
    );
    let landing_tile = tile_layers(&app, "network_landing_points", 5, 21.025, 52.231, &jar).await;
    let landing_props = feature_by_id(
        mvt_layer(&landing_tile, "network_landing_points"),
        "landing_id",
        fixture.landing_a,
    )
    .expect("landing tile feature");
    assert_eq!(
        mvt_prop(&landing_props, "city_name").and_then(MvtValue::as_str),
        Some("Berlin")
    );

    // City tile child counts inherit source-city children.
    let berlin_cities = tile_layers(&app, "network_cities", 5, 13.405, 52.52, &jar).await;
    let city_props = feature_by_id(
        mvt_layer(&berlin_cities, "network_cities"),
        "city_id",
        fixture.de_city,
    )
    .expect("Berlin city tile feature");
    assert_eq!(
        mvt_prop(&city_props, "facility_count").and_then(MvtValue::as_i64),
        Some(3)
    );
    assert_eq!(
        mvt_prop(&city_props, "ixp_count").and_then(MvtValue::as_i64),
        Some(2)
    );
    assert_eq!(
        mvt_prop(&city_props, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(100000)
    );

    // Performance tile resolves both declared IXP city and measured city ids.
    let berlin_perf = tile_layers(&app, "network_performance", 5, 13.405, 52.52, &jar).await;
    let perf_props = feature_by_id(
        mvt_layer(&berlin_perf, "network_performance"),
        "city_id",
        fixture.de_city,
    )
    .expect("merged performance tile feature");
    assert_eq!(
        mvt_prop(&perf_props, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(100000)
    );
    assert_eq!(
        mvt_prop(&perf_props, "measured_sample_count").and_then(MvtValue::as_i64),
        Some(100)
    );

    // ASN presence resolves ASN/operator/IXP/city merge rules in one feature.
    let merge_asn = insert_rule(
        &state.db,
        "MERGE",
        "ASN",
        Some(fixture.asn_a),
        Some(fixture.asn_target),
        None,
        "mvt merge asn",
    )
    .await;
    let merge_operator = insert_rule(
        &state.db,
        "MERGE",
        "OPERATOR",
        Some(fixture.operator_a),
        Some(fixture.operator_target),
        None,
        "mvt merge operator",
    )
    .await;
    let merge_ixp = insert_rule(
        &state.db,
        "MERGE",
        "IXP",
        Some(fixture.ixp_a),
        Some(fixture.ixp_target),
        None,
        "mvt merge ixp",
    )
    .await;
    let berlin_presence = tile_layers(&app, "network_asn_presence", 5, 13.405, 52.52, &jar).await;
    let presence_layer = mvt_layer(&berlin_presence, "network_asn_presence");
    assert!(
        feature_by_id(presence_layer, "asn", 64500).is_none(),
        "merged source ASN must be absent from MVT"
    );
    let asn_props = feature_by_id(presence_layer, "asn", 64501)
        .expect("target ASN presence feature after merges");
    assert_eq!(
        mvt_prop(&asn_props, "city_id").and_then(MvtValue::as_i64),
        Some(fixture.de_city)
    );
    assert_eq!(
        mvt_prop(&asn_props, "city_name").and_then(MvtValue::as_str),
        Some("Berlin")
    );
    assert_eq!(
        mvt_prop(&asn_props, "ixp_count").and_then(MvtValue::as_i64),
        Some(1)
    );
    assert_eq!(
        mvt_prop(&asn_props, "prefix_count").and_then(MvtValue::as_i64),
        Some(1)
    );
    assert_eq!(
        mvt_prop(&asn_props, "prefix_count_kind").and_then(MvtValue::as_str),
        Some("OBSERVED")
    );
    for id in [merge_asn, merge_operator, merge_ixp, merge_city] {
        deactivate_rule(&state.db, id).await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ixp_member_merge_keeps_performance_city_api_and_mvt_declared_capacity_consistent(
    pool: PgPool,
) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-mvt-ixp-member-merge",
        "admin password 123",
    )
    .await;
    let _ = insert_rule(
        &state.db,
        "MERGE",
        "IXP",
        Some(fixture.ixp_a),
        Some(fixture.ixp_target),
        None,
        "merge IXP with members",
    )
    .await;

    let performance_tile =
        tile_layers(&app, "network_performance", 5, 21.0122, 52.2297, &jar).await;
    let perf_props = feature_by_id(
        mvt_layer(&performance_tile, "network_performance"),
        "city_id",
        fixture.pl_city,
    )
    .expect("performance feature for merged member city");
    assert_eq!(
        mvt_prop(&perf_props, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(100_000)
    );

    let city_tile = tile_layers(&app, "network_cities", 5, 21.0122, 52.2297, &jar).await;
    let city_props = feature_by_id(
        mvt_layer(&city_tile, "network_cities"),
        "city_id",
        fixture.pl_city,
    )
    .expect("city feature for merged member city");
    assert_eq!(
        mvt_prop(&city_props, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(100_000)
    );

    let detail = get_json(
        &app,
        &format!("/api/infra/v1/network/cities/{}", fixture.pl_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(detail["city"]["declared_ixp_speed_mbps"], 100_000);
    let detail_ixp_ids: Vec<i64> = detail["ixps"]
        .as_array()
        .expect("ixps")
        .iter()
        .map(|row| row["id"].as_i64().expect("ixp id"))
        .collect();
    assert_eq!(detail_ixp_ids, vec![fixture.ixp_target]);
    assert_eq!(detail["ixps"][0]["declared_speed_mbps"], 100_000);

    let list = get_json(&app, "/api/infra/v1/network/ixps", &jar, ADMIN_IP).await;
    let items = list["items"].as_array().expect("items");
    assert!(
        items
            .iter()
            .all(|item| item["id"].as_i64() != Some(fixture.ixp_a)),
        "merged source IXP stays hidden"
    );
    let target = items
        .iter()
        .find(|item| item["id"].as_i64() == Some(fixture.ixp_target))
        .expect("target IXP");
    assert_eq!(target["declared_speed_mbps"], 100_000);

    let ixp_tile = tile_layers(&app, "network_ixps", 5, 21.03, 52.23, &jar).await;
    let ixp_props = feature_by_id(
        mvt_layer(&ixp_tile, "network_ixps"),
        "ixp_id",
        fixture.ixp_target,
    )
    .expect("target IXP tile feature");
    assert_eq!(
        mvt_prop(&ixp_props, "declared_speed_mbps").and_then(MvtValue::as_i64),
        Some(100_000)
    );
    assert!(
        feature_by_id(
            mvt_layer(&ixp_tile, "network_ixps"),
            "ixp_id",
            fixture.ixp_a
        )
        .is_none()
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn merged_city_boundaries_appear_in_detail_sources_and_boundary_mvt(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-mvt-boundary-merge",
        "admin password 123",
    )
    .await;
    let boundary_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_city_boundaries (
             city_id, source_key, external_id, boundary_type, name, country_code,
             geom, active
         ) VALUES (
             $1, 'OSM', 'test:boundary:merged', 'ADMIN', 'Merged Boundary', 'PL',
             ST_GeomFromText(
                 'MULTIPOLYGON(((21.0 52.2, 21.1 52.2, 21.1 52.3, 21.0 52.3, 21.0 52.2)))',
                 4326
             ),
             true
         ) RETURNING id",
    )
    .bind(fixture.pl_city)
    .fetch_one(&state.db)
    .await
    .expect("insert boundary for merged source city");
    let _ = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "merge city with boundary",
    )
    .await;

    let detail = get_json(
        &app,
        &format!("/api/infra/v1/network/cities/{}", fixture.de_city),
        &jar,
        ADMIN_IP,
    )
    .await;
    assert_eq!(detail["city"]["boundary_count"], 1);
    let sources: Vec<&str> = detail["city"]["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .map(|value| value.as_str().expect("source"))
        .collect();
    assert!(
        sources.contains(&"OSM"),
        "merged boundary source missing: {sources:?}"
    );
    let boundaries = detail["boundaries"].as_array().expect("boundaries");
    assert_eq!(boundaries.len(), 1);
    assert_eq!(boundaries[0]["id"], boundary_id);
    assert_eq!(boundaries[0]["name"], "Merged Boundary");

    let tile = tile_layers(&app, "network_city_boundaries", 5, 21.02, 52.23, &jar).await;
    let boundary_layer = mvt_layer(&tile, "network_city_boundaries");
    let props = feature_by_id(boundary_layer, "boundary_id", boundary_id)
        .expect("merged source boundary feature in target city tile");
    assert_eq!(
        mvt_prop(&props, "city_id").and_then(MvtValue::as_i64),
        Some(fixture.de_city)
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_network_rules_lists_only_active_ordered_rules_safely(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-rules-admin", "admin password 123").await;
    let admin_id: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE username = 'network-rules-admin'")
            .fetch_one(&state.db)
            .await
            .expect("admin id");

    let old_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, reason, active, created_at, updated_at
         ) VALUES ('APPROXIMATE', 'FACILITY', $1, 'old rule', true,
                   now() - interval '2 hours', now() - interval '2 hours')
         RETURNING id",
    )
    .bind(fixture.facility_a)
    .fetch_one(&state.db)
    .await
    .expect("insert old rule");
    let new_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, reason, active,
             created_at, updated_at
         ) VALUES ('MERGE', 'ROUTE', $1, $2, 'new rule', true,
                   now() - interval '1 hour', now() - interval '1 hour')
         RETURNING id",
    )
    .bind(fixture.route_a)
    .bind(fixture.route_target)
    .fetch_one(&state.db)
    .await
    .expect("insert new rule");
    // Same created_at as new_id but higher id: must sort before new_id.
    let tie_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, reason, active,
             created_at, updated_at
         ) SELECT 'MERGE', 'ROUTE', $1, $2, 'tie rule', true,
                  created_at, updated_at
         FROM network_curation_rules WHERE id = $3
         RETURNING id",
    )
    .bind(fixture.route_b)
    .bind(fixture.route_target)
    .bind(new_id)
    .fetch_one(&state.db)
    .await
    .expect("insert same-created_at tie rule");
    assert!(tie_id > new_id);
    let _inactive_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, reason, active, created_at, updated_at
         ) VALUES ('SUPPRESS', 'CITY', $1, 'inactive rule', false,
                   now() + interval '1 hour', now() + interval '1 hour')
         RETURNING id",
    )
    .bind(fixture.pl_city)
    .fetch_one(&state.db)
    .await
    .expect("insert inactive rule");

    let created = create_rule_via_api(
        &app,
        &jar,
        json!({
            "action": "DISMISS_CONFLICT",
            "entity_type": "CONFLICT",
            "conflict_key": "key123",
            "reason": "created rule",
        }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = body_json(created).await;
    let created_id = created["id"].as_i64().expect("created id");

    let response = get(&app, "/api/admin/network/rules", &jar, ADMIN_IP).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = body_json(response).await;
    assert_no_forbidden_keys(&body);
    let rules = body.as_array().expect("rules array");
    let ids: Vec<i64> = rules
        .iter()
        .map(|rule| rule["id"].as_i64().expect("rule id"))
        .collect();
    assert_eq!(ids, vec![created_id, tie_id, new_id, old_id]);
    assert_eq!(
        rules[1]["created_at"], rules[2]["created_at"],
        "tie rule shares created_at with new_id"
    );
    for rule in rules {
        assert_eq!(rule["active"], true);
        let mut keys: Vec<&str> = rule
            .as_object()
            .expect("rule object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "action",
                "active",
                "actor_user_id",
                "conflict_key",
                "created_at",
                "entity_id",
                "entity_type",
                "id",
                "reason",
                "target_id",
                "updated_at",
            ]
        );
    }
    assert_eq!(rules[0]["action"], "DISMISS_CONFLICT");
    assert_eq!(rules[0]["entity_type"], "CONFLICT");
    assert_eq!(rules[0]["entity_id"], Value::Null);
    assert_eq!(rules[0]["target_id"], Value::Null);
    assert_eq!(rules[0]["conflict_key"], "key123");
    assert_eq!(rules[0]["reason"], "created rule");
    assert_eq!(rules[0]["actor_user_id"], admin_id.to_string());
    assert_eq!(rules[0]["created_at"], created["created_at"]);
    assert_eq!(rules[0]["updated_at"], created["updated_at"]);
    assert_eq!(rules[1]["action"], "MERGE");
    assert_eq!(rules[1]["entity_type"], "ROUTE");
    assert_eq!(rules[1]["entity_id"], fixture.route_b);
    assert_eq!(rules[1]["target_id"], fixture.route_target);
    assert_eq!(rules[1]["reason"], "tie rule");
    assert_eq!(rules[2]["action"], "MERGE");
    assert_eq!(rules[2]["entity_type"], "ROUTE");
    assert_eq!(rules[2]["entity_id"], fixture.route_a);
    assert_eq!(rules[2]["target_id"], fixture.route_target);
    assert_eq!(rules[2]["conflict_key"], Value::Null);
    assert_eq!(rules[2]["reason"], "new rule");

    // The /api/v1 alias returns the same list.
    let alias = get_json(&app, "/api/v1/admin/network/rules", &jar, ADMIN_IP).await;
    assert_eq!(alias, body);
    assert!(!alias.to_string().contains("inactive rule"));

    // Deactivating a rule removes it from the active rules list.
    let deleted = send_json(
        &app,
        Method::DELETE,
        &format!("/api/admin/network/curation/{created_id}"),
        &jar,
        ADMIN_IP,
        true,
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::OK);
    let after = get_json(&app, "/api/admin/network/rules", &jar, ADMIN_IP).await;
    let after_ids: Vec<i64> = after
        .as_array()
        .expect("rules array")
        .iter()
        .map(|rule| rule["id"].as_i64().expect("rule id"))
        .collect();
    assert_eq!(after_ids, vec![tie_id, new_id, old_id]);
}
