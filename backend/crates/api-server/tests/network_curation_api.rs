//! Admin network data-quality, curation, audit, public-curation application,
//! MVT curation, and network favorites API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_curation_api -- --ignored`

mod common;

use axum::Router;
use axum::http::header::CONTENT_TYPE;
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
