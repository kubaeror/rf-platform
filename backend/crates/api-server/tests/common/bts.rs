//! Shared BTS canonical-layer fixtures for the JSON and MVT tests.
//!
//! The raw UKE `network_sites` and OpenCelliD `cell_sites` rows are inserted
//! directly, then the real `bts-matcher` is run to build `bts_sites` and
//! `bts_site_members`. That keeps the fixture faithful to the derived layer's
//! grouping, matching, and stable `site_key` rules instead of hand-writing an
//! approximation.
//!
//! The fixture covers:
//! - two Orange UKE bands (LTE 1800 + NR 2100) at one site, matched to one
//!   OpenCelliD LTE cell 40 m away;
//! - one Plus GSM-R UKE site with no match;
//! - one unmatched OpenCelliD LTE cell in its own cluster;
//! - one OpenCelliD cell without a location (detail-only, never mapped);
//! - one ambiguous LTE cell equidistant from two Orange UKE permits;
//! - one UKE site without `source_license` to exercise the licence fallback;
//! - three UKE sites with mixed statuses (ACTIVE + EXPIRED, EXPIRED +
//!   CONFIRMED_DEAD, CONFIRMED_DEAD only).
//!
//! Every OpenCelliD row carries a `raw` sentinel so a response or tile that
//! leaks `raw` fails the tests. No test contacts `opencellid.org`.

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use sqlx::PgPool;
use uuid::Uuid;
use worker_runtime::load_policy;
use worker_runtime::sources::bts_matcher;

/// Marker stored in every cell fixture's `raw` column.
pub const RAW_SENTINEL: &str = "RAW_SECRET_BTS";
/// The exact OpenCelliD licence attached to every cell row.
pub const OPENCELLID_LICENSE: &str = bts_matcher::LICENSE;
/// The exact mandated OpenCelliD attribution.
pub const OPENCELLID_ATTRIBUTION: &str = bts_matcher::ATTRIBUTION;
/// UKE attribution fallback when `source_catalog.attribution` is empty.
pub const UKE_ATTRIBUTION: &str = "Urząd Komunikacji Elektronicznej";
/// UKE licence fallback for a permit row without `source_license`.
pub const UKE_LICENSE_FALLBACK: &str = "CC BY 4.0";

/// The list bbox containing the two UKE sites and both mapped cell sites.
pub const BBOX: &str = "20.9,52.1,21.2,52.3";
/// A tight bbox around the Orange site only.
pub const ORANGE_BBOX: &str = "20.999,52.199,21.001,52.201";
/// z/x/y used by the tile tests: the central-Poland tile at zoom 10.
pub const TILE_Z: u32 = 10;
pub const TILE_X: u32 = 571;
pub const TILE_Y: u32 = 337;
/// z/x/y at zoom 9, the deepest zoom below the cell-only cut-off.
pub const LOW_TILE_Z: u32 = 9;
pub const LOW_TILE_X: u32 = 285;
pub const LOW_TILE_Y: u32 = 168;

/// Bbox and tiles around the ambiguous cluster at (18.0, 51.0), kept away from
/// the main fixture so existing list/tile counts stay unchanged.
pub const AMBIGUOUS_BBOX: &str = "17.99,50.99,18.01,51.01";
pub const AMBIGUOUS_TILE_Z: u32 = 10;
pub const AMBIGUOUS_TILE_X: u32 = 563;
pub const AMBIGUOUS_TILE_Y: u32 = 342;
pub const AMBIGUOUS_LOW_TILE_Z: u32 = 9;
pub const AMBIGUOUS_LOW_TILE_X: u32 = 281;
pub const AMBIGUOUS_LOW_TILE_Y: u32 = 171;
/// Bbox around the mixed-status UKE fixtures at (16.0, 50.0).
pub const MIXED_BBOX: &str = "15.99,49.99,16.01,50.01";

pub const ORANGE_LON: f64 = 21.0;
pub const ORANGE_LAT: f64 = 52.2;
pub const PLUS_LON: f64 = 21.05;
pub const PLUS_LAT: f64 = 52.25;
pub const AMBIGUOUS_LON: f64 = 18.0;
pub const AMBIGUOUS_LAT: f64 = 51.0;
pub const MIXED_LON: f64 = 16.0;
pub const MIXED_LAT: f64 = 50.0;

