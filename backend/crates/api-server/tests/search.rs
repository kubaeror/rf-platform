//! Unified search API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=... REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test search -- --ignored`
//!
//! The endpoint delegates to the existing list queries, so these tests use the
//! shared BTS, broadcast, and amateur fixtures together with local station and
//! external-register rows. Every source gate, the PZK opt-out, per-group limits,
//! literal LIKE escaping, and the no-`raw` rule are exercised here.

mod common;

use axum::Router;
use axum::http::header::CACHE_CONTROL;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::bts::{self, RAW_SENTINEL as BTS_RAW_SENTINEL};
use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.40";
const IP_VALIDATION: &str = "198.51.100.41";
const IP_GROUPS: &str = "198.51.100.42";
const IP_LIMITS: &str = "198.51.100.43";
const IP_GATES: &str = "198.51.100.44";
const IP_ESCAPE: &str = "198.51.100.45";
const IP_DIACRITICS: &str = "198.51.100.46";
const IP_RANKING: &str = "198.51.100.47";

const RAW_SENTINEL: &str = "RAW_SECRET_SEARCH";

struct Fixtures {
    station_id: Uuid,
    orange_bts_key: String,
    plus_bts_key: String,
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    let status = response.status();
    let cache_control = response
        .headers()
        .get(CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "{uri} failed: {body}");
    assert_eq!(
        cache_control.as_deref(),
        Some("no-store"),
        "{uri} must be non-cacheable"
    );
    body
}

fn array<'a>(body: &'a Value, key: &str) -> &'a Vec<Value> {
    body[key]
        .as_array()
        .unwrap_or_else(|| panic!("{key} array missing: {body}"))
}

fn contains_value(items: &[Value], key: &str, expected: &str) -> bool {
    items.iter().any(|item| item[key] == expected)
}

fn assert_no_raw(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize search response");
    assert!(
        !serialized.contains("\"raw\""),
        "search response must never select raw: {serialized}"
    );
    for sentinel in [
        RAW_SENTINEL,
        BTS_RAW_SENTINEL,
        common::broadcast::RAW_SENTINEL,
        common::amateur::RAW_SENTINEL,
    ] {
        assert!(
            !serialized.contains(sentinel),
            "internal raw sentinel leaked: {sentinel}"
        );
    }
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

async fn insert_station(
    pool: &PgPool,
    operator_id: i32,
    name: &str,
    callsign: &str,
    permit_number: &str,
    location_name: &str,
) -> Uuid {
    let key = format!("search-{}", Uuid::new_v4());
    let station_id: Uuid = sqlx::query_scalar(
        "INSERT INTO stations (
             business_key, source_type, source_record_id, permit_number, permit_status,
             operator_id, station_name, station_kind, network_type, location, location_name,
             location_precision, callsign, status, valid_from, valid_to, first_seen_snapshot,
             last_seen_snapshot, data_quality, occurrence_count, source_dataset, source_file,
             source_url, source_license, retrieved_at, row_hash
         ) VALUES (
             $1, 'RRL', $1, $2, 'ACTIVE', $3, $4, 'FB', 'FM',
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, $5,
             'EXACT', $6, 'ACTIVE', '2026-01-01', '2027-01-01', '2026-09-01',
             '2026-09-30', 'HIGH', 1, '1070', 'rrl.xlsx',
             'https://example.test/rrl.xlsx', 'CC BY 4.0', now(), $7
         ) RETURNING id",
    )
    .bind(&key)
    .bind(permit_number)
    .bind(operator_id)
    .bind(name)
    .bind(location_name)
    .bind(callsign)
    .bind(format!("{key:0<64}"))
    .fetch_one(pool)
    .await
    .expect("station");

    sqlx::query(
        "INSERT INTO station_sources
             (station_id, source_type, source_record_id, source_dataset, source_file,
              source_url, source_license, retrieved_at, raw, row_hash, occurrence_count)
         VALUES ($1, 'RRL', 'RRL/1', '1070', 'rrl.xlsx', 'https://example.test/rrl.xlsx',
                 'CC BY 4.0', now(), jsonb_build_object('marker', $2), $3, 1)",
    )
    .bind(station_id)
    .bind(RAW_SENTINEL)
    .bind(format!("{key}-source"))
    .execute(pool)
    .await
    .expect("station source");

    station_id
}

