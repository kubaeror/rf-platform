//! Phase C13a RIPE Atlas JSON API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test infra -- --ignored`
//!
//! Both `/api/infra/v1/*` routes are authenticated. The list is current-only,
//! defaults to connected probes in Poland, keeps a probe without geometry on
//! the list surface, and exposes licence/attribution/external URL provenance.
//! No live network is used and no regulatory table is written.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::app;

use common::infra::{
    self, ABANDONED_ID, CONNECTED_ANCHOR_ID, CONNECTED_SLUG_TAG_ID, DESCRIPTION_SENTINEL,
    DISCONNECTED_ID, FOREIGN_ID, INACTIVE_ID, NULL_GEOMETRY_ID, TAG_SENTINEL,
};
use common::{CookieJar, body_json, body_text, login_as_admin, request, send, state};

const IP_AUTH: &str = "198.51.100.250";
const IP_SOURCES: &str = "198.51.100.251";
const IP_PROBES: &str = "198.51.100.252";
const IP_GATES: &str = "198.51.100.253";
const IP_WRITES: &str = "198.51.100.254";

const SOURCES: &str = "/api/infra/v1/sources";
const PROBES: &str = "/api/infra/v1/probes";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

fn source<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == key)
        .unwrap_or_else(|| panic!("missing source {key}: {body}"))
}

fn probe(body: &Value, id: i64) -> &Value {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("missing probe {id}: {body}"))
}

fn probe_ids(body: &Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("probe id"))
        .collect()
}

fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-9)
}

