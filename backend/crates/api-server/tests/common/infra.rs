//! Shared Phase C13a RIPE Atlas fixtures for the JSON and MVT tests.
//!
//! Rows are inserted directly into `infra_atlas_probe`; no test contacts
//! `atlas.ripe.net` or `www.peeringdb.com`. The fixtures cover all three Atlas
//! statuses, a foreign-country probe, an inactive probe, a probe without a
//! geometry, and owner/tag text that must never reach the API or a tile.
//!
//! `description` is the reserved worker-never-populated column. It is filled
//! here with a sentinel so a route that accidentally selects it fails the
//! leak tests. Tag objects carry an extra `note`/`address` member beyond the
//! worker's name/slug shape for the same reason.

use chrono::{TimeZone, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

/// Marker stored in `infra_atlas_probe.description`.
pub const DESCRIPTION_SENTINEL: &str = "ATLAS_OWNER_TEXT_MUST_NOT_LEAK";
/// Marker stored in an extra tag-object member.
pub const TAG_SENTINEL: &str = "ATLAS_TAG_EXTRA_MUST_NOT_LEAK";

pub const CONNECTED_ANCHOR_ID: i64 = 1001;
pub const DISCONNECTED_ID: i64 = 1002;
pub const ABANDONED_ID: i64 = 1003;
pub const FOREIGN_ID: i64 = 1004;
pub const INACTIVE_ID: i64 = 1005;
pub const CONNECTED_SLUG_TAG_ID: i64 = 1006;
pub const DISCONNECTED_OTHER_ID: i64 = 1007;
pub const NULL_GEOMETRY_ID: i64 = 1008;

pub struct AtlasFixtures {
    pub total_rows: i64,
    pub active_rows: i64,
    pub connected_pl: i64,
    pub disconnected_pl: i64,
    pub abandoned_pl: i64,
    pub all_pl: i64,
    pub mapped_rows: i64,
}

/// Seeds eight probes:
///
/// - 1001 connected PL, anchor, full metadata, geometry;
/// - 1002 disconnected PL, geometry;
/// - 1003 abandoned PL, geometry;
/// - 1004 connected DE, geometry (list only when `country=DE`; never mapped);
/// - 1005 connected PL but `active=false` (never returned);
/// - 1006 connected PL with slug-only and blank-name tags and an extra tag member;
/// - 1007 disconnected PL;
/// - 1008 connected PL without geometry (list keeps it, MVT omits it).
///
/// Seven rows are active, five active Polish probes have non-null geometry,
/// and six active probes are Polish.
pub async fn seed(pool: &PgPool) -> AtlasFixtures {
    insert_probe(
        pool,
        CONNECTED_ANCHOR_ID,
        1,
        "Connected",
        "PL",
        Some(5617),
        Some(3_241_000_000_i64),
        Some(true),
        Some(true),
        json!([
            {"name": "IPv4", "slug": "ipv4"},
            {"name": "Anchor", "slug": "anchor"}
        ]),
        Some("192.0.2.0/24"),
        Some("2001:db8::/32"),
        Some((21.0, 52.2)),
        true,
    )
    .await;
    insert_probe(
        pool,
        DISCONNECTED_ID,
        2,
        "Disconnected",
        "PL",
        Some(6830),
        None,
        Some(false),
        Some(true),
        json!([{"name": "Home", "slug": "home"}]),
        Some("198.51.100.0/24"),
        None,
        Some((19.9, 50.0)),
        true,
    )
    .await;
    insert_probe(
        pool,
        ABANDONED_ID,
        3,
        "Abandoned",
        "PL",
        None,
        Some(2_000_000_000_i64),
        Some(false),
        Some(false),
        json!([{"name": "Old", "slug": "old"}]),
        None,
        None,
        Some((18.0, 50.1)),
        true,
    )
    .await;
    insert_probe(
        pool,
        FOREIGN_ID,
        1,
        "Connected",
        "DE",
        Some(3320),
        None,
        Some(false),
        Some(true),
        json!([]),
        Some("203.0.113.0/24"),
        None,
        Some((13.4, 52.5)),
        true,
    )
    .await;
    insert_probe(
        pool,
        INACTIVE_ID,
        1,
        "Connected",
        "PL",
        Some(8300),
        None,
        Some(false),
        Some(true),
        json!([{"name": "Inactive", "slug": "inactive"}]),
        None,
        None,
        Some((16.9, 52.4)),
        false,
    )
    .await;
    insert_probe(
        pool,
        CONNECTED_SLUG_TAG_ID,
        1,
        "Connected",
        "PL",
        Some(12912),
        None,
        Some(false),
        Some(true),
        json!([
            {"name": "Anycast", "slug": "anycast"},
            {"slug": "slug-only", "note": TAG_SENTINEL, "address": "PRIVATE_ADDRESS"},
            {"name": "   ", "slug": "blank-name", "note": TAG_SENTINEL}
        ]),
        Some("192.0.2.128/25"),
        None,
        Some((18.6, 54.4)),
        true,
    )
    .await;
    insert_probe(
        pool,
        DISCONNECTED_OTHER_ID,
        2,
        "Disconnected",
        "PL",
        Some(5617),
        None,
        Some(false),
        Some(true),
        json!([{"name": "Mobile", "slug": "mobile"}]),
        None,
        None,
        Some((17.0, 51.1)),
        true,
    )
    .await;
    insert_probe(
        pool,
        NULL_GEOMETRY_ID,
        1,
        "Connected",
        "PL",
        Some(8335),
        None,
        Some(false),
        Some(true),
        json!([{"name": "NoGeometry", "slug": "no-geometry"}]),
        None,
        None,
        None,
        true,
    )
    .await;

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = $1, last_attempt_at = $1, stale = false, last_error = NULL
         WHERE source_key = 'RIPE_ATLAS'",
    )
    .bind(Utc.with_ymd_and_hms(2026, 12, 5, 3, 0, 0).unwrap())
    .execute(pool)
    .await
    .expect("Atlas freshness");

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = NULL, last_attempt_at = $1, stale = true,
             last_error = 'prior permission required'
         WHERE source_key = 'PEERINGDB'",
    )
    .bind(Utc.with_ymd_and_hms(2026, 12, 5, 4, 0, 0).unwrap())
    .execute(pool)
    .await
    .expect("PeeringDB freshness");

    AtlasFixtures {
        total_rows: 8,
        active_rows: 7,
        connected_pl: 3,
        disconnected_pl: 2,
        abandoned_pl: 1,
        all_pl: 6,
        mapped_rows: 5,
    }
}

