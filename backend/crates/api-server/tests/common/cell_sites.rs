//! Shared Phase C14a OpenCelliD fixtures for the JSON and MVT tests.
//!
//! Rows are inserted directly into `cell_sites`; no test contacts
//! `opencellid.org` and no token is used. The fixtures cover multiple radios,
//! an optional PSC/PCI, missing range/samples, a row without a usable
//! coordinate, an inactive row, and an active row outside the list/tile bbox.
//! Every row stores the exact CC BY-SA 4.0 attribution and a `raw` sentinel so
//! a response or tile that leaks `raw` fails the tests.
//!
//! All mapped fixtures sit inside the z=10 tile `571/337`, which covers the
//! central Poland area around (21.0, 52.2).

use chrono::{TimeZone, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

use worker_runtime::sources::opencellid;

/// Marker stored in every fixture's `raw` column.
pub const RAW_SENTINEL: &str = "OPENCELLID_RAW_MUST_NOT_LEAK";
/// The exact licence attached to every OpenCelliD row.
pub const LICENSE: &str = opencellid::LICENSE;
/// The exact attribution attached to every OpenCelliD row.
pub const ATTRIBUTION: &str = opencellid::ATTRIBUTION;
/// The bbox used by the list tests; it contains the three mapped fixtures.
pub const BBOX: &str = "20.9,52.1,21.1,52.25";
/// z/x/y used by the tile tests: the central-Poland tile at zoom 10.
pub const TILE_Z: u32 = 10;
pub const TILE_X: u32 = 571;
pub const TILE_Y: u32 = 337;

pub const LTE_ID: i64 = 9001;
pub const GSM_ID: i64 = 9002;
pub const UMTS_ID: i64 = 9003;
pub const NULL_LOCATION_ID: i64 = 9004;
pub const INACTIVE_ID: i64 = 9005;
pub const OUTSIDE_ID: i64 = 9006;

pub const LTE_EXTERNAL_ID: &str = "LTE:260:1:12345:6789:123";
pub const GSM_EXTERNAL_ID: &str = "GSM:260:2:22001:33001";
pub const UMTS_EXTERNAL_ID: &str = "UMTS:260:1:12346:7000:321";

pub struct CellSiteFixtures {
    /// Active rows with a location inside [`BBOX`].
    pub mapped_rows: i64,
    /// Active rows in total, including the row without a location.
    pub active_rows: i64,
    pub all_rows: i64,
}

/// Seeds six cell sites:
///
/// - 9001 LTE/260/1 with PCI, range, samples, and a point;
/// - 9002 GSM/260/2 without a PSC/PCI and with a point;
/// - 9003 UMTS/260/1 with a PSC and missing range/samples;
/// - 9004 NR/260/3 without a usable coordinate (detail only, never mapped);
/// - 9005 LTE/260/1 inactive with a point (never returned or mapped);
/// - 9006 LTE/260/1 active outside the list bbox and tile.
pub async fn seed(pool: &PgPool) -> CellSiteFixtures {
    let fetched_at = Utc
        .with_ymd_and_hms(2026, 12, 5, 2, 30, 0)
        .single()
        .expect("valid fetched_at");

    insert_cell(
        pool,
        LTE_ID,
        LTE_EXTERNAL_ID,
        "LTE",
        1,
        12345,
        6789,
        Some(123),
        Some((21.0, 52.2)),
        Some(1500),
        Some(12),
        true,
        fetched_at,
        "cell raw LTE",
    )
    .await;
    insert_cell(
        pool,
        GSM_ID,
        GSM_EXTERNAL_ID,
        "GSM",
        2,
        22001,
        33001,
        None,
        Some((21.02, 52.21)),
        Some(9000),
        Some(4),
        true,
        fetched_at,
        "cell raw GSM",
    )
    .await;
    insert_cell(
        pool,
        UMTS_ID,
        UMTS_EXTERNAL_ID,
        "UMTS",
        1,
        12346,
        7000,
        Some(321),
        Some((21.05, 52.18)),
        None,
        None,
        true,
        fetched_at,
        "cell raw UMTS",
    )
    .await;
    insert_cell(
        pool,
        NULL_LOCATION_ID,
        "NR:260:3:30001:40001",
        "NR",
        3,
        30001,
        40001,
        None,
        None,
        Some(250),
        Some(2),
        true,
        fetched_at,
        "cell raw no location",
    )
    .await;
    insert_cell(
        pool,
        INACTIVE_ID,
        "LTE:260:1:12347:7001:124",
        "LTE",
        1,
        12347,
        7001,
        Some(124),
        Some((21.01, 52.19)),
        Some(2000),
        Some(7),
        false,
        fetched_at,
        "cell raw inactive",
    )
    .await;
    insert_cell(
        pool,
        OUTSIDE_ID,
        "LTE:260:1:12348:7002:125",
        "LTE",
        1,
        12348,
        7002,
        Some(125),
        Some((19.0, 50.0)),
        Some(3000),
        Some(9),
        true,
        fetched_at,
        "cell raw outside",
    )
    .await;

    CellSiteFixtures {
        mapped_rows: 3,
        active_rows: 5,
        all_rows: 6,
    }
}

/// Opens or closes a source catalogue gate.
pub async fn set_source_gate(pool: &PgPool, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $1, license_status = $2
         WHERE key = 'OPENCELLID'",
    )
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("source gate");
}

