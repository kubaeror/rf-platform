//! Shared fixtures and HTTP helpers for the Wave 7 network history, trends
//! and watchlist API/gate tests.
//!
//! Every row is synthetic and inserted with SQL; no worker or upstream network
//! is used. The seed includes gated approved sources, pending/disabled and
//! consent-required sources, change events across dates/types with seeded
//! unsafe JSON keys (to verify response sanitization), trend series with
//! ordering/range/dedup cases, and snapshots.

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::{AppState, Role, app};

use super::{CookieJar, login_ok, request, seed_user, send, state};

#[allow(unused_imports)]
pub use super::network_routes::{get, get_error, get_json, set_source_gate};

pub const CHANGES: &str = "/api/infra/v1/network/changes";
pub const TRENDS: &str = "/api/v1/analytics/network/trends";
pub const WATCHLIST: &str = "/api/infra/v1/network/watchlist";

pub const SRC_A: &str = "TEST_HISTORY_APPROVED_A";
pub const SRC_B: &str = "TEST_HISTORY_APPROVED_B";
pub const SRC_PENDING: &str = "TEST_HISTORY_PENDING";
pub const SRC_DISABLED: &str = "TEST_HISTORY_DISABLED";
pub const SRC_CONSENT: &str = "TEST_HISTORY_CONSENT_REQUIRED";

pub const HISTORY_NOTICE: &str = "Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.";
pub const COVERAGE_MEDIAN_NOTICE: &str = "Metryki pokrycia (coverage_*_pct) to mediana udziału jednostek LAU (COVERAGE_PCT, percent_median_units) bez ważenia liczbą lokali — brak danych nie oznacza braku pokrycia.";
pub const AS_OF_HISTORY_MESSAGE: &str = "as_of is not supported for history data; use from and to";

pub const SECRET_EMAIL: &str = "secret@example.test";
pub const SECRET_PHONE: &str = "+48123456789";
pub const SECRET_ADDRESS: &str = "ul. Testowa 1";
pub const SECRET_POSTCODE: &str = "00-001";
pub const SECRET_RAW: &str = "RAW_PAYLOAD_SHOULD_NOT_LEAK";
pub const SECRET_LAT: &str = "51.987654";
pub const SECRET_LON: &str = "21.123456";

pub const FORBIDDEN_KEYS: [&str; 39] = [
    "raw",
    "raw_payload",
    "payload",
    "email",
    "phone",
    "contact",
    "contact_email",
    "contact_phone",
    "address",
    "address1",
    "address2",
    "street",
    "postcode",
    "postal_code",
    "lat",
    "lon",
    "latitude",
    "longitude",
    "coordinates",
    "geom",
    "geometry",
    "notes",
    "note",
    "secret",
    "token",
    "password",
    "ip",
    "ip_address",
    "ipaddr4",
    "ipaddr6",
    "consent_reference",
    "consent_date",
    "privacy_review",
    "target_endpoint",
    "user_id",
    "uuid",
    "website_url",
    "lat_deg",
    "locations",
];

fn assert_no_forbidden_keys_recursive(value: &Value) {
    match value {
        Value::Object(map) => {
            for (key, nested) in map {
                assert!(
                    !FORBIDDEN_KEYS.contains(&key.as_str()),
                    "forbidden key {key} leaked: {value}"
                );
                assert_no_forbidden_keys_recursive(nested);
            }
        }
        Value::Array(items) => {
            for item in items {
                assert_no_forbidden_keys_recursive(item);
            }
        }
        _ => {}
    }
}

pub fn assert_no_forbidden_history_payload(body: &Value) {
    assert_no_forbidden_keys_recursive(body);
    let serialized = serde_json::to_string(body).expect("serialize body");
    for secret in [
        SECRET_EMAIL,
        SECRET_PHONE,
        SECRET_ADDRESS,
        SECRET_POSTCODE,
        SECRET_RAW,
        SECRET_LAT,
        SECRET_LON,
    ] {
        assert!(
            !serialized.contains(secret),
            "seeded sensitive value {secret} leaked: {serialized}"
        );
    }
    for literal in ["\"location\"", "\"raw\"", "\"email\""] {
        assert!(
            !serialized.contains(literal),
            "forbidden nested payload {literal} leaked: {serialized}"
        );
    }
}

