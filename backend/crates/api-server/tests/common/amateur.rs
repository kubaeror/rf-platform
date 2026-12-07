//! Shared Phase C8a amateur-network fixtures for the JSON and MVT tests.
//!
//! The rows are produced by the real worker parsers from the checked-in worker
//! fixtures (`tests/fixtures/c8a/`). The tests never contact a live source.
//! Every inserted row carries a `raw` marker that must never reach an API
//! response or a vector tile.
//!
//! The fixture covers:
//! - five PZK nodes: three with exact points, one locator-derived fallback,
//!   and one `LOW` row with no exact and no locator point;
//! - two AllStar nodes with no coordinates;
//! - three M17 reflectors (PL, GB, DE);
//! - three BrandMeister talkgroups;
//! - a frozen DVRef reflector row that must stay hidden while the DVREF
//!   network/source is disabled.

use sqlx::PgPool;

use worker_runtime::sources::{allstar, brandmeister_talkgroups, m17, pzk};

/// Marker stored in every `raw` column. No response may contain it.
pub const RAW_SENTINEL: &str = "RAW_SECRET_AMATEUR";

const PZK_FIXTURE: &[u8] =
    include_bytes!("../../../worker-runtime/tests/fixtures/c8a/pzk_rpts.json");
/// A focused one-row PZK snapshot whose row has neither a usable exact point
/// nor a usable locator-derived point, so the worker keeps it with
/// `location = NULL` and `confidence = "LOW"`.
const PZK_NO_POINT_FIXTURE: &[u8] = include_bytes!("../fixtures/c8a/pzk_no_point.json");
const ALLSTAR_FIXTURE: &[u8] =
    include_bytes!("../../../worker-runtime/tests/fixtures/c8a/allstar_allmon.txt");
const M17_FIXTURE: &[u8] =
    include_bytes!("../../../worker-runtime/tests/fixtures/c8a/m17_hosts.json");
const BRANDMEISTER_FIXTURE: &[u8] =
    include_bytes!("../../../worker-runtime/tests/fixtures/c8a/brandmeister_talkgroups.json");

pub struct AmateurFixtures {
    pub pzk_nodes: i64,
    pub pzk_geolocated_nodes: i64,
    pub allstar_nodes: i64,
    pub m17_reflectors: i64,
    pub m17_poland_reflectors: i64,
    pub talkgroups: i64,
}

