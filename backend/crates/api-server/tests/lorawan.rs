//! Phase C7 LoRaWAN gateway JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test lorawan -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_PENDING: &str = "198.51.100.90";
const IP_LIST: &str = "198.51.100.91";
const IP_VALIDATION: &str = "198.51.100.92";
const IP_DUPLICATES: &str = "198.51.100.95";

const ATTRIBUTION: &str = "Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.";

struct GatewaySeed<'a> {
    external_id: &'a str,
    gateway_id: &'a str,
    tenant_id: &'a str,
    eui: Option<&'a str>,
    lat: f64,
    lon: f64,
    online: Option<bool>,
    placement: Option<&'a str>,
    hidden_at: Option<&'a str>,
    retired_at: Option<&'a str>,
}

async fn insert_gateway(pool: &PgPool, seed: GatewaySeed<'_>) {
    insert_gateway_at(pool, seed, "2026-12-04T09:18:32Z").await;
}

async fn insert_gateway_at(pool: &PgPool, seed: GatewaySeed<'_>, source_updated_at: &str) {
    // The `raw` column keeps contact markers on purpose: the API must never
    // select it, even for a row whose stored snapshot still contains contacts.
    let raw = json!({
        "id": seed.gateway_id,
        "administrativeContact": {
            "email": "secret-contact@example.invalid"
        },
        "technicalContact": {
            "email": "secret-contact@example.invalid"
        }
    });

    sqlx::query(
        "INSERT INTO lorawan_gateways
             (external_id, net_id, tenant_id, gateway_id, eui, latitude, longitude,
              geom, altitude_m, accuracy_m, online, antenna_placement, antenna_count,
              frequency_plan, frequency_plan_source, source_updated_at, first_seen_at,
              last_synced_at, hidden_at, retired_at, raw, raw_hash, attribution)
         VALUES
             ($1, '000013', $2, $3, $4, $5, $6,
              ST_SetSRID(ST_MakePoint($6, $5), 4326)::geography,
              120.0, 5.0, $7, $8, 1, 'EU_863_870', 'inferred_pl',
              $13::timestamptz, '2026-11-01T00:00:00Z',
              '2026-12-04T10:00:00Z', $9::timestamptz, $10::timestamptz,
              $11, 'test-hash', $12)",
    )
    .bind(seed.external_id)
    .bind(seed.tenant_id)
    .bind(seed.gateway_id)
    .bind(seed.eui)
    .bind(seed.lat)
    .bind(seed.lon)
    .bind(seed.online)
    .bind(seed.placement)
    .bind(seed.hidden_at)
    .bind(seed.retired_at)
    .bind(raw)
    .bind(ATTRIBUTION)
    .bind(source_updated_at)
    .execute(pool)
    .await
    .expect("insert LoRaWAN gateway");
}

async fn seed_gateways(pool: &PgPool) {
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:test-gw-01",
            gateway_id: "test-gw-01",
            tenant_id: "ttn",
            eui: Some("0000000000000001"),
            lat: 52.0,
            lon: 21.0,
            online: Some(true),
            placement: Some("OUTDOOR"),
            hidden_at: None,
            retired_at: None,
        },
    )
    .await;
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:test-gw-02",
            gateway_id: "test-gw-02",
            tenant_id: "ttn",
            eui: None,
            lat: 52.5,
            lon: 21.5,
            online: Some(false),
            placement: Some("INDOOR"),
            hidden_at: None,
            retired_at: None,
        },
    )
    .await;
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:other-tenant:test-gw-03",
            gateway_id: "test-gw-03",
            tenant_id: "other-tenant",
            eui: Some("0000000000000003"),
            lat: 50.0,
            lon: 19.0,
            online: Some(true),
            placement: Some("OUTDOOR"),
            hidden_at: None,
            retired_at: None,
        },
    )
    .await;
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:hidden-gw",
            gateway_id: "hidden-gw",
            tenant_id: "ttn",
            eui: None,
            lat: 52.0,
            lon: 21.0,
            online: Some(true),
            placement: Some("OUTDOOR"),
            hidden_at: Some("2026-12-03T00:00:00Z"),
            retired_at: None,
        },
    )
    .await;
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:retired-gw",
            gateway_id: "retired-gw",
            tenant_id: "ttn",
            eui: None,
            lat: 52.0,
            lon: 21.0,
            online: Some(true),
            placement: Some("OUTDOOR"),
            hidden_at: Some("2026-12-02T00:00:00Z"),
            retired_at: Some("2026-12-03T00:00:00Z"),
        },
    )
    .await;
    // `retired_at` alone must be authoritative even when `hidden_at` is null.
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:retired-only-gw",
            gateway_id: "retired-only-gw",
            tenant_id: "ttn",
            eui: None,
            lat: 52.0,
            lon: 21.0,
            online: Some(true),
            placement: Some("OUTDOOR"),
            hidden_at: None,
            retired_at: Some("2026-12-03T00:00:00Z"),
        },
    )
    .await;
}