pub async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    jar: &CookieJar,
    ip: &str,
    with_csrf: bool,
    body: Option<Value>,
) -> Response {
    send(app, request(method, uri, ip, jar, with_csrf, body)).await
}

pub async fn login_user(
    pool: &PgPool,
    ip: &str,
    username: &str,
    password: &str,
) -> (AppState, Router, CookieJar, Uuid) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let id = seed_user(pool, username, password, Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(&state, &app, &mut jar, ip, username, password).await;
    let status = response.status();
    let body = super::body_text(response).await;
    assert_eq!(status, StatusCode::OK, "user login failed: {body}");
    (state, app, jar, id)
}

pub async fn login_existing_user(
    state: &AppState,
    app: &Router,
    pool: &PgPool,
    ip: &str,
    username: &str,
    password: &str,
) -> (CookieJar, Uuid) {
    let id = seed_user(pool, username, password, Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(state, app, &mut jar, ip, username, password).await;
    let status = response.status();
    let body = super::body_text(response).await;
    assert_eq!(status, StatusCode::OK, "user login failed: {body}");
    (jar, id)
}

pub fn at(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Utc> {
    date.and_hms_opt(hour, minute, 0)
        .expect("valid fixed time")
        .and_utc()
}

pub async fn ensure_source(
    pool: &PgPool,
    key: &str,
    enabled: bool,
    license_status: &str,
    consent_required: bool,
) {
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, terms_url, privacy_review,
             enabled, auth_mode, key_free, license_status, consent_required,
             data_freshness, refresh_interval_secs, daily_budget, stale_after_secs,
             confidence
         ) VALUES (
             $1, $2, 'NETWORK_INFRA', 'Test licence', 'Test attribution',
             'https://example.test/terms', 'Brak danych osobowych; syntetyczny test',
             $3, 'FREE_NO_KEY', true, $4, $5, 'WEEKLY', 3600, 4, 1209600, 'LOW'
         )
         ON CONFLICT (key) DO UPDATE SET
             enabled = EXCLUDED.enabled,
             license_status = EXCLUDED.license_status,
             consent_required = EXCLUDED.consent_required",
    )
    .bind(key)
    .bind(format!("Synthetic history source {key}"))
    .bind(enabled)
    .bind(license_status)
    .bind(consent_required)
    .execute(pool)
    .await
    .expect("insert synthetic history source");
}

pub async fn set_source_consent(
    pool: &PgPool,
    key: &str,
    reference: Option<&str>,
    date: Option<NaiveDate>,
) {
    sqlx::query(
        "UPDATE source_catalog
         SET consent_reference = $2, consent_date = $3
         WHERE key = $1",
    )
    .bind(key)
    .bind(reference)
    .bind(date)
    .execute(pool)
    .await
    .expect("set source consent");
}

/// Approves a consent-required source with complete written-consent evidence
/// (the schema constraint forbids approved+consent_required without it).
pub async fn approve_with_consent(pool: &PgPool, key: &str, reference: &str, date: NaiveDate) {
    sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved',
             consent_required = true,
             consent_reference = $2,
             consent_date = $3
         WHERE key = $1",
    )
    .bind(key)
    .bind(reference)
    .bind(date)
    .execute(pool)
    .await
    .expect("approve source with written consent");
}

/// Returns a consent-required source to pending without evidence (hidden).
pub async fn suspend_consent_source(pool: &PgPool, key: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'pending',
             consent_required = true,
             consent_reference = NULL,
             consent_date = NULL
         WHERE key = $1",
    )
    .bind(key)
    .execute(pool)
    .await
    .expect("suspend consent source");
}

pub async fn insert_watchdog(pool: &PgPool, user_id: Uuid, name: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, center_point,
             radius_meters, event_types, is_active
         ) VALUES (
             $1, $2, 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/1/token',
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
             50000, ARRAY['STATION_NEW'], true
         ) RETURNING id",
    )
    .bind(user_id)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert history watchdog")
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_watchlist_row(
    pool: &PgPool,
    user_id: Uuid,
    watchdog_id: Uuid,
    entity_type: &str,
    entity_key: &str,
    change_filter: &str,
    active: bool,
    created_at: DateTime<Utc>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_watchlist (
             user_id, watchdog_id, entity_type, entity_key, change_filter,
             active, created_at, updated_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
         RETURNING id",
    )
    .bind(user_id)
    .bind(watchdog_id)
    .bind(entity_type)
    .bind(entity_key)
    .bind(change_filter)
    .bind(active)
    .bind(created_at)
    .fetch_one(pool)
    .await
    .expect("insert network watchlist row")
}