/// Seeds the amateur catalog from the worker fixtures and marks PZK,
/// BrandMeister talkgroups, AllStar, and M17 as freshly successful.
pub async fn seed(pool: &PgPool) -> AmateurFixtures {
    let pzk_snapshot = pzk::parse(PZK_FIXTURE).expect("PZK fixture");
    let allstar_snapshot = allstar::parse(ALLSTAR_FIXTURE).expect("AllStar fixture");
    let m17_snapshot = m17::parse(M17_FIXTURE).expect("M17 fixture");
    let brandmeister_snapshot =
        brandmeister_talkgroups::parse(BRANDMEISTER_FIXTURE).expect("BrandMeister fixture");

    for repeater in &pzk_snapshot.repeaters {
        insert_pzk_node(pool, repeater).await;
    }

    for node in &allstar_snapshot.nodes {
        sqlx::query(
            "INSERT INTO amateur_nodes
                 (network_id, external_id, callsign, name, modes, location_text,
                  country_code, source_key, license, attribution, confidence,
                  fetched_at, raw)
             VALUES ('ALLSTAR', $1, $2, $3, ARRAY['AllStar'], $4, 'PL', 'ALLSTAR',
                     $5, $6, 'UNKNOWN', now(), jsonb_build_object('marker', $7))",
        )
        .bind(&node.external_id)
        .bind(&node.callsign)
        .bind(&node.name)
        .bind(&node.location_text)
        .bind(allstar::LICENSE)
        .bind(allstar::ATTRIBUTION)
        .bind(RAW_SENTINEL)
        .execute(pool)
        .await
        .expect("AllStar node");
    }

    for reflector in &m17_snapshot.reflectors {
        sqlx::query(
            "INSERT INTO amateur_reflectors
                 (network_id, external_id, designator, name, modules, host, port,
                  country_code, sponsor, last_verified_at, source_key, license,
                  attribution, fetched_at, raw)
             VALUES ('M17', $1, $2, $3, $4, $5, $6, $7, $8, $9, 'M17', $10, $11,
                     now(), jsonb_build_object('marker', $12))",
        )
        .bind(&reflector.external_id)
        .bind(&reflector.designator)
        .bind(&reflector.name)
        .bind(&reflector.modules)
        .bind(&reflector.host)
        .bind(reflector.port)
        .bind(&reflector.country_code)
        .bind(&reflector.sponsor)
        .bind(reflector.last_verified_at)
        .bind(m17::LICENSE)
        .bind(m17::ATTRIBUTION)
        .bind(RAW_SENTINEL)
        .execute(pool)
        .await
        .expect("M17 reflector");
    }

    for talkgroup in &brandmeister_snapshot.talkgroups {
        sqlx::query(
            "INSERT INTO amateur_talkgroups
                 (network_id, tgid, name, country_code, source_key, external_id,
                  fetched_at, raw)
             VALUES ('BRANDMEISTER', $1, $2, NULL, 'BRANDMEISTER_TALKGROUPS', $3,
                     now(), jsonb_build_object('marker', $4))",
        )
        .bind(talkgroup.tgid)
        .bind(&talkgroup.name)
        .bind(&talkgroup.external_id)
        .bind(RAW_SENTINEL)
        .execute(pool)
        .await
        .expect("BrandMeister talkgroup");
    }

    // A frozen row that stays hidden while DVREF is disabled/pending. It
    // proves the gate is applied to the row, not only to the network catalog.
    sqlx::query(
        "INSERT INTO amateur_reflectors
             (network_id, external_id, designator, name, modules, host, port,
              country_code, sponsor, last_verified_at, source_key, license,
              attribution, fetched_at, raw)
         VALUES ('DVREF', 'YSF-TEST', 'YSF-TEST', 'Pending DVRef reflector',
                 ARRAY['A'], 'dvref.example.test', 42000, 'PL', 'DVRef', now(),
                 'DVREF', 'CC BY 4.0', 'Reflector data provided by DVRef', now(),
                 jsonb_build_object('marker', $1))",
    )
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("pending DVRef reflector");

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now(), last_attempt_at = now(), stale = false,
             last_error = NULL
         WHERE source_key IN ('PZK', 'BRANDMEISTER_TALKGROUPS', 'ALLSTAR', 'M17')",
    )
    .execute(pool)
    .await
    .expect("amateur freshness");

    sqlx::query(
        "UPDATE amateur_networks SET last_seen = now(), fetched_at = now()
         WHERE enabled",
    )
    .execute(pool)
    .await
    .expect("amateur network timestamps");

    AmateurFixtures {
        pzk_nodes: pzk_snapshot.repeaters.len() as i64,
        pzk_geolocated_nodes: pzk_snapshot
            .repeaters
            .iter()
            .filter(|repeater| repeater.location.is_some())
            .count() as i64,
        allstar_nodes: allstar_snapshot.nodes.len() as i64,
        m17_reflectors: m17_snapshot.reflectors.len() as i64,
        m17_poland_reflectors: m17_snapshot
            .reflectors
            .iter()
            .filter(|reflector| reflector.country_code.as_deref() == Some("PL"))
            .count() as i64,
        talkgroups: brandmeister_snapshot.talkgroups.len() as i64,
    }
}