pub struct RawFixtures {
    pub orange_lte_id: Uuid,
    pub orange_nr_id: Uuid,
    pub plus_id: Uuid,
    pub matched_cell_id: i64,
    pub cell_only_id: i64,
    pub no_location_cell_id: i64,
    pub ambiguous_cell_id: i64,
    pub fallback_uke_id: Uuid,
    pub active_wins_id: Uuid,
    pub expired_wins_id: Uuid,
    pub dead_id: Uuid,
}

pub struct BtsFixtures {
    pub orange_key: String,
    pub plus_key: String,
    pub cell_only_key: String,
    pub no_location_key: String,
    pub ambiguous_key: String,
    pub fallback_key: String,
    pub active_wins_key: String,
    pub expired_wins_key: String,
    pub dead_key: String,
    pub matched_cell_id: i64,
    pub cell_only_id: i64,
}

/// Inserts the raw UKE and OpenCelliD rows without running the matcher.
pub async fn seed_raw(pool: &PgPool) -> RawFixtures {
    let orange_id = insert_operator(pool, "Orange").await;
    let plus_id = insert_operator(pool, "Plus").await;

    let orange_lte_id = insert_uke(
        pool,
        UkeSeed {
            label: "bts-orange-lte",
            permit_number: "PERMIT-ORANGE-LTE",
            operator_id: Some(orange_id),
            network_type: "LTE",
            band_min_hz: 1_710_000_000,
            band_max_hz: 1_880_000_000,
            center_hz: 1_795_000_000,
            site_ref: "WAW-01",
            lon: ORANGE_LON,
            lat: ORANGE_LAT,
            location_name: "Warszawa",
            source_dataset: "LTE1800.xlsx",
            status: "ACTIVE",
            source_license: Some("CC BY 4.0"),
        },
    )
    .await;
    let orange_nr_id = insert_uke(
        pool,
        UkeSeed {
            label: "bts-orange-nr",
            permit_number: "PERMIT-ORANGE-NR",
            operator_id: Some(orange_id),
            network_type: "NR",
            band_min_hz: 1_920_000_000,
            band_max_hz: 2_170_000_000,
            center_hz: 2_045_000_000,
            site_ref: "WAW-01",
            lon: ORANGE_LON,
            lat: ORANGE_LAT,
            location_name: "Warszawa",
            source_dataset: "NR2100.xlsx",
            status: "ACTIVE",
            source_license: Some("CC BY 4.0"),
        },
    )
    .await;
    let plus_uke_id = insert_uke(
        pool,
        UkeSeed {
            label: "bts-plus-gsmr",
            permit_number: "PERMIT-PLUS-GSMR",
            operator_id: Some(plus_id),
            network_type: "GSM-R",
            band_min_hz: 876_000_000,
            band_max_hz: 925_000_000,
            center_hz: 900_500_000,
            site_ref: "KRK-01",
            lon: PLUS_LON,
            lat: PLUS_LAT,
            location_name: "Kraków",
            source_dataset: "GSM-R.xlsx",
            status: "ACTIVE",
            source_license: Some("CC BY 4.0"),
        },
    )
    .await;

    // Two Orange UKE sites 200 m either side of one LTE cell make the cell
    // AMBIGUOUS: both candidates score 90 and the confidence gap is 0.
    let (ambiguous_left_lon, ambiguous_left_lat) =
        offset_point(AMBIGUOUS_LON, AMBIGUOUS_LAT, -200.0, 0.0);
    let (ambiguous_right_lon, ambiguous_right_lat) =
        offset_point(AMBIGUOUS_LON, AMBIGUOUS_LAT, 200.0, 0.0);
    for (label, permit, site_ref, lon, lat) in [
        (
            "bts-ambiguous-left",
            "PERMIT-ORANGE-AMB-1",
            "AMB-01",
            ambiguous_left_lon,
            ambiguous_left_lat,
        ),
        (
            "bts-ambiguous-right",
            "PERMIT-ORANGE-AMB-2",
            "AMB-02",
            ambiguous_right_lon,
            ambiguous_right_lat,
        ),
    ] {
        insert_uke(
            pool,
            UkeSeed {
                label,
                permit_number: permit,
                operator_id: Some(orange_id),
                network_type: "LTE",
                band_min_hz: 1_710_000_000,
                band_max_hz: 1_880_000_000,
                center_hz: 1_795_000_000,
                site_ref,
                lon,
                lat,
                location_name: "Poznań",
                source_dataset: "LTE1800.xlsx",
                status: "ACTIVE",
                source_license: Some("CC BY 4.0"),
            },
        )
        .await;
    }

    let fallback_uke_id = insert_uke(
        pool,
        UkeSeed {
            label: "bts-fallback-licence",
            permit_number: "PERMIT-PLUS-FALLBACK",
            operator_id: Some(plus_id),
            network_type: "LTE",
            band_min_hz: 1_710_000_000,
            band_max_hz: 1_880_000_000,
            center_hz: 1_795_000_000,
            site_ref: "WRO-FALLBACK",
            lon: MIXED_LON,
            lat: MIXED_LAT,
            location_name: "Wrocław",
            source_dataset: "LTE1800.xlsx",
            status: "ACTIVE",
            source_license: None,
        },
    )
    .await;

    let active_wins_id = insert_uke(
        pool,
        UkeSeed {
            label: "bts-mixed-active",
            permit_number: "PERMIT-MIX-ACTIVE",
            operator_id: Some(orange_id),
            network_type: "LTE",
            band_min_hz: 1_710_000_000,
            band_max_hz: 1_880_000_000,
            center_hz: 1_795_000_000,
            site_ref: "MIX-AE",
            lon: MIXED_LON,
            lat: MIXED_LAT,
            location_name: "Wrocław",
            source_dataset: "LTE1800.xlsx",
            status: "ACTIVE",
            source_license: Some("CC BY 4.0"),
        },
    )
    .await;
    insert_uke(
        pool,
        UkeSeed {
            label: "bts-mixed-active-expired",
            permit_number: "PERMIT-MIX-EXPIRED",
            operator_id: Some(orange_id),
            network_type: "NR",
            band_min_hz: 1_920_000_000,
            band_max_hz: 2_170_000_000,
            center_hz: 2_045_000_000,
            site_ref: "MIX-AE",
            lon: MIXED_LON,
            lat: MIXED_LAT,
            location_name: "Wrocław",
            source_dataset: "NR2100.xlsx",
            status: "EXPIRED",
            source_license: Some("CC BY 4.0"),
        },
    )
    .await;

    let expired_wins_id = insert_uke(
        pool,
        UkeSeed {
            label: "bts-mixed-expired",
            permit_number: "PERMIT-MIX-EXPIRED-WINS",
            operator_id: Some(orange_id),
            network_type: "LTE",
            band_min_hz: 1_710_000_000,
            band_max_hz: 1_880_000_000,
            center_hz: 1_795_000_000,
            site_ref: "MIX-ED",
            lon: MIXED_LON,
            lat: MIXED_LAT,
            location_name: "Wrocław",
            source_dataset: "LTE1800.xlsx",
            status: "EXPIRED",
            source_license: Some("CC BY 4.0"),
        },
    )
    .await;
    insert_uke(
        pool,
        UkeSeed {
            label: "bts-mixed-expired-dead",
            permit_number: "PERMIT-MIX-DEAD",
            operator_id: Some(orange_id),
            network_type: "NR",
            band_min_hz: 1_920_000_000,
            band_max_hz: 2_170_000_000,
            center_hz: 2_045_000_000,
            site_ref: "MIX-ED",
            lon: MIXED_LON,
            lat: MIXED_LAT,
            location_name: "Wrocław",
            source_dataset: "NR2100.xlsx",
            status: "CONFIRMED_DEAD",
            source_license: Some("CC BY 4.0"),
        },
    )
    .await;

    let dead_id = insert_uke(
        pool,
        UkeSeed {
            label: "bts-mixed-dead",
            permit_number: "PERMIT-MIX-DEAD-ONLY",
            operator_id: Some(orange_id),
            network_type: "LTE",
            band_min_hz: 1_710_000_000,
            band_max_hz: 1_880_000_000,
            center_hz: 1_795_000_000,
            site_ref: "MIX-D",
            lon: MIXED_LON,
            lat: MIXED_LAT,
            location_name: "Wrocław",
            source_dataset: "LTE1800.xlsx",
            status: "CONFIRMED_DEAD",
            source_license: Some("CC BY 4.0"),
        },
    )
    .await;

    let (matched_lon, matched_lat) = offset_point(ORANGE_LON, ORANGE_LAT, 40.0, 0.0);
    let (cell_only_lon, cell_only_lat) = offset_point(PLUS_LON, PLUS_LAT, 0.0, 700.0);

    let matched_cell_id = insert_cell(
        pool,
        "BTS-LTE-ORANGE-3",
        "LTE",
        3,
        4103,
        Some((matched_lon, matched_lat)),
        Some(500),
        Some(50),
    )
    .await;
    let cell_only_id = insert_cell(
        pool,
        "BTS-LTE-PLUS-1",
        "LTE",
        1,
        2201,
        Some((cell_only_lon, cell_only_lat)),
        Some(100),
        Some(4),
    )
    .await;
    let no_location_cell_id = insert_cell(
        pool,
        "BTS-NR-NOLOC-9",
        "NR",
        9,
        9909,
        None,
        Some(250),
        Some(2),
    )
    .await;
    let ambiguous_cell_id = insert_cell(
        pool,
        "BTS-LTE-AMBIGUOUS-3",
        "LTE",
        3,
        3303,
        Some((AMBIGUOUS_LON, AMBIGUOUS_LAT)),
        Some(500),
        Some(0),
    )
    .await;

    RawFixtures {
        orange_lte_id,
        orange_nr_id,
        plus_id: plus_uke_id,
        matched_cell_id,
        cell_only_id,
        no_location_cell_id,
        ambiguous_cell_id,
        fallback_uke_id,
        active_wins_id,
        expired_wins_id,
        dead_id,
    }
}