fn assert_no_sentinels(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    for sentinel in [DESCRIPTION_SENTINEL, TAG_SENTINEL, "PRIVATE_ADDRESS"] {
        assert!(
            !serialized.contains(sentinel),
            "sentinel {sentinel} must never reach an API response: {serialized}"
        );
    }
    assert!(
        !serialized.contains("description"),
        "description is not a field"
    );
    assert!(!serialized.contains("address"), "address is not a field");
    assert!(
        !serialized.contains("consent_reference") && !serialized.contains("consent_date"),
        "internal consent metadata must never reach an API response: {serialized}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn infra_api_requires_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    for uri in [
        SOURCES.to_string(),
        PROBES.to_string(),
        format!("{PROBES}?status=all"),
        format!("{PROBES}?country=DE"),
    ] {
        let response = get(&app, &uri, &jar, IP_AUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn infra_sources_report_atlas_licence_and_peeringdb_approved_without_data(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SOURCES,
        "infra-source-admin",
        "infra source password",
    )
    .await;
    let fixtures = infra::seed(&state.db).await;

    let body = get_json(&app, SOURCES, &jar, IP_SOURCES).await;
    assert_no_sentinels(&body);
    assert_eq!(body["sources"].as_array().expect("sources").len(), 2);

    let atlas = source(&body, "RIPE_ATLAS");
    assert_eq!(atlas["enabled"], true);
    assert_eq!(atlas["license_status"], "approved");
    assert_eq!(atlas["consent_required"], false);
    assert_eq!(atlas["license"], "RIPE Atlas Service Terms v3.5");
    assert_eq!(atlas["attribution"], "RIPE Atlas, RIPE NCC");
    assert!(
        atlas["terms_url"]
            .as_str()
            .is_some_and(|url| url.contains("ripe.net") && url.starts_with("https://")),
        "Atlas terms URL is present"
    );
    assert_eq!(atlas["data_freshness"], "DAILY");
    assert!(
        atlas["last_success_at"].as_str().is_some(),
        "Atlas last sync is exposed"
    );
    assert_eq!(atlas["stale"], false);
    assert_eq!(atlas["record_count"], fixtures.active_rows);
    assert_eq!(atlas["data_available"], true);

    let peeringdb = source(&body, "PEERINGDB");
    assert_eq!(peeringdb["name"], "PeeringDB");
    assert_eq!(peeringdb["enabled"], true);
    assert_eq!(peeringdb["license_status"], "approved");
    assert_eq!(peeringdb["consent_required"], false);
    assert_eq!(
        peeringdb["license"],
        "PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)"
    );
    assert_eq!(peeringdb["attribution"], "PeeringDB");
    assert_eq!(peeringdb["record_count"], 0);
    assert_eq!(
        peeringdb["data_available"], false,
        "approved/enabled catalog entry still has no rows"
    );
    assert_eq!(peeringdb["stale"], true);
    assert!(peeringdb["last_success_at"].is_null());

    // The Atlas source is first so the UI renders the working source first.
    assert_eq!(body["sources"][0]["key"], "RIPE_ATLAS");

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now() - interval '4 days'
         WHERE source_key = 'RIPE_ATLAS'",
    )
    .execute(&state.db)
    .await
    .expect("age Atlas freshness");

    let aged = get_json(&app, SOURCES, &jar, IP_SOURCES).await;
    assert_eq!(
        source(&aged, "RIPE_ATLAS")["stale"],
        true,
        "a source older than stale_after_secs is stale even when the stored flag is false"
    );

    let as_of = get(
        &app,
        &format!("{SOURCES}?as_of=2026-01-01T00:00:00Z"),
        &jar,
        IP_SOURCES,
    )
    .await;
    assert_eq!(as_of.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn infra_probes_default_to_connected_poland_and_expose_provenance(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PROBES,
        "infra-probe-admin",
        "infra probe password",
    )
    .await;
    let fixtures = infra::seed(&state.db).await;

    let body = get_json(&app, PROBES, &jar, IP_PROBES).await;
    assert_no_sentinels(&body);
    assert_eq!(body["total"], fixtures.connected_pl);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert_eq!(
        probe_ids(&body),
        vec![CONNECTED_ANCHOR_ID, CONNECTED_SLUG_TAG_ID, NULL_GEOMETRY_ID],
        "default list is connected PL in stable probe-id order"
    );

    let anchor = probe(&body, CONNECTED_ANCHOR_ID);
    assert_eq!(anchor["status"], "Connected");
    assert_eq!(anchor["status_id"], 1);
    assert_eq!(anchor["country_code"], "PL");
    assert_eq!(anchor["asn"], 5617);
    assert_eq!(anchor["asn_v4"], 5617);
    assert_eq!(anchor["asn_v6"], 3_241_000_000_i64);
    assert_eq!(anchor["is_anchor"], true);
    assert_eq!(anchor["is_public"], true);
    assert_eq!(anchor["tags"], json!(["IPv4", "Anchor"]));
    assert_eq!(anchor["prefix_v4"], "192.0.2.0/24");
    assert_eq!(anchor["prefix_v6"], "2001:db8::/32");
    assert!(anchor["first_connected"].as_str().is_some());
    assert!(anchor["last_connected"].as_str().is_some());
    assert_eq!(anchor["total_uptime"], 100_000);
    assert!(approx(&anchor["lat"], 52.2), "lat: {anchor}");
    assert!(approx(&anchor["lon"], 21.0), "lon: {anchor}");
    assert_eq!(anchor["precision"], "obfuscated");
    assert_eq!(anchor["source"], "RIPE_ATLAS");
    assert_eq!(anchor["license"], "RIPE Atlas Service Terms v3.5");
    assert_eq!(anchor["attribution"], "RIPE Atlas, RIPE NCC");
    assert_eq!(
        anchor["external_url"],
        "https://atlas.ripe.net/probes/1001/"
    );
    assert_eq!(anchor["geometry"]["type"], "Point");
    let coordinates = anchor["geometry"]["coordinates"]
        .as_array()
        .expect("coordinates");
    assert!(approx(&coordinates[0], 21.0));
    assert!(approx(&coordinates[1], 52.2));
    let bbox = anchor["bbox"].as_array().expect("bbox");
    assert_eq!(bbox.len(), 4);
    for (value, expected) in bbox.iter().zip([21.0, 52.2, 21.0, 52.2]) {
        assert!(approx(value, expected), "bbox: {anchor}");
    }

    // A slug-only tag and a blank-name tag fall back to the slug; extra owner
    // members never leak.
    let slug_tag = probe(&body, CONNECTED_SLUG_TAG_ID);
    assert_eq!(
        slug_tag["tags"],
        json!(["Anycast", "slug-only", "blank-name"])
    );

    // Null geometry is kept on the row/list surface, never fabricated.
    let no_geometry = probe(&body, NULL_GEOMETRY_ID);
    assert!(no_geometry["geometry"].is_null());
    assert!(no_geometry["bbox"].is_null());
    assert!(no_geometry["lat"].is_null());
    assert!(no_geometry["lon"].is_null());

    // Inactive rows and non-Polish probes stay out of the default list.
    let ids = probe_ids(&body);
    assert!(!ids.contains(&INACTIVE_ID));
    assert!(!ids.contains(&FOREIGN_ID));
    assert!(!ids.contains(&DISCONNECTED_ID));
    assert!(!ids.contains(&ABANDONED_ID));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn infra_probes_filter_status_country_bbox_search_and_pagination(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PROBES,
        "infra-filter-admin",
        "infra filter password",
    )
    .await;
    let fixtures = infra::seed(&state.db).await;

    let disconnected = get_json(
        &app,
        &format!("{PROBES}?status=disconnected"),
        &jar,
        IP_PROBES,
    )
    .await;
    assert_eq!(disconnected["total"], fixtures.disconnected_pl);
    assert_eq!(
        probe_ids(&disconnected),
        vec![DISCONNECTED_ID, 1007],
        "disconnected PL probes"
    );
    for item in disconnected["items"].as_array().expect("items") {
        assert_eq!(item["status"], "Disconnected");
    }

    let abandoned = get_json(&app, &format!("{PROBES}?status=abandoned"), &jar, IP_PROBES).await;
    assert_eq!(abandoned["total"], fixtures.abandoned_pl);
    assert_eq!(probe_ids(&abandoned), vec![ABANDONED_ID]);
    assert_eq!(abandoned["items"][0]["asn"], 2_000_000_000_i64);

    let all = get_json(&app, &format!("{PROBES}?status=all"), &jar, IP_PROBES).await;
    assert_eq!(all["total"], fixtures.all_pl);
    assert_eq!(
        probe_ids(&all),
        vec![1001, 1002, 1003, 1006, 1007, 1008],
        "all active PL probes, inactive and DE excluded"
    );

    let foreign = get_json(&app, &format!("{PROBES}?country=DE"), &jar, IP_PROBES).await;
    assert_eq!(foreign["total"], 1);
    assert_eq!(probe_ids(&foreign), vec![FOREIGN_ID]);
    let lower_country = get_json(&app, &format!("{PROBES}?country=de"), &jar, IP_PROBES).await;
    assert_eq!(lower_country["total"], 1, "country is case-insensitive");

    for uri in [
        format!("{PROBES}?status=offline"),
        format!("{PROBES}?country=POL"),
        format!("{PROBES}?country=1X"),
        format!("{PROBES}?bbox=1,2,3"),
        format!("{PROBES}?as_of=2026-01-01"),
    ] {
        let response = get(&app, &uri, &jar, IP_PROBES).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    let bbox = get_json(
        &app,
        &format!("{PROBES}?bbox=18.0,54.0,19.0,55.0"),
        &jar,
        IP_PROBES,
    )
    .await;
    assert_eq!(bbox["total"], 1);
    assert_eq!(probe_ids(&bbox), vec![CONNECTED_SLUG_TAG_ID]);

    let bbox_anchor = get_json(
        &app,
        &format!("{PROBES}?bbox=20.0,51.0,22.0,53.0"),
        &jar,
        IP_PROBES,
    )
    .await;
    assert_eq!(probe_ids(&bbox_anchor), vec![CONNECTED_ANCHOR_ID]);

    let empty_bbox = get_json(&app, &format!("{PROBES}?bbox=0,0,1,1"), &jar, IP_PROBES).await;
    assert_eq!(empty_bbox["total"], 0);

    for (query, expected) in [
        ("q=1001", vec![CONNECTED_ANCHOR_ID]),
        ("q=Anchor", vec![CONNECTED_ANCHOR_ID]),
        ("q=192.0.2.128", vec![CONNECTED_SLUG_TAG_ID]),
        ("q=5617", vec![CONNECTED_ANCHOR_ID]),
    ] {
        let body = get_json(&app, &format!("{PROBES}?{query}"), &jar, IP_PROBES).await;
        assert_eq!(probe_ids(&body), expected, "{query}");
    }

    let asn_all = get_json(
        &app,
        &format!("{PROBES}?status=all&q=5617"),
        &jar,
        IP_PROBES,
    )
    .await;
    assert_eq!(
        probe_ids(&asn_all),
        vec![1001, 1007],
        "ASN search reaches disconnected rows when requested"
    );

    let wildcard = get_json(&app, &format!("{PROBES}?q=%25"), &jar, IP_PROBES).await;
    assert_eq!(wildcard["total"], 0, "LIKE wildcards are escaped");

    let first = get_json(
        &app,
        &format!("{PROBES}?status=all&limit=2"),
        &jar,
        IP_PROBES,
    )
    .await;
    let again = get_json(
        &app,
        &format!("{PROBES}?status=all&limit=2"),
        &jar,
        IP_PROBES,
    )
    .await;
    assert_eq!(first, again, "page order is stable");
    assert_eq!(first["total"], fixtures.all_pl);
    assert_eq!(first["limit"], 2);
    assert_eq!(first["offset"], 0);
    assert_eq!(probe_ids(&first).len(), 2);

    let second = get_json(
        &app,
        &format!("{PROBES}?status=all&limit=2&offset=2"),
        &jar,
        IP_PROBES,
    )
    .await;
    let third = get_json(
        &app,
        &format!("{PROBES}?status=all&limit=2&offset=4"),
        &jar,
        IP_PROBES,
    )
    .await;
    assert_eq!(second["total"], fixtures.all_pl);
    assert_eq!(second["offset"], 2);
    assert_eq!(third["offset"], 4);
    for id in probe_ids(&first) {
        assert!(!probe_ids(&second).contains(&id), "pages do not repeat");
        assert!(!probe_ids(&third).contains(&id), "pages do not repeat");
    }
    for id in probe_ids(&second) {
        assert!(!probe_ids(&third).contains(&id), "pages do not repeat");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn infra_probes_are_source_gated(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATES,
        "infra-gate-admin",
        "infra gate password",
    )
    .await;
    let fixtures = infra::seed(&state.db).await;

    let gates: Vec<(String, bool, String)> = sqlx::query_as(
        "SELECT key, enabled, license_status FROM source_catalog
         WHERE key IN ('RIPE_ATLAS', 'PEERINGDB') ORDER BY key",
    )
    .fetch_all(&state.db)
    .await
    .expect("source gates");
    assert_eq!(
        gates,
        vec![
            ("PEERINGDB".to_string(), true, "approved".to_string()),
            ("RIPE_ATLAS".to_string(), true, "approved".to_string()),
        ]
    );

    let body = get_json(&app, PROBES, &jar, IP_GATES).await;
    assert_eq!(body["total"], fixtures.connected_pl);

    infra::set_source_gate(&state.db, "RIPE_ATLAS", false, "approved").await;
    let disabled = get_json(&app, PROBES, &jar, IP_GATES).await;
    assert_eq!(disabled["total"], 0);
    let sources = get_json(&app, SOURCES, &jar, IP_GATES).await;
    assert_eq!(source(&sources, "RIPE_ATLAS")["enabled"], false);
    assert_eq!(source(&sources, "RIPE_ATLAS")["data_available"], false);

    infra::set_source_gate(&state.db, "RIPE_ATLAS", true, "pending").await;
    let pending = get_json(&app, PROBES, &jar, IP_GATES).await;
    assert_eq!(pending["total"], 0);
    let all = get_json(&app, &format!("{PROBES}?status=all"), &jar, IP_GATES).await;
    assert_eq!(all["total"], 0);
    let pending_sources = get_json(&app, SOURCES, &jar, IP_GATES).await;
    assert_eq!(source(&pending_sources, "RIPE_ATLAS")["enabled"], true);
    assert_eq!(
        source(&pending_sources, "RIPE_ATLAS")["license_status"],
        "pending"
    );
    assert_eq!(
        source(&pending_sources, "RIPE_ATLAS")["data_available"],
        false
    );

    infra::set_source_gate(&state.db, "RIPE_ATLAS", true, "approved").await;
    let restored = get_json(&app, PROBES, &jar, IP_GATES).await;
    assert_eq!(restored["total"], fixtures.connected_pl);
    let restored_all = get_json(&app, &format!("{PROBES}?status=all"), &jar, IP_GATES).await;
    assert_eq!(restored_all["total"], fixtures.all_pl);

    // PeeringDB is an approved/enabled catalog entry but has no probe rows yet.
    let peeringdb = source(&sources, "PEERINGDB");
    assert_eq!(peeringdb["enabled"], true);
    assert_eq!(peeringdb["license_status"], "approved");
    assert_eq!(peeringdb["consent_required"], false);
    assert_eq!(peeringdb["record_count"], 0);
    assert_eq!(all["total"], 0, "the pending-gate response stays empty");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn infra_reads_never_write_regulatory_tables_or_leak_owner_text(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WRITES,
        "infra-write-admin",
        "infra write password",
    )
    .await;
    infra::seed(&state.db).await;

    sqlx::query(
        "CREATE OR REPLACE FUNCTION reject_infra_api_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'infra API attempted to write %', TG_TABLE_NAME;
         END
         $$",
    )
    .execute(&state.db)
    .await
    .expect("reject function");

    for table in [
        "stations",
        "network_sites",
        "broadcast_networks",
        "broadcast_multiplexes",
        "broadcast_sites",
        "broadcast_transmitters",
        "amateur_networks",
        "amateur_talkgroups",
        "amateur_nodes",
        "amateur_reflectors",
        "amateur_optouts",
        "external_maritime_features",
        "external_bathymetry_contours",
        "external_seabed_habitats",
        "infra_atlas_probe",
        "source_catalog",
        "source_freshness",
    ] {
        let sql = format!(
            "CREATE TRIGGER reject_infra_api_write
             BEFORE INSERT OR UPDATE OR DELETE ON {table}
             FOR EACH ROW EXECUTE FUNCTION reject_infra_api_write()"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&state.db)
            .await
            .unwrap_or_else(|error| panic!("trigger on {table}: {error}"));
    }

    for uri in [
        SOURCES,
        PROBES,
        "/api/infra/v1/probes?status=all&country=PL",
        "/api/v1/map/tiles/atlas_probes/0/0/0.mvt",
    ] {
        let response = get(&app, uri, &jar, IP_WRITES).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let text = body_text(response).await;
        for sentinel in [DESCRIPTION_SENTINEL, TAG_SENTINEL, "PRIVATE_ADDRESS"] {
            assert!(
                !text.contains(sentinel),
                "sentinel {sentinel} leaked to {uri}"
            );
        }
    }

    let probes: i64 = sqlx::query_scalar("SELECT count(*) FROM infra_atlas_probe")
        .fetch_one(&state.db)
        .await
        .expect("probe count");
    let active: i64 = sqlx::query_scalar("SELECT count(*) FROM infra_atlas_probe WHERE active")
        .fetch_one(&state.db)
        .await
        .expect("active probe count");
    assert_eq!(probes, 8);
    assert_eq!(active, 7);
}