async fn set_lorawan_gate(pool: &PgPool, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog SET enabled = $1, license_status = $2
         WHERE key = 'LORAWAN'",
    )
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("set the LORAWAN gate for the test");
}

async fn approve_lorawan(pool: &PgPool) {
    set_lorawan_gate(pool, true, "approved").await;
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

fn item(body: &Value, index: usize) -> &Value {
    &body["items"].as_array().expect("items array")[index]
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_gateways_are_hidden_while_the_source_is_pending(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PENDING,
        "lorawan-pending-admin",
        "lorawan pending password",
    )
    .await;
    seed_gateways(&state.db).await;

    async fn assert_hidden(app: &Router, jar: &CookieJar, context: &str) {
        let body = body_json(get(app, "/api/v1/lorawan/gateways", jar, IP_PENDING).await).await;
        assert_eq!(body["total"], 0, "{context}: the list must stay empty");
        assert_eq!(body["items"], json!([]), "{context}: no list items");

        let detail = get(
            app,
            "/api/v1/lorawan/gateways/pb:000013:ttn:test-gw-01",
            jar,
            IP_PENDING,
        )
        .await;
        assert_eq!(
            detail.status(),
            StatusCode::NOT_FOUND,
            "{context}: the detail must stay hidden"
        );
        assert_eq!(
            body_json(detail).await["error"]["message"],
            "LoRaWAN gateway not found"
        );
    }

    // The seeded default: disabled and pending.
    set_lorawan_gate(&state.db, false, "pending").await;
    assert_hidden(&app, &jar, "disabled/pending").await;

    // Enabling alone is not enough while the licence is pending.
    set_lorawan_gate(&state.db, true, "pending").await;
    assert_hidden(&app, &jar, "enabled but licence pending").await;

    // Approval alone is not enough while the source is disabled.
    set_lorawan_gate(&state.db, false, "approved").await;
    assert_hidden(&app, &jar, "approved but source disabled").await;

    // Both halves of the gate together expose the rows.
    set_lorawan_gate(&state.db, true, "approved").await;
    let visible = body_json(get(&app, "/api/v1/lorawan/gateways", &jar, IP_PENDING).await).await;
    assert_eq!(visible["total"], 3, "enabled and approved exposes rows");

    let detail = get(
        &app,
        "/api/v1/lorawan/gateways/pb:000013:ttn:test-gw-01",
        &jar,
        IP_PENDING,
    )
    .await;
    assert_eq!(detail.status(), StatusCode::OK);
    assert_eq!(body_json(detail).await["gateway_id"], "test-gw-01");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn approved_gateways_are_listed_filtered_and_paginated(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "lorawan-list-admin",
        "lorawan list password",
    )
    .await;
    seed_gateways(&state.db).await;
    approve_lorawan(&state.db).await;

    let body = body_json(get(&app, "/api/v1/lorawan/gateways", &jar, IP_LIST).await).await;
    assert_eq!(body["total"], 3, "hidden and retired rows stay excluded");
    assert_eq!(body["limit"], 200, "the list defaults to 200 rows");
    assert_eq!(body["offset"], 0);

    // Stable group-key ordering: EUI 0000000000000001, EUI 0000000000000003,
    // then the EUI-less group keyed by its external_id.
    assert_eq!(item(&body, 0)["gateway_id"], "test-gw-01");
    assert_eq!(item(&body, 1)["gateway_id"], "test-gw-03");
    assert_eq!(item(&body, 2)["gateway_id"], "test-gw-02");

    let first = item(&body, 0);
    assert_eq!(first["source"], "LORAWAN");
    assert_eq!(first["external_id"], "pb:000013:ttn:test-gw-01");
    assert_eq!(first["net_id"], "000013");
    assert_eq!(first["tenant_id"], "ttn");
    assert_eq!(first["eui"], "0000000000000001");
    assert_eq!(first["lat"], 52.0);
    assert_eq!(first["lon"], 21.0);
    assert_eq!(first["online"], true);
    assert_eq!(first["antenna_placement"], "OUTDOOR");
    assert_eq!(first["antenna_count"], 1);
    assert_eq!(first["frequency_plan"], "EU_863_870");
    assert_eq!(first["frequency_plan_source"], "inferred_pl");
    assert_eq!(first["altitude_known"], true);
    assert!(
        first["source_updated_at"]
            .as_str()
            .is_some_and(|value| value.starts_with("2026-12-04T09:18:32")),
        "source_updated_at is the source registry update time"
    );
    assert!(
        first["attribution"]
            .as_str()
            .is_some_and(|value| value.contains("Packet Broker Mapper"))
    );
    assert!(
        first["license"]
            .as_str()
            .is_some_and(|value| value.contains("No explicit data-reuse licence")),
        "the catalog licence text is exposed with the row"
    );
    assert_eq!(first["confidence"], "MEDIUM");
    assert_eq!(first["registration_count"], 1);
    assert_eq!(
        first["registration_ids"],
        json!(["pb:000013:ttn:test-gw-01"])
    );
    assert!(
        first.get("raw").is_none(),
        "the API must never return the raw snapshot"
    );
    assert!(first.get("administrativeContact").is_none());
    assert!(first.get("technicalContact").is_none());
    assert!(
        !body.to_string().contains("secret-contact"),
        "contact markers in raw must never reach the API"
    );

    for (query, expected) in [
        ("q=test-gw-01", 1),
        ("q=ttn", 2),
        ("q=0000000000000001", 1),
        ("bbox=20.9,51.9,21.1,52.1", 1),
        ("bbox=20.9,51.9,22.0,53.0", 2),
        ("online=true", 2),
        ("online=false", 1),
        ("tenant=other-tenant", 1),
        ("placement=OUTDOOR", 2),
        ("placement=indoor", 1),
        ("q=retired-only-gw", 0),
    ] {
        let body = body_json(
            get(
                &app,
                &format!("/api/v1/lorawan/gateways?{query}"),
                &jar,
                IP_LIST,
            )
            .await,
        )
        .await;
        assert_eq!(body["total"], expected, "{query}");
    }

    let page = body_json(
        get(
            &app,
            "/api/v1/lorawan/gateways?limit=1&offset=1",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(item(&page, 0)["gateway_id"], "test-gw-03");

    let max = get(&app, "/api/v1/lorawan/gateways?limit=2000", &jar, IP_LIST).await;
    assert_eq!(max.status(), StatusCode::OK);

    let detail = body_json(
        get(
            &app,
            "/api/v1/lorawan/gateways/pb:000013:ttn:test-gw-01",
            &jar,
            IP_LIST,
        )
        .await,
    )
    .await;
    assert_eq!(detail["external_id"], "pb:000013:ttn:test-gw-01");
    assert_eq!(detail["gateway_id"], "test-gw-01");
    assert!(detail.get("raw").is_none());
    assert!(!detail.to_string().contains("secret-contact"));

    for external_id in [
        "pb:000013:ttn:hidden-gw",
        "pb:000013:ttn:retired-gw",
        "pb:000013:ttn:retired-only-gw",
        "pb:000013:ttn:missing-gw",
    ] {
        let response = get(
            &app,
            &format!("/api/v1/lorawan/gateways/{external_id}"),
            &jar,
            IP_LIST,
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "{external_id} must not be served"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn duplicate_eui_registrations_are_one_list_group(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DUPLICATES,
        "lorawan-duplicate-admin",
        "lorawan duplicate password",
    )
    .await;
    approve_lorawan(&state.db).await;

    insert_gateway_at(
        &state.db,
        GatewaySeed {
            external_id: "pb:000013:ttn:dup-gw-older",
            gateway_id: "dup-gw-older",
            tenant_id: "ttn",
            eui: Some("00000000000000AA"),
            lat: 52.0,
            lon: 21.0,
            online: Some(true),
            placement: Some("OUTDOOR"),
            hidden_at: None,
            retired_at: None,
        },
        "2026-12-04T09:00:00Z",
    )
    .await;
    insert_gateway_at(
        &state.db,
        GatewaySeed {
            external_id: "pb:000013:ttnv2:dup-gw-newer",
            gateway_id: "dup-gw-newer",
            tenant_id: "ttnv2",
            eui: Some("00000000000000AA"),
            lat: 52.1,
            lon: 21.1,
            online: Some(false),
            placement: Some("INDOOR"),
            hidden_at: None,
            retired_at: None,
        },
        "2026-12-04T10:00:00Z",
    )
    .await;
    insert_gateway(
        &state.db,
        GatewaySeed {
            external_id: "pb:000013:ttn:solo-gw",
            gateway_id: "solo-gw",
            tenant_id: "ttn",
            eui: None,
            lat: 52.2,
            lon: 21.2,
            online: Some(false),
            placement: Some("OUTDOOR"),
            hidden_at: None,
            retired_at: None,
        },
    )
    .await;

    let body = body_json(get(&app, "/api/v1/lorawan/gateways", &jar, IP_DUPLICATES).await).await;
    assert_eq!(
        body["total"], 2,
        "the total counts groups, not registrations"
    );
    let groups = body["items"].as_array().expect("groups");
    assert_eq!(groups.len(), 2);

    let duplicate = &groups[0];
    assert_eq!(
        duplicate["external_id"], "pb:000013:ttnv2:dup-gw-newer",
        "the most recently updated registration represents the group"
    );
    assert_eq!(duplicate["gateway_id"], "dup-gw-newer");
    assert_eq!(duplicate["tenant_id"], "ttnv2");
    assert_eq!(duplicate["registration_count"], 2);
    assert_eq!(
        duplicate["registration_ids"],
        json!(["pb:000013:ttn:dup-gw-older", "pb:000013:ttnv2:dup-gw-newer"])
    );

    let solo = &groups[1];
    assert_eq!(solo["external_id"], "pb:000013:ttn:solo-gw");
    assert_eq!(solo["registration_count"], 1);
    assert_eq!(solo["registration_ids"], json!(["pb:000013:ttn:solo-gw"]));

    // Filters select registrations before grouping: only the online member of
    // the duplicate EUI remains, so its group count drops to one.
    let online = body_json(
        get(
            &app,
            "/api/v1/lorawan/gateways?online=true",
            &jar,
            IP_DUPLICATES,
        )
        .await,
    )
    .await;
    assert_eq!(online["total"], 1);
    assert_eq!(
        online["items"][0]["external_id"],
        "pb:000013:ttn:dup-gw-older"
    );
    assert_eq!(online["items"][0]["registration_count"], 1);
    assert_eq!(
        online["items"][0]["registration_ids"],
        json!(["pb:000013:ttn:dup-gw-older"])
    );

    // A search matching both registrations still yields one group of two.
    let searched = body_json(
        get(
            &app,
            "/api/v1/lorawan/gateways?q=dup-gw",
            &jar,
            IP_DUPLICATES,
        )
        .await,
    )
    .await;
    assert_eq!(searched["total"], 1);
    assert_eq!(searched["items"][0]["registration_count"], 2);

    // Pagination is by group key, then representative external_id.
    let page = body_json(
        get(
            &app,
            "/api/v1/lorawan/gateways?limit=1&offset=1",
            &jar,
            IP_DUPLICATES,
        )
        .await,
    )
    .await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["items"][0]["external_id"], "pb:000013:ttn:solo-gw");

    // The detail endpoint still returns each registration individually.
    for (external_id, gateway_id) in [
        ("pb:000013:ttn:dup-gw-older", "dup-gw-older"),
        ("pb:000013:ttnv2:dup-gw-newer", "dup-gw-newer"),
    ] {
        let detail = body_json(
            get(
                &app,
                &format!("/api/v1/lorawan/gateways/{external_id}"),
                &jar,
                IP_DUPLICATES,
            )
            .await,
        )
        .await;
        assert_eq!(detail["external_id"], external_id);
        assert_eq!(detail["gateway_id"], gateway_id);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_query_validation_rejects_bad_bounds_and_limits(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "lorawan-validation-admin",
        "lorawan validation password",
    )
    .await;
    approve_lorawan(&state.db).await;

    for uri in [
        "/api/v1/lorawan/gateways?bbox=1,2,3",
        "/api/v1/lorawan/gateways?bbox=200,0,201,1",
        "/api/v1/lorawan/gateways?bbox=10,60,9,59",
        "/api/v1/lorawan/gateways?bbox=nan,0,1,1",
        // ~1250 square degrees: larger than a whole-country viewport.
        "/api/v1/lorawan/gateways?bbox=-10,35,40,60",
        "/api/v1/lorawan/gateways?limit=0",
        "/api/v1/lorawan/gateways?limit=2001",
        "/api/v1/lorawan/gateways?online=maybe",
        "/api/v1/lorawan/gateways?as_of=2026-01-01",
        "/api/v1/lorawan/gateways/pb:000013:ttn:test-gw-01?as_of=2026-01-01",
    ] {
        let response = get(&app, uri, &jar, IP_VALIDATION).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    let unauthenticated = get(
        &app,
        "/api/v1/lorawan/gateways",
        &CookieJar::default(),
        IP_VALIDATION,
    )
    .await;
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
}
