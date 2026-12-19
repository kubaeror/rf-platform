//! Time-analytics API tests: BTS events feed and historical station diff.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test changes -- --ignored`
//!
//! `GET /api/v1/bts/events` is protected, gated on `BTS_MATCH`, sorts by
//! `created_at DESC, id DESC`, and never returns `summary` or raw payloads.
//! `GET /api/v1/stations/diff` reconstructs the latest state at or before
//! `from`/`to` from `station_state_history`, classifies ADDED/REMOVED/CHANGED/
//! UNCHANGED, and excludes unchanged rows from the paginated item list.

#![allow(clippy::too_many_arguments)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_EVENTS_AUTH: &str = "192.0.2.10";
const IP_EVENTS_LIST: &str = "192.0.2.11";
const IP_EVENTS_GATE: &str = "192.0.2.12";
const IP_DIFF_AUTH: &str = "192.0.2.20";
const IP_DIFF_DATA: &str = "192.0.2.21";
const IP_DIFF_SAME: &str = "192.0.2.23";
const IP_DIFF_BOUNDARY: &str = "192.0.2.24";

const EVENTS: &str = "/api/v1/bts/events";
const DIFF: &str = "/api/v1/stations/diff";
const EVENT_RAW_SENTINEL: &str = "RAW_SECRET_BTS_EVENT";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn sorted(mut values: Vec<String>) -> Vec<String> {
    values.sort();
    values
}

fn key(body: &Value) -> String {
    body["site_key"].as_str().expect("site_key").to_string()
}

fn station_ids(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["station_id"].as_str().expect("station_id").to_string())
        .collect()
}

fn item_for(body: &Value, station_id: Uuid) -> &Value {
    let expected = station_id.to_string();
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["station_id"] == expected)
        .unwrap_or_else(|| panic!("missing station {station_id}: {body}"))
}

async fn insert_bts_event(
    pool: &PgPool,
    event_type: &str,
    site_key: &str,
    operator_key: &str,
    match_state: &str,
    confidence: i16,
    match_method: Option<&str>,
    lat: f64,
    lon: f64,
    created_at: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO bts_site_events
             (event_type, site_key, operator_key, match_state, confidence,
              location, match_method, summary, created_at)
         VALUES (
             $1, $2, $3, $4, $5,
             ST_SetSRID(ST_MakePoint($7, $6), 4326)::geography,
             $8,
             jsonb_build_object('marker', $9::text),
             $10::timestamptz
         )
         RETURNING id",
    )
    .bind(event_type)
    .bind(site_key)
    .bind(operator_key)
    .bind(match_state)
    .bind(confidence)
    .bind(lat)
    .bind(lon)
    .bind(match_method)
    .bind(EVENT_RAW_SENTINEL)
    .bind(created_at)
    .fetch_one(pool)
    .await
    .expect("BTS event is inserted")
}