/// Runs the real derived matcher and returns the stable fixture keys.
pub async fn seed(pool: &PgPool) -> BtsFixtures {
    let raw = seed_raw(pool).await;
    run_matcher(pool).await;
    fixtures_for(pool, &raw).await
}

/// Rebuilds the derived layer from the current raw rows.
pub async fn run_matcher(pool: &PgPool) {
    let policy = load_policy(pool, bts_matcher::SOURCE)
        .await
        .expect("BTS_MATCH source policy");
    let stats = bts_matcher::run(pool, &policy)
        .await
        .expect("BTS matcher run");
    assert!(stats.is_some(), "BTS matcher must run while approved");
}

/// Inserts `count` extra unmatched cells that cluster into one derived site.
/// Returns the anchor cell id, which is also the `cell:{id}` site key.
pub async fn seed_cap_cells(pool: &PgPool, count: i32) -> i64 {
    sqlx::query_scalar(
        "WITH inserted AS (
             INSERT INTO cell_sites
                 (source_key, external_id, radio, mcc, mnc, lac, cid, location,
                  range_m, samples, first_seen_at, updated_at, fetched_at, active,
                  license, attribution, raw)
             SELECT 'OPENCELLID', 'BTS-CAP:' || g, 'LTE', 260, 9, 900, g,
                    ST_SetSRID(ST_MakePoint(21.02, 52.22), 4326)::geography,
                    100, 1, now() - interval '1 day', now() - interval '1 hour',
                    now(), true, $1, $2, jsonb_build_object('marker', $3)
             FROM generate_series(1, $4) AS g
             RETURNING id
         )
         SELECT min(id) FROM inserted",
    )
    .bind(OPENCELLID_LICENSE)
    .bind(OPENCELLID_ATTRIBUTION)
    .bind(RAW_SENTINEL)
    .bind(count)
    .fetch_one(pool)
    .await
    .expect("cap cells")
}