#[allow(clippy::too_many_arguments)]
async fn insert_change(
    pool: &PgPool,
    entity_type: &str,
    entity_id: i64,
    entity_key: Option<&str>,
    source_key: &str,
    change_kind: &str,
    changed_fields: &[&str],
    before: Value,
    after: Value,
    snapshot_date: NaiveDate,
    created_at: DateTime<Utc>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_change_events (
             entity_type, entity_id, entity_key, source_key, change_kind,
             changed_fields, before, after, snapshot_date, created_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         RETURNING id",
    )
    .bind(entity_type)
    .bind(entity_id)
    .bind(entity_key)
    .bind(source_key)
    .bind(change_kind)
    .bind(
        changed_fields
            .iter()
            .map(|field| (*field).to_string())
            .collect::<Vec<_>>(),
    )
    .bind(before)
    .bind(after)
    .bind(snapshot_date)
    .bind(created_at)
    .fetch_one(pool)
    .await
    .expect("insert network change event")
}

#[allow(clippy::too_many_arguments)]
async fn insert_snapshot(
    pool: &PgPool,
    entity_type: &str,
    entity_id: i64,
    source_key: &str,
    snapshot_date: NaiveDate,
    safe_state: Value,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_entity_snapshots (
             entity_type, entity_id, source_key, snapshot_date, safe_state, active
         ) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(entity_type)
    .bind(entity_id)
    .bind(source_key)
    .bind(snapshot_date)
    .bind(safe_state)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert network entity snapshot");
}

#[allow(clippy::too_many_arguments)]
async fn insert_trend(
    pool: &PgPool,
    entity_type: &str,
    entity_key: &str,
    metric: &str,
    period_date: NaiveDate,
    value: f64,
    unit: &str,
    source_key: &str,
    active: bool,
    fetched_at: DateTime<Utc>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_trend_points (
             entity_type, entity_key, metric, period_date, value, unit,
             source_key, active, fetched_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id",
    )
    .bind(entity_type)
    .bind(entity_key)
    .bind(metric)
    .bind(period_date)
    .bind(value)
    .bind(unit)
    .bind(source_key)
    .bind(active)
    .bind(fetched_at)
    .fetch_one(pool)
    .await
    .expect("insert network trend point")
}

pub struct HistoryFixture {
    pub today: NaiveDate,
    pub change_route_updated: i64,
    pub change_route_same_date: i64,
    pub change_tie_older: i64,
    pub change_tie_newer: i64,
    pub change_route_created: i64,
    pub change_ixp_nested: i64,
    pub change_old: i64,
    pub change_pending: i64,
    pub change_disabled: i64,
    pub change_consent: i64,
}