async fn seed_bts_events(pool: &PgPool) {
    insert_bts_event(
        pool,
        "BTS_NEW",
        "uke:0123456789abcdef",
        "orange",
        "UKE_ONLY",
        100,
        Some("uke_only"),
        52.2,
        21.0,
        "2026-12-01T09:00:00Z",
    )
    .await;
    insert_bts_event(
        pool,
        "BTS_CHANGED",
        "cell:42",
        "play",
        "MATCHED",
        87,
        Some("distance"),
        52.3,
        21.1,
        "2026-12-01T10:00:00Z",
    )
    .await;
    insert_bts_event(
        pool,
        "BTS_CHANGED",
        "uke:fedcba9876543210",
        "plus",
        "AMBIGUOUS",
        40,
        None,
        52.4,
        21.2,
        "2026-12-01T10:00:00Z",
    )
    .await;
    insert_bts_event(
        pool,
        "BTS_MATCH_CHANGED",
        "cell:42",
        "play",
        "MATCHED",
        92,
        Some("operator_alias"),
        52.3,
        21.1,
        "2026-12-01T11:00:00Z",
    )
    .await;
    insert_bts_event(
        pool,
        "BTS_EXPIRED",
        "cell:7",
        "t-mobile",
        "OPENCELLID_ONLY",
        0,
        None,
        51.9,
        20.9,
        "2026-12-01T12:00:00Z",
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn migration_0045_creates_time_analytics_indexes(pool: PgPool) {
    let expected = [
        (
            "station_state_history_snapshot_station_idx",
            "snapshot_date, station_id",
        ),
        (
            "station_channel_state_history_snapshot_station_idx",
            "snapshot_date, station_id",
        ),
        ("station_history_snapshot_date_idx", "snapshot_date"),
        ("bts_site_events_created_id_idx", "created_at DESC, id DESC"),
        (
            "bts_site_events_type_created_idx",
            "event_type, created_at DESC, id DESC",
        ),
    ];

    for (name, columns) in expected {
        let definition: String = sqlx::query_scalar(
            "SELECT indexdef FROM pg_indexes \
             WHERE schemaname = 'public' AND indexname = $1",
        )
        .bind(name)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing index {name}: {error}"));
        assert!(
            definition.contains(&format!("({columns})")),
            "{name} must be ({columns}): {definition}"
        );
        assert!(
            definition.contains("btree"),
            "{name} must be a btree index: {definition}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_events_require_auth_and_static_route_resolves(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    let response = get(&app, EVENTS, &jar, IP_EVENTS_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_EVENTS_AUTH,
        "changes-events-auth",
        "changes events auth password",
    )
    .await;

    // `/api/v1/bts/events` must resolve to the static feed route, not to the
    // `/api/v1/bts/{site_key}` detail handler (which would 404).
    let response = get(&app, EVENTS, &jar, IP_EVENTS_AUTH).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = body_json(response).await;
    assert_eq!(body["items"], json!([]));
    assert_eq!(body["total"], 0);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_events_filter_sort_paginate_and_omit_summary(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_EVENTS_LIST,
        "changes-events-list",
        "changes events list password",
    )
    .await;
    seed_bts_events(&state.db).await;

    let all = get_json(&app, EVENTS, &jar, IP_EVENTS_LIST).await;
    assert_eq!(all["total"], 5);
    assert_eq!(all["limit"], 50);
    assert_eq!(all["offset"], 0);
    let serialized = serde_json::to_string(&all).expect("serialize events");
    assert!(
        !serialized.contains(EVENT_RAW_SENTINEL),
        "event summary/raw must never leak: {serialized}"
    );
    assert!(
        !serialized.contains("\"summary\""),
        "summary is not an events API field: {serialized}"
    );

    let items = all["items"].as_array().expect("items");
    assert_eq!(items.len(), 5);
    let keys: Vec<(String, String)> = items
        .iter()
        .map(|item| {
            (
                item["created_at"].as_str().expect("created_at").to_string(),
                key(item),
            )
        })
        .collect();
    assert_eq!(
        keys,
        vec![
            ("2026-12-01T12:00:00Z".to_string(), "cell:7".to_string()),
            ("2026-12-01T11:00:00Z".to_string(), "cell:42".to_string()),
            (
                "2026-12-01T10:00:00Z".to_string(),
                "uke:fedcba9876543210".to_string()
            ),
            ("2026-12-01T10:00:00Z".to_string(), "cell:42".to_string()),
            (
                "2026-12-01T09:00:00Z".to_string(),
                "uke:0123456789abcdef".to_string()
            ),
        ],
        "created_at DESC, id DESC (ties by higher id)"
    );

    let first = &items[4];
    let mut first_keys: Vec<String> = first
        .as_object()
        .expect("event object")
        .keys()
        .cloned()
        .collect();
    first_keys.sort();
    assert_eq!(
        first_keys,
        vec![
            "confidence",
            "created_at",
            "event_type",
            "id",
            "location",
            "match_method",
            "match_state",
            "operator_key",
            "site_key",
        ]
    );
    assert_eq!(first["event_type"], "BTS_NEW");
    assert_eq!(first["site_key"], "uke:0123456789abcdef");
    assert_eq!(first["operator_key"], "orange");
    assert_eq!(first["match_state"], "UKE_ONLY");
    assert_eq!(first["confidence"], 100);
    assert_eq!(first["match_method"], "uke_only");
    assert_eq!(first["location"]["lat"], 52.2);
    assert_eq!(first["location"]["lon"], 21.0);
    assert!(first["id"].as_i64().is_some());

    let by_type = get_json(
        &app,
        &format!("{EVENTS}?event_type=BTS_CHANGED"),
        &jar,
        IP_EVENTS_LIST,
    )
    .await;
    assert_eq!(by_type["total"], 2);
    assert_eq!(
        sorted(
            by_type["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(key)
                .collect()
        ),
        vec!["cell:42".to_string(), "uke:fedcba9876543210".to_string()]
    );

    let by_site = get_json(
        &app,
        &format!("{EVENTS}?site_key=cell:42"),
        &jar,
        IP_EVENTS_LIST,
    )
    .await;
    assert_eq!(by_site["total"], 2);
    assert_eq!(
        sorted(
            by_site["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(key)
                .collect()
        ),
        vec!["cell:42".to_string(), "cell:42".to_string()]
    );
    assert_eq!(
        by_site["items"][0]["event_type"], "BTS_MATCH_CHANGED",
        "most recent cell:42 event first"
    );
    assert_eq!(by_site["items"][0]["match_method"], "operator_alias");

    let combined = get_json(
        &app,
        &format!("{EVENTS}?event_type=BTS_CHANGED&site_key=cell:42"),
        &jar,
        IP_EVENTS_LIST,
    )
    .await;
    assert_eq!(combined["total"], 1);
    assert_eq!(key(&combined["items"][0]), "cell:42");

    let page = get_json(
        &app,
        &format!("{EVENTS}?limit=2&offset=2"),
        &jar,
        IP_EVENTS_LIST,
    )
    .await;
    assert_eq!(page["total"], 5);
    assert_eq!(page["limit"], 2);
    assert_eq!(page["offset"], 2);
    assert_eq!(
        page["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(key)
            .collect::<Vec<_>>(),
        vec!["uke:fedcba9876543210".to_string(), "cell:42".to_string(),]
    );

    // Validation errors after auth.
    for query in [
        "event_type=BTS_UNKNOWN",
        "event_type=bts_changed",
        "event_type=BTS_NEW,BTS_CHANGED",
        "site_key=uke:not-hex",
        "site_key=uke:0123456789ABCDEF",
        "site_key=cell:abc",
        "site_key=cell:",
        "site_key=cell:-1",
    ] {
        let response = get(&app, &format!("{EVENTS}?{query}"), &jar, IP_EVENTS_LIST).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }
    for query in ["event_type=", "site_key=", "event_type=+++&site_key=+++"] {
        // Blank/whitespace values normalize to absent (existing API convention).
        let response = get(&app, &format!("{EVENTS}?{query}"), &jar, IP_EVENTS_LIST).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_events_gate_returns_empty_page_without_error(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_EVENTS_GATE,
        "changes-events-gate",
        "changes events gate password",
    )
    .await;
    seed_bts_events(&state.db).await;

    let enabled = get_json(&app, EVENTS, &jar, IP_EVENTS_GATE).await;
    assert_eq!(enabled["total"], 5);

    for (enabled, license_status) in [(false, "approved"), (true, "pending"), (true, "rejected")] {
        sqlx::query(
            "UPDATE source_catalog
             SET enabled = $1, license_status = $2
             WHERE key = 'BTS_MATCH'",
        )
        .bind(enabled)
        .bind(license_status)
        .execute(&state.db)
        .await
        .expect("BTS_MATCH gate update");

        let body = get_json(
            &app,
            &format!("{EVENTS}?limit=10&offset=20"),
            &jar,
            IP_EVENTS_GATE,
        )
        .await;
        assert_eq!(body["items"], json!([]));
        assert_eq!(body["total"], 0);
        assert_eq!(body["limit"], 10);
        assert_eq!(body["offset"], 20);
    }
}

async fn insert_state(
    pool: &PgPool,
    station_id: Uuid,
    snapshot_date: &str,
    station_name: &str,
    status: &str,
    operator_id: Option<i32>,
    teryt_code: Option<&str>,
    lat: f64,
    lon: f64,
    network_type: Option<&str>,
    callsign: Option<&str>,
    source_type: &str,
) {
    sqlx::query(
        "INSERT INTO station_state_history
             (station_id, snapshot_date, business_key, source_type,
              station_name, station_kind, network_type, location,
              location_precision, teryt_code, callsign, status, operator_id)
         VALUES (
             $1, $2::date, $3, $4,
             $5, 'FB', $6, ST_SetSRID(ST_MakePoint($8, $7), 4326)::geography,
             'EXACT', $9, $10, $11::station_status, $12
         )",
    )
    .bind(station_id)
    .bind(snapshot_date)
    .bind(station_id.to_string())
    .bind(source_type)
    .bind(station_name)
    .bind(network_type)
    .bind(lat)
    .bind(lon)
    .bind(teryt_code)
    .bind(callsign)
    .bind(status)
    .bind(operator_id)
    .execute(pool)
    .await
    .expect("station state row is inserted");
}

fn uuid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

struct DiffFixtures {
    added: Uuid,
    removed: Uuid,
    changed_all: Uuid,
    moved_only: Uuid,
    tolerant: Uuid,
    steady: Uuid,
}

async fn seed_station_history(pool: &PgPool) -> DiffFixtures {
    let added = uuid(1);
    let removed = uuid(2);
    let changed_all = uuid(3);
    let moved_only = uuid(4);
    let tolerant = uuid(5);
    let steady = uuid(6);

    // ADDED: no state at/before from, present at to.
    insert_state(
        pool,
        added,
        "2026-02-01",
        "Added Site",
        "ACTIVE",
        Some(1),
        Some("146501"),
        52.2297,
        21.0122,
        Some("FM"),
        Some("SP5ADD"),
        "RRL",
    )
    .await;

    // REMOVED: the station is present at `from` and expires at `to` (the
    // ingestor's marker for a station missing from the source). It has no live
    // `stations` row, so its history-only visibility is exercised too.
    insert_state(
        pool,
        removed,
        "2026-01-01",
        "Removed Site",
        "ACTIVE",
        Some(2),
        Some("126101"),
        50.0647,
        19.9445,
        Some("DAB"),
        Some("TVP1"),
        "BROADCAST_TV",
    )
    .await;
    insert_state(
        pool,
        removed,
        "2026-02-01",
        "Removed Site (expired)",
        "EXPIRED",
        Some(2),
        Some("126101"),
        50.0647,
        19.9445,
        Some("DAB"),
        Some("TVP1"),
        "BROADCAST_TV",
    )
    .await;

    // CHANGED: every compared field differs (reactivated from EXPIRED).
    insert_state(
        pool,
        changed_all,
        "2026-01-01",
        "Stale Name",
        "EXPIRED",
        Some(1),
        Some("146501"),
        52.2297,
        21.0122,
        Some("FM"),
        Some("SP5ABC"),
        "RRL",
    )
    .await;
    insert_state(
        pool,
        changed_all,
        "2026-02-01",
        "New Name",
        "ACTIVE",
        Some(2),
        Some("126101"),
        52.2397,
        21.0222,
        Some("DMR"),
        Some("SQ9XYZ"),
        "GSM",
    )
    .await;
    // A same-date older duplicate at `from` must be ignored in favor of the
    // newest id (DISTINCT ON id DESC). It differs in a compared field
    // (`status` ACTIVE vs EXPIRED), so choosing the older row would change the
    // classification and from_status assertions below.
    insert_state(
        pool,
        changed_all,
        "2026-01-01",
        "Older Duplicate",
        "ACTIVE",
        Some(1),
        Some("146501"),
        52.2297,
        21.0122,
        Some("FM"),
        Some("SP5ABC"),
        "RRL",
    )
    .await;
    insert_state(
        pool,
        changed_all,
        "2026-01-01",
        "Stale Name",
        "EXPIRED",
        Some(1),
        Some("146501"),
        52.2297,
        21.0122,
        Some("FM"),
        Some("SP5ABC"),
        "RRL",
    )
    .await;

    // CHANGED only by a location move of ~5 m.
    insert_state(
        pool,
        moved_only,
        "2026-01-01",
        "Moved Site",
        "ACTIVE",
        Some(1),
        Some("146501"),
        52.0,
        21.0,
        Some("LTE"),
        None,
        "GSM",
    )
    .await;
    insert_state(
        pool,
        moved_only,
        "2026-02-01",
        "Moved Site",
        "ACTIVE",
        Some(1),
        Some("146501"),
        52.0 + 0.0001,
        21.0,
        Some("LTE"),
        None,
        "GSM",
    )
    .await;

    // UNCHANGED: a sub-metre location drift is within the 1 m tolerance.
    insert_state(
        pool,
        tolerant,
        "2026-01-01",
        "Tolerant Site",
        "ACTIVE",
        Some(3),
        Some("146501"),
        52.1,
        21.1,
        Some("NR"),
        None,
        "GSM",
    )
    .await;
    insert_state(
        pool,
        tolerant,
        "2026-02-01",
        "Tolerant Site",
        "ACTIVE",
        Some(3),
        Some("146501"),
        52.1 + 0.000001,
        21.1,
        Some("NR"),
        None,
        "GSM",
    )
    .await;

    // UNCHANGED: identical snapshots.
    for date in ["2026-01-01", "2026-02-01"] {
        insert_state(
            pool,
            steady,
            date,
            "Steady Site",
            "ACTIVE",
            Some(1),
            Some("146501"),
            53.0,
            22.0,
            Some("FM"),
            Some("SP5STE"),
            "RRL",
        )
        .await;
    }

    DiffFixtures {
        added,
        removed,
        changed_all,
        moved_only,
        tolerant,
        steady,
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stations_diff_requires_auth_and_validates_dates(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    let response = get(
        &app,
        &format!("{DIFF}?from=2026-01-01&to=2026-02-01"),
        &jar,
        IP_DIFF_AUTH,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DIFF_AUTH,
        "changes-diff-auth",
        "changes diff auth password",
    )
    .await;

    for query in [
        "",
        "from=2026-01-01",
        "to=2026-02-01",
        "from=&to=2026-02-01",
        "from=not-a-date&to=2026-02-01",
        "from=2026-01-01&to=2026-13-01",
        "from=2026-02-01&to=2026-01-01",
        "from=2015-01-01&to=2026-01-01",
        "from=2026-01-01&to=2026-02-01&limit=0",
        "from=2026-01-01&to=2026-02-01&offset=abc",
    ] {
        let response = get(&app, &format!("{DIFF}?{query}"), &jar, IP_DIFF_AUTH).await;
        if query.contains("limit=0") {
            // limit is clamped to the documented 1..200 range, not rejected.
            assert_eq!(response.status(), StatusCode::OK, "{query}");
        } else {
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
        }
    }

    // Static `/stations/diff` resolves before `/stations/{id}`; the valid page
    // shape (and not a UUID path rejection) proves the route ordering.
    let body = get_json(
        &app,
        &format!("{DIFF}?from=2026-01-01&to=2026-02-01"),
        &jar,
        IP_DIFF_AUTH,
    )
    .await;
    assert_eq!(body["from"], "2026-01-01");
    assert_eq!(body["to"], "2026-02-01");
    assert_eq!(body["items"], json!([]));
    assert_eq!(body["total"], 0);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);

    // The 3660-day inclusive maximum is accepted.
    let response = get(
        &app,
        &format!("{DIFF}?from=2016-01-01&to=2026-01-01"),
        &jar,
        IP_DIFF_AUTH,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a range of 3653 days is within the 3660-day limit"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stations_diff_classifies_changes_and_paginates(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DIFF_DATA,
        "changes-diff-data",
        "changes diff data password",
    )
    .await;
    let fixtures = seed_station_history(&state.db).await;

    let body = get_json(
        &app,
        &format!("{DIFF}?from=2026-01-01&to=2026-02-01"),
        &jar,
        IP_DIFF_DATA,
    )
    .await;
    assert_eq!(body["from"], "2026-01-01");
    assert_eq!(body["to"], "2026-02-01");
    assert_eq!(body["total"], 4, "added + removed + changed");
    assert_eq!(body["totals"]["added"], 1);
    assert_eq!(body["totals"]["removed"], 1);
    assert_eq!(body["totals"]["changed"], 2);
    assert_eq!(body["totals"]["unchanged"], 2);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);

    let expected_ids: Vec<String> = [
        fixtures.added,
        fixtures.removed,
        fixtures.changed_all,
        fixtures.moved_only,
    ]
    .iter()
    .map(Uuid::to_string)
    .collect();
    assert_eq!(
        station_ids(&body),
        expected_ids,
        "items exclude UNCHANGED and sort by station_id"
    );
    let ids: Vec<String> = station_ids(&body);
    let mut sorted_ids = ids.clone();
    sorted_ids.sort();
    assert_eq!(ids, sorted_ids);

    let added = item_for(&body, fixtures.added);
    assert_eq!(added["change_kind"], "ADDED");
    assert_eq!(added["station_name"], "Added Site");
    assert_eq!(added["changed_fields"], json!([]));
    assert!(added["from_status"].is_null());
    assert_eq!(added["to_status"], "ACTIVE");
    assert!(added["from_location"].is_null());
    assert_eq!(added["to_location"]["lat"], 52.2297);
    assert_eq!(added["to_location"]["lon"], 21.0122);
    assert_eq!(added["teryt_code"], "146501");
    assert_eq!(added["operator_id"], 1);
    assert_eq!(added["source_type"], "RRL");

    let removed = item_for(&body, fixtures.removed);
    assert_eq!(removed["change_kind"], "REMOVED");
    assert_eq!(removed["station_name"], "Removed Site");
    assert_eq!(removed["changed_fields"], json!([]));
    assert_eq!(removed["from_status"], "ACTIVE");
    assert_eq!(removed["to_status"], "EXPIRED");
    assert_eq!(removed["from_location"]["lat"], 50.0647);
    assert_eq!(removed["to_location"]["lat"], 50.0647);
    assert_eq!(removed["teryt_code"], "126101");
    assert_eq!(removed["operator_id"], 2);
    assert_eq!(removed["source_type"], "BROADCAST_TV");

    let changed = item_for(&body, fixtures.changed_all);
    assert_eq!(changed["change_kind"], "CHANGED");
    assert_eq!(changed["station_name"], "New Name", "name from `to`");
    assert_eq!(
        changed["changed_fields"],
        json!([
            "status",
            "station_name",
            "operator_id",
            "teryt_code",
            "location",
            "network_type",
            "callsign",
            "source_type"
        ])
    );
    assert_eq!(changed["from_status"], "EXPIRED");
    assert_eq!(changed["to_status"], "ACTIVE");
    assert_eq!(changed["from_location"]["lat"], 52.2297);
    assert_eq!(changed["to_location"]["lat"], 52.2397);
    assert_eq!(changed["teryt_code"], "126101");
    assert_eq!(changed["operator_id"], 2);
    assert_eq!(changed["source_type"], "GSM");

    let moved = item_for(&body, fixtures.moved_only);
    assert_eq!(moved["change_kind"], "CHANGED");
    assert_eq!(moved["changed_fields"], json!(["location"]));

    // UNCHANGED stations (including the sub-metre drift) are excluded.
    for unchanged in [fixtures.tolerant, fixtures.steady] {
        assert!(
            !station_ids(&body).contains(&unchanged.to_string()),
            "unchanged station {unchanged} must not be listed"
        );
    }

    // Pagination keeps totals across all rows and never leaks UNCHANGED.
    let page_a = get_json(
        &app,
        &format!("{DIFF}?from=2026-01-01&to=2026-02-01&limit=2&offset=0"),
        &jar,
        IP_DIFF_DATA,
    )
    .await;
    assert_eq!(page_a["total"], 4);
    assert_eq!(page_a["limit"], 2);
    assert_eq!(page_a["offset"], 0);
    assert_eq!(station_ids(&page_a), expected_ids[..2]);
    assert_eq!(page_a["totals"]["unchanged"], 2);

    let page_b = get_json(
        &app,
        &format!("{DIFF}?from=2026-01-01&to=2026-02-01&limit=2&offset=2"),
        &jar,
        IP_DIFF_DATA,
    )
    .await;
    assert_eq!(page_b["total"], 4);
    assert_eq!(station_ids(&page_b), expected_ids[2..]);

    let past_end = get_json(
        &app,
        &format!("{DIFF}?from=2026-01-01&to=2026-02-01&limit=2&offset=10"),
        &jar,
        IP_DIFF_DATA,
    )
    .await;
    assert_eq!(past_end["items"], json!([]));
    assert_eq!(past_end["total"], 4);
    assert_eq!(past_end["totals"]["added"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stations_diff_identical_dates_has_zero_changes(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DIFF_SAME,
        "changes-diff-same",
        "changes diff same password",
    )
    .await;
    seed_station_history(&state.db).await;

    let body = get_json(
        &app,
        &format!("{DIFF}?from=2026-02-01&to=2026-02-01"),
        &jar,
        IP_DIFF_SAME,
    )
    .await;
    assert_eq!(body["items"], json!([]));
    assert_eq!(body["total"], 0);
    assert_eq!(body["totals"]["added"], 0);
    assert_eq!(body["totals"]["removed"], 0);
    assert_eq!(body["totals"]["changed"], 0);
    assert_eq!(
        body["totals"]["unchanged"], 6,
        "all stations present at the snapshot, including the expired one, are unchanged"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_diff_location_tolerance_matches_spherical_boundary(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DIFF_BOUNDARY,
        "changes-diff-boundary",
        "changes diff boundary password",
    )
    .await;

    // At 52°N the WGS84 ellipsoid distance differs from the spherical
    // ST_DistanceSphere distance by ~0.06%. A 0.9995 m spherical move must stay
    // within the 1 m tolerance (old ST_DWithin(..., 1) geography/swle used the
    // spheroid and marked it changed), while a 1.001 m move is outside.
    let within = uuid(7);
    let outside = uuid(8);
    let degrees_per_metre = 180.0 / (std::f64::consts::PI * 6_371_008.8);
    let base_lat = 52.0;
    let lon = 21.0;
    for (id, offset_m) in [(within, 0.9995), (outside, 1.001)] {
        insert_state(
            &pool,
            id,
            "2026-01-01",
            "Boundary Site",
            "ACTIVE",
            Some(1),
            Some("146501"),
            base_lat,
            lon,
            Some("FM"),
            Some("SP5BND"),
            "RRL",
        )
        .await;
        insert_state(
            &pool,
            id,
            "2026-02-01",
            "Boundary Site",
            "ACTIVE",
            Some(1),
            Some("146501"),
            base_lat + offset_m * degrees_per_metre,
            lon,
            Some("FM"),
            Some("SP5BND"),
            "RRL",
        )
        .await;
    }

    let body = get_json(
        &app,
        &format!("{DIFF}?from=2026-01-01&to=2026-02-01"),
        &jar,
        IP_DIFF_BOUNDARY,
    )
    .await;
    assert_eq!(body["total"], 1, "{body}");
    assert_eq!(body["totals"]["changed"], 1, "{body}");
    assert_eq!(body["totals"]["unchanged"], 1, "{body}");
    assert_eq!(station_ids(&body), vec![outside.to_string()]);
    assert_eq!(
        item_for(&body, outside)["changed_fields"],
        json!(["location"])
    );
}