/// Inserts `count` extra unmatched cells on a ~200 m grid inside the main
/// render tile. Each cell is its own DBSCAN cluster (the spacing exceeds the
/// 150 m radius) and becomes one canonical OpenCelliD-only site, so `count`
/// cells yield `count` visible tile features. Returns the smallest inserted
/// cell id.
pub async fn seed_cap_sites(pool: &PgPool, count: i32) -> i64 {
    sqlx::query_scalar(
        "WITH inserted AS (
             INSERT INTO cell_sites
                 (source_key, external_id, radio, mcc, mnc, lac, cid, location,
                  range_m, samples, first_seen_at, updated_at, fetched_at, active,
                  license, attribution, raw)
             SELECT 'OPENCELLID', 'BTS-TILECAP:' || g, 'LTE', 260, 9, 100, g,
                    ST_SetSRID(ST_MakePoint(
                        20.76 + ((g - 1) % 91) * 0.003,
                        52.12 + ((g - 1) / 91) * 0.0018
                    ), 4326)::geography,
                    100, 1, now() - interval '1 day', now() - interval '1 hour',
                    now(), true, $1, $2, jsonb_build_object('marker', $3)
             FROM generate_series(1, $4) AS g
             RETURNING id
         )
         SELECT min(id) FROM inserted",
    )
    .bind(OPENCELLID_LICENSE)
    .bind(OPENCELLID_ATTRIBUTION)
    .bind(RAW_SENTINEL)
    .bind(count)
    .fetch_one(pool)
    .await
    .expect("cap sites")
}