pub async fn seed_history(pool: &PgPool) -> HistoryFixture {
    ensure_source(pool, SRC_A, true, "approved", false).await;
    ensure_source(pool, SRC_B, true, "approved", false).await;
    ensure_source(pool, SRC_PENDING, true, "pending", false).await;
    ensure_source(pool, SRC_DISABLED, false, "approved", false).await;
    ensure_source(pool, SRC_CONSENT, true, "pending", true).await;

    let today = Utc::now().date_naive();

    // Snapshots exist for the worker's history layer but are never exposed by
    // the API (only gated change events and trend points are read).
    insert_snapshot(
        pool,
        "ROUTE",
        1001,
        SRC_A,
        today - Duration::days(1),
        json!({"status": "ACTIVE", "capacity_gbps": 500.0, "has_location": true}),
        true,
    )
    .await;
    insert_snapshot(
        pool,
        "ROUTE",
        1001,
        SRC_A,
        today - Duration::days(3),
        json!({"status": "ACTIVE", "capacity_gbps": 400.0}),
        true,
    )
    .await;
    insert_snapshot(
        pool,
        "CITY",
        9001,
        SRC_PENDING,
        today - Duration::days(2),
        json!({"status": "ACTIVE"}),
        true,
    )
    .await;

    // Visible route history with seeded unsafe keys/values that the API must
    // strip from `before`, `after` and `changed_fields`.
    let change_route_updated = insert_change(
        pool,
        "ROUTE",
        1001,
        Some("1001"),
        SRC_A,
        "UPDATED",
        &["capacity_gbps", "status", "email"],
        json!({
            "capacity_gbps": 400.0,
            "status": "ACTIVE",
            "email": SECRET_EMAIL,
            "raw": SECRET_RAW
        }),
        json!({
            "capacity_gbps": 500.0,
            "status": "ACTIVE",
            "contact": SECRET_PHONE,
            "owners": ["Operator A"]
        }),
        today - Duration::days(1),
        at(today - Duration::days(1), 12, 0),
    )
    .await;

    let change_route_same_date = insert_change(
        pool,
        "ROUTE",
        1003,
        Some("1003"),
        SRC_A,
        "DEACTIVATED",
        &["status"],
        json!({"status": "ACTIVE"}),
        json!({"status": "DECOMMISSIONED"}),
        today - Duration::days(1),
        at(today - Duration::days(1), 9, 0),
    )
    .await;

    let change_tie_older = insert_change(
        pool,
        "ROUTE",
        1101,
        Some("tie-1"),
        SRC_A,
        "UPDATED",
        &["status"],
        json!({"status": "PLANNED"}),
        json!({"status": "ACTIVE"}),
        today - Duration::days(1),
        at(today - Duration::days(1), 11, 0),
    )
    .await;

    let change_tie_newer = insert_change(
        pool,
        "ROUTE",
        1102,
        Some("tie-2"),
        SRC_A,
        "UPDATED",
        &["status"],
        json!({"status": "PLANNED"}),
        json!({"status": "ACTIVE"}),
        today - Duration::days(1),
        at(today - Duration::days(1), 11, 0),
    )
    .await;

    let change_route_created = insert_change(
        pool,
        "ROUTE",
        1001,
        Some("1001"),
        SRC_A,
        "CREATED",
        &["name", "capacity_gbps"],
        json!({}),
        json!({"name": "History Route", "capacity_gbps": 500.0}),
        today - Duration::days(3),
        at(today - Duration::days(3), 9, 0),
    )
    .await;

    let change_ixp_nested = insert_change(
        pool,
        "IXP",
        2001,
        Some("ixp-test-1"),
        SRC_B,
        "UPDATED",
        &["port_count", "stats"],
        json!({"port_count": 10}),
        json!({
            "port_count": 20,
            "stats": {
                "has_location": true,
                "location_precision": "CITY",
                "lat": 51.987654,
                "lon": 21.123456,
                "address": SECRET_ADDRESS,
                "postcode": SECRET_POSTCODE
            }
        }),
        today - Duration::days(10),
        at(today - Duration::days(10), 8, 0),
    )
    .await;

    let change_old = insert_change(
        pool,
        "LANDING",
        4001,
        Some("4001"),
        SRC_A,
        "CREATED",
        &["name"],
        json!({}),
        json!({"name": "Old Landing"}),
        today - Duration::days(200),
        at(today - Duration::days(200), 8, 0),
    )
    .await;

    let change_pending = insert_change(
        pool,
        "CITY",
        9001,
        Some("pending-city"),
        SRC_PENDING,
        "UPDATED",
        &["status"],
        json!({"status": "ACTIVE"}),
        json!({"status": "PLANNED"}),
        today - Duration::days(2),
        at(today - Duration::days(2), 8, 0),
    )
    .await;

    let change_disabled = insert_change(
        pool,
        "FACILITY",
        9002,
        Some("disabled-fac"),
        SRC_DISABLED,
        "UPDATED",
        &["status"],
        json!({"status": "ACTIVE"}),
        json!({"status": "PLANNED"}),
        today - Duration::days(2),
        at(today - Duration::days(2), 8, 0),
    )
    .await;

    let change_consent = insert_change(
        pool,
        "ASN",
        9003,
        Some("64500"),
        SRC_CONSENT,
        "CREATED",
        &["asn"],
        json!({}),
        json!({"asn": 64500}),
        today - Duration::days(2),
        at(today - Duration::days(2), 8, 0),
    )
    .await;

    let fetched = at(today, 12, 0);

    // Country routes_active series with three dated points and one duplicate
    // period from source B with an older fetched_at (latest fetch must win).
    for (days_ago, value) in [(60_i64, 10.0), (30, 12.0), (1, 15.0)] {
        insert_trend(
            pool,
            "COUNTRY",
            "PL",
            "routes_active",
            today - Duration::days(days_ago),
            value,
            "count",
            SRC_A,
            true,
            fetched,
        )
        .await;
    }
    insert_trend(
        pool,
        "COUNTRY",
        "PL",
        "routes_active",
        today - Duration::days(1),
        99.0,
        "count",
        SRC_B,
        true,
        at(today - Duration::days(1), 10, 0),
    )
    .await;
    insert_trend(
        pool,
        "COUNTRY",
        "DE",
        "routes_active",
        today - Duration::days(5),
        7.0,
        "count",
        SRC_A,
        true,
        fetched,
    )
    .await;

    // Explicit-range bandwidth series.
    insert_trend(
        pool,
        "COUNTRY",
        "PL",
        "country_bandwidth_mbps",
        today - Duration::days(400),
        900.0,
        "Mbps",
        SRC_A,
        true,
        fetched,
    )
    .await;
    insert_trend(
        pool,
        "COUNTRY",
        "PL",
        "country_bandwidth_mbps",
        today - Duration::days(10),
        1234.5,
        "Mbps",
        SRC_A,
        true,
        fetched,
    )
    .await;

    // Coverage median series triggers the coverage notice.
    insert_trend(
        pool,
        "COUNTRY",
        "PL",
        "coverage_gigabit_pct",
        today - Duration::days(20),
        66.6667,
        "percent_median_units",
        SRC_A,
        true,
        fetched,
    )
    .await;

    // Secondary entity types/sources.
    insert_trend(
        pool,
        "IXP",
        "ixp-test-1",
        "declared_ixp_speed_mbps",
        today - Duration::days(15),
        10000.0,
        "Gbps",
        SRC_B,
        true,
        fetched,
    )
    .await;
    insert_trend(
        pool,
        "CITY",
        "pl:test",
        "measured_median_download_mbps",
        today - Duration::days(8),
        250.5,
        "Mbps",
        SRC_B,
        true,
        fetched,
    )
    .await;

    // Hidden points: pending, disabled, consent-required and inactive rows.
    for (entity_key, metric, source_key, value, active) in [
        ("pending-fr", "routes_active", SRC_PENDING, 5.0, true),
        ("disabled-es", "routes_active", SRC_DISABLED, 6.0, true),
        ("consent-pt", "routes_active", SRC_CONSENT, 7.0, true),
        ("inactive-it", "routes_active", SRC_A, 8.0, false),
    ] {
        insert_trend(
            pool,
            "COUNTRY",
            entity_key,
            metric,
            today - Duration::days(2),
            value,
            "count",
            source_key,
            active,
            fetched,
        )
        .await;
    }

    // 21 series for the series-cap (20) test.
    for index in 1..=21 {
        insert_trend(
            pool,
            "COUNTRY",
            &format!("S{index:02}"),
            "landings_external",
            today - Duration::days(4),
            index as f64,
            "count",
            SRC_A,
            true,
            fetched,
        )
        .await;
    }

    // 731 daily points for the per-series point-cap/order test (latest 730
    // retained within a 730-day range).
    sqlx::query(
        "INSERT INTO network_trend_points (
             entity_type, entity_key, metric, period_date, value, unit,
             source_key, active, fetched_at
         )
         SELECT 'COUNTRY', 'MAXPTS', 'landings_active',
                ($2::date - gs)::date, gs::numeric(18,4), 'count',
                $1, true, now()
         FROM generate_series(0, 730) AS gs",
    )
    .bind(SRC_A)
    .bind(today)
    .execute(pool)
    .await
    .expect("insert max-point trend series");

    HistoryFixture {
        today,
        change_route_updated,
        change_route_same_date,
        change_tie_older,
        change_tie_newer,
        change_route_created,
        change_ixp_nested,
        change_old,
        change_pending,
        change_disabled,
        change_consent,
    }
}

pub fn date_string(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn query_uri(base: &str, params: &[(&str, &str)]) -> String {
    let encoded = params
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                url::form_urlencoded::byte_serialize(key.as_bytes()).collect::<String>(),
                url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("&");
    if encoded.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{encoded}")
    }
}

pub fn watchlist_body(watchdog_id: Uuid) -> Value {
    json!({
        "watchdog_id": watchdog_id.to_string(),
        "entity_type": "CITY",
        "entity_key": "city-new",
        "change_filter": "ANY"
    })
}