async fn insert_external_operator(pool: &PgPool, external_id: &str, name: &str) {
    sqlx::query(
        "INSERT INTO external_operators
             (source, external_id, name, nip, status, raw, license, attribution,
              confidence, fetched_at)
         VALUES ('UKE_TELECOM_OPERATORS', $1, $2, '5261040828', 'active',
                 jsonb_build_object('marker', $3), 'CC0 1.0',
                 'Urząd Komunikacji Elektronicznej', 'HIGH', now())",
    )
    .bind(external_id)
    .bind(name)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("external operator");
}

async fn insert_equipment(pool: &PgPool, external_id: &str, entity_name: &str) {
    sqlx::query(
        "INSERT INTO external_equipment
             (source, external_id, entity_name, raw, license, attribution,
              confidence, fetched_at)
         VALUES ('UKE_UNLICENSED_EQUIPMENT', $1, $2, jsonb_build_object('marker', $3),
                 'CC BY 4.0', 'Urząd Komunikacji Elektronicznej', 'HIGH', now())",
    )
    .bind(external_id)
    .bind(entity_name)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("equipment");
}

async fn seed_fixtures(pool: &PgPool) -> Fixtures {
    let operator_id = insert_operator(pool, "Orange Polska S.A.").await;
    let station_id = insert_station(
        pool,
        operator_id,
        "Alpha FM",
        "SP5ABC",
        "PERMIT-SEARCH-1",
        "Warszawa",
    )
    .await;

    // Additional stations that exercise per-group limits and rows that should
    // not be confused by wildcard characters.
    for index in 1..=3 {
        insert_station(
            pool,
            operator_id,
            &format!("CapToken Station {index}"),
            &format!("SQ9CAP{index}"),
            &format!("PERMIT-CAP-{index}"),
            "Kraków",
        )
        .await;
    }

    insert_external_operator(pool, "OP-ORANGE", "Orange Telekom").await;
    insert_external_operator(pool, "OP-PLAIN", "Plain Operator").await;
    for index in 1..=3 {
        insert_external_operator(
            pool,
            &format!("OP-CAP-{index}"),
            &format!("CapToken Operator {index}"),
        )
        .await;
    }

    insert_equipment(pool, "EQ-ORANGE", "Orange Radios").await;
    insert_equipment(pool, "EQ-WILD", "100% Radio_Test").await;
    for index in 1..=3 {
        insert_equipment(
            pool,
            &format!("EQ-CAP-{index}"),
            &format!("CapToken Equipment {index}"),
        )
        .await;
    }

    let bts = bts::seed(pool).await;
    common::broadcast::seed(pool).await;
    common::broadcast::seed_dvb(pool).await;
    common::amateur::seed(pool).await;

    Fixtures {
        station_id,
        orange_bts_key: bts.orange_key,
        plus_bts_key: bts.plus_key,
    }
}