/// Inserts one row produced by the PZK parser, preserving its optional point.
async fn insert_pzk_node(pool: &PgPool, repeater: &pzk::PzkRepeater) {
    match repeater.location {
        Some((latitude, longitude)) => {
            sqlx::query(
                "INSERT INTO amateur_nodes
                     (network_id, external_id, callsign, name, modes, freq_hz,
                      offset_hz, location, location_text, country_code, status,
                      last_seen_at, source_key, license, attribution, confidence,
                      fetched_at, raw)
                 VALUES ('PZK', $1, $2, $3, $4, $5, $6,
                         ST_SetSRID(ST_MakePoint($7, $8), 4326)::geography,
                         $9, $10, $11, $12, 'PZK', $13, $14, $15, now(),
                         jsonb_build_object('marker', $16))",
            )
            .bind(&repeater.external_id)
            .bind(&repeater.callsign)
            .bind(&repeater.name)
            .bind(&repeater.modes)
            .bind(repeater.freq_hz)
            .bind(repeater.offset_hz)
            .bind(longitude)
            .bind(latitude)
            .bind(&repeater.location_text)
            .bind(repeater.country_code)
            .bind(&repeater.status)
            .bind(repeater.last_seen_at)
            .bind(pzk::LICENSE)
            .bind(pzk::ATTRIBUTION)
            .bind(repeater.confidence)
            .bind(RAW_SENTINEL)
            .execute(pool)
            .await
            .expect("PZK node");
        }
        None => {
            sqlx::query(
                "INSERT INTO amateur_nodes
                     (network_id, external_id, callsign, name, modes, freq_hz,
                      offset_hz, location, location_text, country_code, status,
                      last_seen_at, source_key, license, attribution, confidence,
                      fetched_at, raw)
                 VALUES ('PZK', $1, $2, $3, $4, $5, $6, NULL, $7, $8, $9, $10,
                         'PZK', $11, $12, $13, now(),
                         jsonb_build_object('marker', $14))",
            )
            .bind(&repeater.external_id)
            .bind(&repeater.callsign)
            .bind(&repeater.name)
            .bind(&repeater.modes)
            .bind(repeater.freq_hz)
            .bind(repeater.offset_hz)
            .bind(&repeater.location_text)
            .bind(repeater.country_code)
            .bind(&repeater.status)
            .bind(repeater.last_seen_at)
            .bind(pzk::LICENSE)
            .bind(pzk::ATTRIBUTION)
            .bind(repeater.confidence)
            .bind(RAW_SENTINEL)
            .execute(pool)
            .await
            .expect("PZK node without a point");
        }
    }
}

/// Inserts the focused no-point PZK fixture row and returns its external id.
/// The JSON API must count it while the MVT layer must skip it.
pub async fn seed_no_point_node(pool: &PgPool) -> String {
    let snapshot = pzk::parse(PZK_NO_POINT_FIXTURE).expect("PZK no-point fixture");
    let repeater = snapshot
        .repeaters
        .first()
        .expect("one no-point repeater in the fixture");
    assert!(
        repeater.location.is_none(),
        "the focused fixture must have no exact and no locator point"
    );
    insert_pzk_node(pool, repeater).await;
    repeater.external_id.clone()
}

/// Opens or closes the `source_catalog` gate for one source.
pub async fn set_source_gate(pool: &PgPool, source_key: &str, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $2, license_status = $3
         WHERE key = $1",
    )
    .bind(source_key)
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("source gate");
}

/// Opens or closes the `amateur_networks.enabled` flag for one network.
pub async fn set_network_enabled(pool: &PgPool, network_id: &str, enabled: bool) {
    sqlx::query("UPDATE amateur_networks SET enabled = $2 WHERE network_id = $1")
        .bind(network_id)
        .bind(enabled)
        .execute(pool)
        .await
        .expect("network gate");
}

/// Ages every enabled-source success so the summary reports staleness.
pub async fn age_enabled_freshness(pool: &PgPool, days: i32) {
    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now() - make_interval(days => $1),
             last_attempt_at = now() - make_interval(days => $1),
             stale = true
         WHERE source_key IN ('PZK', 'BRANDMEISTER_TALKGROUPS', 'ALLSTAR', 'M17')",
    )
    .bind(days)
    .execute(pool)
    .await
    .expect("age amateur freshness");
}

/// Ages one source's success so a mixed fresh/stale summary can be tested.
pub async fn age_source_freshness(pool: &PgPool, source_key: &str, days: i32) {
    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now() - make_interval(days => $1),
             last_attempt_at = now() - make_interval(days => $1),
             stale = true
         WHERE source_key = $2",
    )
    .bind(days)
    .bind(source_key)
    .execute(pool)
    .await
    .expect("age one amateur source");
}