/// Inserts `count` extra active LTE cells inside the list bbox and z=10 tile.
pub async fn seed_cap_rows(pool: &PgPool, count: i32) {
    sqlx::query(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, location,
              range_m, samples, first_seen_at, updated_at, fetched_at, active,
              license, attribution, raw)
         SELECT 'OPENCELLID', 'LTE:260:9:900:' || g, 'LTE', 260, 9, 900, g,
                ST_SetSRID(
                    ST_MakePoint(21.0 + (g % 50) * 0.0005, 52.2), 4326
                )::geography,
                100, 1, now(), now(), now(), true, $1, $2, '{}'::jsonb
         FROM generate_series(1, $3) AS g",
    )
    .bind(LICENSE)
    .bind(ATTRIBUTION)
    .bind(count)
    .execute(pool)
    .await
    .expect("cap rows");
}

#[allow(clippy::too_many_arguments)]
async fn insert_cell(
    pool: &PgPool,
    id: i64,
    external_id: &str,
    radio: &str,
    mnc: i16,
    lac: i64,
    cid: i64,
    pci_psc: Option<i32>,
    point: Option<(f64, f64)>,
    range_m: Option<i32>,
    samples: Option<i32>,
    active: bool,
    fetched_at: chrono::DateTime<Utc>,
    raw_note: &str,
) {
    let raw: Value = json!({"note": raw_note, "secret": RAW_SENTINEL});

    sqlx::query(
        "INSERT INTO cell_sites
             (id, source_key, external_id, radio, mcc, mnc, lac, cid, pci_psc,
              location, range_m, samples, first_seen_at, updated_at, fetched_at,
              active, license, attribution, raw)
         VALUES ($1, 'OPENCELLID', $2, $3, 260, $4, $5, $6, $7,
                 CASE WHEN $8::float8 IS NULL THEN NULL
                      ELSE ST_SetSRID(ST_MakePoint($8, $9), 4326)::geography
                 END,
                 $10, $11, $12, $12, $13, $14, $15, $16, $17)",
    )
    .bind(id)
    .bind(external_id)
    .bind(radio)
    .bind(mnc)
    .bind(lac)
    .bind(cid)
    .bind(pci_psc)
    .bind(point.map(|(lon, _)| lon))
    .bind(point.map(|(_, lat)| lat))
    .bind(range_m)
    .bind(samples)
    .bind(fetched_at)
    .bind(fetched_at)
    .bind(active)
    .bind(LICENSE)
    .bind(ATTRIBUTION)
    .bind(raw)
    .execute(pool)
    .await
    .unwrap_or_else(|error| panic!("insert cell site {external_id}: {error}"));
}