async fn admin(pool: &PgPool, ip: &str, username: &str) -> (CookieJar, Router) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_admin(pool, &state, &app, ip, username, "search-test-password").await;
    (jar, app)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, "/api/v1/search?q=ab", &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "unauthorized");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_validates_query_and_limit(pool: PgPool) {
    let (jar, app) = admin(&pool, IP_VALIDATION, "search-validation-admin").await;
    let long_query = "a".repeat(101);

    let cases = [
        String::new(),
        "?q=".to_string(),
        "?q=%20%20".to_string(),
        "?q=a".to_string(),
        "?q=%20a%20".to_string(),
        format!("?q={long_query}"),
        "?q=ab&limit=0".to_string(),
        "?q=ab&limit=11".to_string(),
    ];

    for query in cases {
        let uri = format!("/api/v1/search{query}");
        let response = get(&app, &uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{uri}");
    }

    let body = get_json(&app, "/api/v1/search?q=%20ab%20", &jar, IP_VALIDATION).await;
    assert_eq!(body["query"], "ab");

    let max_query = "a".repeat(100);
    let response = get(
        &app,
        &format!("/api/v1/search?q={max_query}&limit=10"),
        &jar,
        IP_VALIDATION,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_matches_all_groups(pool: PgPool) {
    let fixtures = seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_GROUPS, "search-groups-admin").await;

    // Station name, callsign, operator, location, and permit all match.
    for query in ["Alpha", "SP5ABC", "Polska", "Warszawa", "PERMIT-SEARCH"] {
        let body = get_json(&app, &format!("/api/v1/search?q={query}"), &jar, IP_GROUPS).await;
        assert!(
            contains_value(
                array(&body, "stations"),
                "id",
                &fixtures.station_id.to_string()
            ),
            "station must match {query}: {body}"
        );
        assert_no_raw(&body);
    }

    let body = get_json(&app, "/api/v1/search?q=Orange&limit=10", &jar, IP_GROUPS).await;
    assert!(
        array(&body, "stations")
            .iter()
            .any(|station| station["id"] == fixtures.station_id.to_string()),
        "station matches by operator name: {body}"
    );
    assert!(
        contains_value(
            array(&body, "bts_sites"),
            "site_key",
            &fixtures.orange_bts_key
        ),
        "BTS match must be returned: {body}"
    );
    assert!(
        contains_value(array(&body, "operators"), "name", "Orange Telekom"),
        "operator match must be returned: {body}"
    );
    assert!(
        contains_value(array(&body, "equipment"), "entity_name", "Orange Radios"),
        "equipment match must be returned: {body}"
    );
    assert_no_raw(&body);

    let body = get_json(&app, "/api/v1/search?q=Warszawa&limit=10", &jar, IP_GROUPS).await;
    let broadcast = array(&body, "broadcast_sites");
    assert!(
        broadcast
            .iter()
            .any(|entry| entry["service"] == "DAB" && entry["site"]["external_id"] == "1001"),
        "DAB site match must be returned with its service: {body}"
    );
    assert!(
        broadcast
            .iter()
            .any(|entry| entry["service"] == "DVB" && entry["site"]["external_id"] == "2001"),
        "DVB site match must be returned with its service: {body}"
    );
    assert_no_raw(&body);

    let body = get_json(&app, "/api/v1/search?q=SP0E", &jar, IP_GROUPS).await;
    assert!(
        contains_value(array(&body, "amateur_nodes"), "callsign", "SP0E"),
        "amateur node match must be returned: {body}"
    );
    assert_no_raw(&body);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_limits_each_group(pool: PgPool) {
    seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_LIMITS, "search-limits-admin").await;

    let body = get_json(&app, "/api/v1/search?q=CapToken&limit=2", &jar, IP_LIMITS).await;
    assert_eq!(array(&body, "stations").len(), 2);
    assert_eq!(array(&body, "operators").len(), 2);
    assert_eq!(array(&body, "equipment").len(), 2);

    let body = get_json(&app, "/api/v1/search?q=MIX&limit=2", &jar, IP_LIMITS).await;
    assert_eq!(array(&body, "bts_sites").len(), 2);

    let body = get_json(&app, "/api/v1/search?q=SR&limit=2", &jar, IP_LIMITS).await;
    assert_eq!(array(&body, "amateur_nodes").len(), 2);

    let body = get_json(&app, "/api/v1/search?q=ul.&limit=3", &jar, IP_LIMITS).await;
    let broadcast = array(&body, "broadcast_sites");
    assert_eq!(broadcast.len(), 3);
    assert!(contains_value(broadcast, "service", "DAB"));
    assert!(contains_value(broadcast, "service", "DVB"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_respects_source_gates_and_optouts(pool: PgPool) {
    let fixtures = seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_GATES, "search-gates-admin").await;

    let body = get_json(&app, "/api/v1/search?q=Orange&limit=10", &jar, IP_GATES).await;
    assert!(!array(&body, "bts_sites").is_empty());
    assert!(!array(&body, "operators").is_empty());
    assert!(!array(&body, "equipment").is_empty());

    // Disabling BTS_MATCH hides canonical BTS results.
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'BTS_MATCH'")
        .execute(&pool)
        .await
        .expect("disable BTS_MATCH");
    let body = get_json(&app, "/api/v1/search?q=Orange&limit=10", &jar, IP_GATES).await;
    assert!(array(&body, "bts_sites").is_empty());
    assert!(!array(&body, "operators").is_empty());
    assert!(!array(&body, "equipment").is_empty());

    // Disabling the operator source hides only the operator group.
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'UKE_TELECOM_OPERATORS'")
        .execute(&pool)
        .await
        .expect("disable UKE_TELECOM_OPERATORS");
    let body = get_json(&app, "/api/v1/search?q=Orange&limit=10", &jar, IP_GATES).await;
    assert!(array(&body, "operators").is_empty());
    assert!(!array(&body, "equipment").is_empty());

    // A pending licence hides the equipment group.
    sqlx::query(
        "UPDATE source_catalog SET license_status = 'pending' WHERE key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .execute(&pool)
    .await
    .expect("pending UKE_UNLICENSED_EQUIPMENT");
    let body = get_json(&app, "/api/v1/search?q=Orange&limit=10", &jar, IP_GATES).await;
    assert!(array(&body, "equipment").is_empty());

    // DAB pending hides only DAB broadcast sites; DVB remains visible.
    let baseline = get_json(&app, "/api/v1/search?q=Warszawa&limit=10", &jar, IP_GATES).await;
    assert!(
        baseline["broadcast_sites"]
            .as_array()
            .expect("broadcast")
            .iter()
            .any(|entry| entry["service"] == "DAB")
    );
    assert!(
        baseline["broadcast_sites"]
            .as_array()
            .expect("broadcast")
            .iter()
            .any(|entry| entry["service"] == "DVB")
    );
    sqlx::query("UPDATE source_catalog SET license_status = 'pending' WHERE key = 'UKE_DAB'")
        .execute(&pool)
        .await
        .expect("pending UKE_DAB");
    let body = get_json(&app, "/api/v1/search?q=Warszawa&limit=10", &jar, IP_GATES).await;
    let broadcast = array(&body, "broadcast_sites");
    assert!(!broadcast.is_empty());
    assert!(!contains_value(broadcast, "service", "DAB"));
    assert!(contains_value(broadcast, "service", "DVB"));

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'UKE_DVB'")
        .execute(&pool)
        .await
        .expect("disable UKE_DVB");
    let body = get_json(&app, "/api/v1/search?q=Warszawa&limit=10", &jar, IP_GATES).await;
    assert!(array(&body, "broadcast_sites").is_empty());

    // PZK pending hides amateur nodes; a stored opt-out hides one node even
    // after the gate reopens.
    let body = get_json(&app, "/api/v1/search?q=SR0GOL", &jar, IP_GATES).await;
    assert!(contains_value(
        array(&body, "amateur_nodes"),
        "callsign",
        "SR0GOL"
    ));
    sqlx::query("UPDATE source_catalog SET license_status = 'pending' WHERE key = 'PZK'")
        .execute(&pool)
        .await
        .expect("pending PZK");
    let body = get_json(&app, "/api/v1/search?q=SR0GOL", &jar, IP_GATES).await;
    assert!(array(&body, "amateur_nodes").is_empty());

    sqlx::query("UPDATE source_catalog SET license_status = 'approved' WHERE key = 'PZK'")
        .execute(&pool)
        .await
        .expect("approve PZK");
    let external_id: String = sqlx::query_scalar(
        "SELECT external_id FROM amateur_nodes WHERE callsign = 'SR0GOL' LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("PZK node external id");
    sqlx::query("INSERT INTO amateur_optouts (network_id, external_id) VALUES ('PZK', $1)")
        .bind(external_id)
        .execute(&pool)
        .await
        .expect("opt out node");
    let body = get_json(&app, "/api/v1/search?q=SR0GOL", &jar, IP_GATES).await;
    assert!(array(&body, "amateur_nodes").is_empty());

    // Station search is not affected by source gates.
    let body = get_json(&app, "/api/v1/search?q=Alpha", &jar, IP_GATES).await;
    assert!(contains_value(
        array(&body, "stations"),
        "id",
        &fixtures.station_id.to_string()
    ));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_escapes_like_wildcards(pool: PgPool) {
    seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_ESCAPE, "search-escape-admin").await;

    for query in ["%%", "__"] {
        let body = get_json(&app, &format!("/api/v1/search?q={query}"), &jar, IP_ESCAPE).await;
        for group in [
            "stations",
            "bts_sites",
            "operators",
            "equipment",
            "broadcast_sites",
            "amateur_nodes",
        ] {
            assert!(
                array(&body, group).is_empty(),
                "{query} must not act as a wildcard in {group}: {body}"
            );
        }
    }

    let body = get_json(
        &app,
        "/api/v1/search?q=100%25%20Radio_Test",
        &jar,
        IP_ESCAPE,
    )
    .await;
    assert!(
        contains_value(array(&body, "equipment"), "entity_name", "100% Radio_Test"),
        "literal percent/underscore characters must still match: {body}"
    );

    let body = get_json(&app, "/api/v1/search?q=100_Radio", &jar, IP_ESCAPE).await;
    assert!(array(&body, "equipment").is_empty());

    insert_equipment(&pool, "EQ-BACKSLASH", "C:\\Radio").await;
    let body = get_json(&app, "/api/v1/search?q=C%3A%5CRadio", &jar, IP_ESCAPE).await;
    assert!(
        contains_value(array(&body, "equipment"), "entity_name", "C:\\Radio"),
        "a literal backslash in the query must match: {body}"
    );
    let body = get_json(&app, "/api/v1/search?q=C%3A_Radio", &jar, IP_ESCAPE).await;
    assert!(
        array(&body, "equipment").is_empty(),
        "an underscore must not match the backslash wildcard-style: {body}"
    );

    // Special-character queries still rank prefix matches first, then equal
    // similarity ties deterministically by name.
    insert_equipment(&pool, "EQ-WILD-ALPHA", "Alpha 100% Radio_Test").await;
    insert_equipment(&pool, "EQ-WILD-BRAVO", "Bravo 100% Radio_Test").await;
    let body = get_json(
        &app,
        "/api/v1/search?q=100%25%20Radio_Test&limit=10",
        &jar,
        IP_ESCAPE,
    )
    .await;
    let names: Vec<&str> = array(&body, "equipment")
        .iter()
        .map(|item| item["entity_name"].as_str().expect("entity_name"))
        .filter(|name| {
            [
                "100% Radio_Test",
                "Alpha 100% Radio_Test",
                "Bravo 100% Radio_Test",
            ]
            .contains(name)
        })
        .collect();
    assert_eq!(
        names,
        vec![
            "100% Radio_Test",
            "Alpha 100% Radio_Test",
            "Bravo 100% Radio_Test"
        ],
        "special-character prefix match must precede equal-similarity name ties: {body}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_normalizes_diacritics_across_groups(pool: PgPool) {
    let fixtures = seed_fixtures(&pool).await;
    let operator_id: i32 =
        sqlx::query_scalar("SELECT id FROM operators WHERE name = 'Orange Polska S.A.'")
            .fetch_one(&pool)
            .await
            .expect("station operator id");

    let lodz_station_id = insert_station(
        &pool,
        operator_id,
        "Łódź Radio",
        "SP7TST",
        "PERMIT-TEST-1",
        "Łódź",
    )
    .await;
    insert_external_operator(&pool, "OP-LODZ", "Łódź Telekom").await;
    insert_equipment(&pool, "EQ-LODZ", "Urządzenia Łódź").await;
    sqlx::query(
        "INSERT INTO amateur_nodes
             (network_id, external_id, callsign, name, modes, location_text,
              country_code, status, source_key, license, attribution, confidence,
              fetched_at, raw)
         VALUES ('PZK', 'LODZ-TEST-1', 'SP7LODZ', 'Łódź Repeater', ARRAY['FM'],
                 'Łódź', 'PL', 'on_air', 'PZK', 'CC BY 4.0',
                 'Polski Związek Krótkofalowców', 'HIGH', now(), '{}'::jsonb)",
    )
    .execute(&pool)
    .await
    .expect("diacritic amateur node");

    // Exercise the joined operator display name rather than `operator_key`:
    // the Plus site's key stays `plus` (and its site key has no "orange"), so
    // only the unaccent-normalized joined `operators.name = 'Oránge'` can
    // satisfy the search predicate.
    sqlx::query("UPDATE operators SET name = 'Oránge' WHERE name = 'Plus'")
        .execute(&pool)
        .await
        .expect("diacritic BTS operator name");
    let plus_operator_key: String =
        sqlx::query_scalar("SELECT operator_key FROM bts_sites WHERE site_key = $1")
            .bind(&fixtures.plus_bts_key)
            .fetch_one(&pool)
            .await
            .expect("plus BTS operator key");
    assert_eq!(plus_operator_key, "plus");
    assert!(!fixtures.plus_bts_key.to_lowercase().contains("orange"));

    let (jar, app) = admin(&pool, IP_DIACRITICS, "search-diacritics-admin").await;

    for query in ["lodz", "LODZ", "%C5%81%C3%B3d%C5%BA"] {
        let body = get_json(
            &app,
            &format!("/api/v1/search?q={query}&limit=10"),
            &jar,
            IP_DIACRITICS,
        )
        .await;
        assert!(
            contains_value(array(&body, "stations"), "id", &lodz_station_id.to_string()),
            "station name/location must match {query}: {body}"
        );
        assert!(
            contains_value(array(&body, "operators"), "name", "Łódź Telekom"),
            "operator must match {query}: {body}"
        );
        assert!(
            contains_value(array(&body, "equipment"), "entity_name", "Urządzenia Łódź"),
            "equipment must match {query}: {body}"
        );
        assert!(
            contains_value(array(&body, "amateur_nodes"), "callsign", "SP7LODZ"),
            "amateur node must match {query}: {body}"
        );
        assert!(
            array(&body, "broadcast_sites").iter().any(|entry| {
                entry["service"] == "DVB" && entry["site"]["city"].as_str() == Some("Łódź")
            }),
            "broadcast site must match {query}: {body}"
        );
        assert_no_raw(&body);
    }

    for query in ["orange", "Or%C3%A1nge"] {
        let body = get_json(
            &app,
            &format!("/api/v1/search?q={query}&limit=10"),
            &jar,
            IP_DIACRITICS,
        )
        .await;
        let matched = array(&body, "bts_sites")
            .iter()
            .find(|item| item["site_key"] == fixtures.plus_bts_key)
            .unwrap_or_else(|| {
                panic!("BTS joined operator name Oránge must match {query}: {body}")
            });
        assert_eq!(matched["operator_name"], "Oránge");
        assert_eq!(matched["operator_key"], "plus");
    }

    let body = get_json(
        &app,
        "/api/v1/search?q=KRAKOW&limit=10",
        &jar,
        IP_DIACRITICS,
    )
    .await;
    assert!(
        array(&body, "stations")
            .iter()
            .any(|station| station["location_name"].as_str() == Some("Kraków")),
        "krakow must match Kraków location names: {body}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_ranks_prefix_before_substring_then_similarity_and_name(pool: PgPool) {
    seed_fixtures(&pool).await;
    insert_equipment(&pool, "EQ-TIE-A", "Foo Beta").await;
    insert_equipment(&pool, "EQ-TIE-B", "Beta Foo").await;
    insert_equipment(&pool, "EQ-TIE-C", "Zeta Foo").await;

    let (jar, app) = admin(&pool, IP_RANKING, "search-ranking-admin").await;
    let body = get_json(&app, "/api/v1/search?q=foo&limit=10", &jar, IP_RANKING).await;
    let names: Vec<&str> = array(&body, "equipment")
        .iter()
        .map(|item| item["entity_name"].as_str().expect("entity_name"))
        .collect();
    assert_eq!(
        names,
        vec!["Foo Beta", "Beta Foo", "Zeta Foo"],
        "prefix match first, then equal-similarity tie by name ASC: {body}"
    );

    let limited = get_json(&app, "/api/v1/search?q=foo&limit=1", &jar, IP_RANKING).await;
    assert_eq!(array(&limited, "equipment").len(), 1);
    assert_eq!(array(&limited, "equipment")[0]["entity_name"], "Foo Beta");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn search_ranks_higher_trigram_similarity_before_name_tiebreak(pool: PgPool) {
    seed_fixtures(&pool).await;
    insert_equipment(&pool, "EQ-SIM-LOW", "Alpha Orange").await;
    insert_equipment(&pool, "EQ-SIM-HIGH", "ZZZ Orange ZZZ").await;

    // Sanity-check that the fixture genuinely exercises distinct similarity
    // values and that the lexicographically-earlier row has lower similarity.
    let low_similarity: f64 = sqlx::query_scalar(
        "SELECT similarity(rf_unaccent(lower($1)), rf_unaccent(lower($2)))::float8",
    )
    .bind("Alpha Orange")
    .bind("orange")
    .fetch_one(&pool)
    .await
    .expect("low similarity");
    let high_similarity: f64 = sqlx::query_scalar(
        "SELECT similarity(rf_unaccent(lower($1)), rf_unaccent(lower($2)))::float8",
    )
    .bind("ZZZ Orange ZZZ")
    .bind("orange")
    .fetch_one(&pool)
    .await
    .expect("high similarity");
    assert!(
        high_similarity > low_similarity,
        "fixture must have distinct trigram similarity: high={high_similarity} low={low_similarity}"
    );

    let (jar, app) = admin(&pool, IP_RANKING, "search-similarity-admin").await;
    let body = get_json(&app, "/api/v1/search?q=orange&limit=10", &jar, IP_RANKING).await;
    let names: Vec<&str> = array(&body, "equipment")
        .iter()
        .map(|item| item["entity_name"].as_str().expect("entity_name"))
        .collect();
    let high_position = names
        .iter()
        .position(|name| *name == "ZZZ Orange ZZZ")
        .expect("high-similarity row");
    let low_position = names
        .iter()
        .position(|name| *name == "Alpha Orange")
        .expect("low-similarity row");
    assert!(
        high_position < low_position,
        "higher similarity must win before name tiebreak: {names:?}"
    );
}