/// Opens or closes the derived matcher gate.
pub async fn set_bts_gate(pool: &PgPool, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $1, license_status = $2
         WHERE key = 'BTS_MATCH'",
    )
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("BTS_MATCH gate");
}

/// Opens or closes the OpenCelliD source gate.
pub async fn set_opencellid_gate(pool: &PgPool, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $1, license_status = $2
         WHERE key = 'OPENCELLID'",
    )
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("OPENCELLID gate");
}

async fn fixtures_for(pool: &PgPool, raw: &RawFixtures) -> BtsFixtures {
    BtsFixtures {
        orange_key: network_site_key(pool, raw.orange_lte_id).await,
        plus_key: network_site_key(pool, raw.plus_id).await,
        cell_only_key: bts_matcher::cell_site_key(raw.cell_only_id),
        no_location_key: bts_matcher::cell_site_key(raw.no_location_cell_id),
        ambiguous_key: bts_matcher::cell_site_key(raw.ambiguous_cell_id),
        fallback_key: network_site_key(pool, raw.fallback_uke_id).await,
        active_wins_key: network_site_key(pool, raw.active_wins_id).await,
        expired_wins_key: network_site_key(pool, raw.expired_wins_id).await,
        dead_key: network_site_key(pool, raw.dead_id).await,
        matched_cell_id: raw.matched_cell_id,
        cell_only_id: raw.cell_only_id,
    }
}

async fn network_site_key(pool: &PgPool, network_site_id: Uuid) -> String {
    sqlx::query_scalar(
        "SELECT site_key FROM bts_site_members
         WHERE source_key = 'UKE' AND network_site_id = $1",
    )
    .bind(network_site_id)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|error| panic!("derived site key for network site {network_site_id}: {error}"))
}

async fn insert_operator(pool: &PgPool, name: &str) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name) VALUES ($1, lower($1))
         ON CONFLICT (name) DO UPDATE SET normalized_name = EXCLUDED.normalized_name
         RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("operator row")
}

struct UkeSeed {
    label: &'static str,
    permit_number: &'static str,
    operator_id: Option<i32>,
    network_type: &'static str,
    band_min_hz: i64,
    band_max_hz: i64,
    center_hz: i64,
    site_ref: &'static str,
    lon: f64,
    lat: f64,
    location_name: &'static str,
    source_dataset: &'static str,
    status: &'static str,
    source_license: Option<&'static str>,
}