/// Opens or closes a source catalogue gate.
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

#[allow(clippy::too_many_arguments)]
async fn insert_probe(
    pool: &PgPool,
    probe_id: i64,
    status_id: i16,
    status_name: &str,
    country_code: &str,
    asn_v4: Option<i64>,
    asn_v6: Option<i64>,
    is_anchor: Option<bool>,
    is_public: Option<bool>,
    tags: Value,
    prefix_v4: Option<&str>,
    prefix_v6: Option<&str>,
    point: Option<(f64, f64)>,
    active: bool,
) {
    let (lon, lat) = match point {
        Some((lon, lat)) => (Some(lon), Some(lat)),
        None => (None, None),
    };

    sqlx::query(
        "INSERT INTO infra_atlas_probe
             (probe_id, status_id, status_name, country_code, asn_v4, asn_v6,
              is_anchor, is_public, description, tags_json, prefix_v4, prefix_v6,
              first_connected, last_connected, total_uptime, geom, precision,
              fetched_at, last_seen_at, active)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
                 $13, $14, $15,
                 ST_SetSRID(ST_MakePoint($16, $17), 4326),
                 'obfuscated', now(), now(), $18)",
    )
    .bind(probe_id)
    .bind(status_id)
    .bind(status_name)
    .bind(country_code)
    .bind(asn_v4)
    .bind(asn_v6)
    .bind(is_anchor)
    .bind(is_public)
    .bind(DESCRIPTION_SENTINEL)
    .bind(tags)
    .bind(prefix_v4)
    .bind(prefix_v6)
    .bind(Utc.with_ymd_and_hms(2015, 1, 1, 0, 0, 0).unwrap())
    .bind(Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap())
    .bind(100_000_i64)
    .bind(lon)
    .bind(lat)
    .bind(active)
    .execute(pool)
    .await
    .unwrap_or_else(|error| panic!("insert Atlas probe {probe_id}: {error}"));
}