async fn insert_uke(pool: &PgPool, seed: UkeSeed) -> Uuid {
    let business_key = format!("{label:0<64}", label = seed.label);
    let row_hash = format!("{label:0<64}", label = seed.label);
    let valid_from = NaiveDate::from_ymd_opt(2025, 1, 1).expect("valid_from");
    let valid_to = NaiveDate::from_ymd_opt(2027, 12, 31).expect("valid_to");
    let last_seen = NaiveDate::from_ymd_opt(2026, 12, 5).expect("last_seen");
    let retrieved_at = Utc
        .with_ymd_and_hms(2026, 12, 5, 6, 0, 0)
        .single()
        .expect("retrieved_at");

    sqlx::query_scalar(
        "INSERT INTO network_sites
             (business_key, source_type, permit_number, operator_id, network_type,
              band_min_hz, band_max_hz, center_hz, site_ref, location,
              location_name, teryt_code, status, valid_from, valid_to,
              last_seen_snapshot, source_dataset, source_url, source_license,
              retrieved_at, row_hash, site_category)
         VALUES ($1, 'GSM', $2, $3, $4, $5, $6, $7, $8,
                 ST_SetSRID(ST_MakePoint($9, $10), 4326)::geography,
                 $11, '146501', $18::station_status, $12, $13, $14,
                 $15, 'https://api.dane.gov.pl/media/resources/20261205/' || $15,
                 $19, $16, $17, 'BTS')
         RETURNING id",
    )
    .bind(business_key)
    .bind(seed.permit_number)
    .bind(seed.operator_id)
    .bind(seed.network_type)
    .bind(seed.band_min_hz)
    .bind(seed.band_max_hz)
    .bind(seed.center_hz)
    .bind(seed.site_ref)
    .bind(seed.lon)
    .bind(seed.lat)
    .bind(seed.location_name)
    .bind(valid_from)
    .bind(valid_to)
    .bind(last_seen)
    .bind(seed.source_dataset)
    .bind(retrieved_at)
    .bind(row_hash)
    .bind(seed.status)
    .bind(seed.source_license)
    .fetch_one(pool)
    .await
    .expect("network site row")
}

#[allow(clippy::too_many_arguments)]
async fn insert_cell(
    pool: &PgPool,
    external_id: &str,
    radio: &str,
    mnc: i16,
    cid: i64,
    point: Option<(f64, f64)>,
    range_m: Option<i32>,
    samples: Option<i32>,
) -> i64 {
    let fetched_at = Utc
        .with_ymd_and_hms(2026, 12, 5, 2, 30, 0)
        .single()
        .expect("fetched_at");
    let first_seen_at: Option<DateTime<Utc>> = Some(fetched_at - chrono::Duration::days(1));
    let updated_at: Option<DateTime<Utc>> = Some(fetched_at - chrono::Duration::hours(1));

    sqlx::query_scalar(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, mnc, lac, cid, pci_psc,
              location, range_m, samples, first_seen_at, updated_at, fetched_at,
              active, license, attribution, raw)
         VALUES ('OPENCELLID', $1, $2, 260, $3, 100, $4, $5,
                 CASE WHEN $6::float8 IS NULL THEN NULL
                      ELSE ST_SetSRID(ST_MakePoint($6, $7), 4326)::geography
                 END,
                 $8, $9, $10, $11, $12, true, $13, $14,
                 jsonb_build_object('marker', $15))
         RETURNING id",
    )
    .bind(external_id)
    .bind(radio)
    .bind(mnc)
    .bind(cid)
    .bind(cid as i32 % 500)
    .bind(point.map(|(lon, _)| lon))
    .bind(point.map(|(_, lat)| lat))
    .bind(range_m)
    .bind(samples)
    .bind(first_seen_at)
    .bind(updated_at)
    .bind(fetched_at)
    .bind(OPENCELLID_LICENSE)
    .bind(OPENCELLID_ATTRIBUTION)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("cell site row")
}

pub fn offset_point(lon: f64, lat: f64, east_m: f64, north_m: f64) -> (f64, f64) {
    let new_lat = lat + north_m / 111_195.0;
    let new_lon = lon + east_m / (111_320.0 * lat.to_radians().cos());
    (new_lon, new_lat)
}
