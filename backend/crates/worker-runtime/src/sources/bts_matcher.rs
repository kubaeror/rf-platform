//! Derived BTS site matcher (Phase C14b).
//!
//! The matcher is DB-only. It reads the UKE `network_sites` BTS permits, the
//! OpenCelliD `cell_sites` observations, the operator names, and the source
//! gates. It writes only the disposable `bts_sites` / `bts_site_members` /
//! `bts_site_aliases` layer; the raw source tables are never inserted, updated,
//! or deleted here.
//!
//! A cluster's `cell:{id}` key is its current minimum member id, so it can move
//! when cluster membership changes. Before rebuilding, the matcher records the
//! previous `cell:` sites and their member cells; after building, an old key
//! that no longer exists becomes an alias only when every one of its cells now
//! belongs to exactly one new `cell:` site. Aliases are never created for UKE
//! keys, which are stable by design.
//!
//! Matching is deliberately conservative:
//!   * an active admin MNC alias wins over the four verified Polish MNC
//!     constants; every other MNC (including MVNOs) stays `unknown` and never
//!     auto-matches, and an alias can never store `unknown`;
//!   * a UKE group and a cell must share the same non-unknown operator key and
//!     a compatible radio generation;
//!   * `CONFIRMED_DEAD` UKE rows never match an observation;
//!   * the nearest candidate must score at least 60 and beat the runner-up by
//!     at least 15 points, otherwise the cell is `AMBIGUOUS`.
//!
//! The DB alias map is loaded once at the start of a run, inside the rebuild
//! transaction. A missing or empty table falls back to the constants, and an
//! inactive/deleted alias takes effect on the next run. The matcher only reads
//! `bts_operator_mnc_aliases`; it never writes it.
//!
//! The matcher also appends a sanitized change stream to `bts_site_events`:
//! one event per site per run (`BTS_MATCH_CHANGED`, `BTS_CHANGED`,
//! `BTS_NEW`, `BTS_EXPIRED`), diffed against the pre-rebuild snapshot. A
//! direct `site_key` continuation wins over a cluster alias, and extra alias
//! predecessors absorbed by a merge stay silent. The very first successful
//! snapshot is baselined and writes no events. Event rows have no foreign key
//! and survive rebuilds; retention keeps 30 days, but only below the
//! `alert_scan_state` cursor so the watchdog never loses an unconsumed event.
//! The `summary` JSON is sanitized to the old/new comparison fields only; raw
//! source payloads are never copied.
//!
//! Admin match overrides (`bts_match_overrides`) are loaded the same way, once
//! at the start of the run, active rows only (`revoked_at IS NULL`):
//!   * `LEAVE_CELL_ONLY` removes the cell from UKE matching entirely and
//!     ensures it is never marked `AMBIGUOUS`; it may join the same-MNC cell
//!     cluster or stay its own `cell:{id}` OpenCelliD-only site;
//!   * `MATCH` attaches the cell to `target_site_key` only when that key
//!     exists in the current UKE groups and the operator/technology policy is
//!     compatible; otherwise the override is logged and skipped without
//!     crashing the rebuild, and the cell keeps its normal result. A manual
//!     match is stamped `match_method='manual_override'`, `match_state
//!     ='MATCHED'`, with a confidence derived from the cell's distance to the
//!     target against its own range (the `match_confidence` formula with the
//!     samples and exact-radio bonuses) capped at 99; a cell without a usable
//!     point uses the documented fixed value `MANUAL_OVERRIDE_FALLBACK
//!     _CONFIDENCE`. Overrides are idempotent across rebuilds and a target
//!     key that no longer exists is never silently attached to another site.
//!     The matcher only reads `bts_match_overrides`; it never writes it.
//!
//! Candidate generation is one PostGIS query joining the UKE permit points to
//! nearby cell estimates, so the matcher never scores an in-memory cells × UKE
//! product. A UKE site's canonical point is its first published permit point;
//! a cell's point is an OpenCelliD estimate and is labelled `ESTIMATED` at
//! every read site.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, NaiveDate, Utc};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;

pub const SOURCE: &str = "BTS_MATCH";
pub const LICENSE: &str = "CC BY-SA 4.0";
pub const ATTRIBUTION: &str = "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.";

/// A loud runaway guard: the complete Poland export is far below this, so a
/// larger total means a broken import, not a legitimate matcher workload.
pub const CELL_CAP: i64 = 250_000;

/// The largest supported match radius, and the fixed search window for the
/// spatial candidate query. Exposed so the API's ambiguous-candidate listing
/// can pin parity with a test instead of duplicating a drifting constant.
pub const CANDIDATE_RADIUS_M: f64 = 500.0;
/// The default OpenCelliD range is around 1-2 km; a small radius that no
/// observation can support would fabricate false matches.
const DEFAULT_RANGE_M: i32 = 150;
const MIN_RANGE_M: f64 = 100.0;
const MAX_RANGE_M: f64 = 500.0;
const BATCH_SIZE: usize = 1_000;
const MIN_MATCH_CONFIDENCE: i16 = 60;
const MIN_CONFIDENCE_GAP: i16 = 15;
const UNKNOWN_OPERATOR: &str = "unknown";
const UKE_PERMIT_PRECISION: &str = "UKE_PERMIT";
const ESTIMATED_PRECISION: &str = "ESTIMATED";
const UNKNOWN_PRECISION: &str = "UNKNOWN";

/// A site moved when exactly one side has a point, or when both points exist
/// and the great-circle distance is strictly greater than this threshold.
const EVENT_LOCATION_THRESHOLD_M: f64 = 100.0;
/// A confidence change of at least this many points is a visible change.
const EVENT_CONFIDENCE_THRESHOLD: i16 = 5;
/// Event history retention window; pruning additionally requires the event id
/// to be at or below the watchdog's `alert_scan_state` cursor.
const EVENT_RETENTION_DAYS: i64 = 30;

const EVENT_NEW: &str = "BTS_NEW";
const EVENT_CHANGED: &str = "BTS_CHANGED";
const EVENT_MATCH_CHANGED: &str = "BTS_MATCH_CHANGED";
const EVENT_EXPIRED: &str = "BTS_EXPIRED";

/// `match_method` stamped on sites/members attached by an admin override.
const MANUAL_OVERRIDE_METHOD: &str = "manual_override";
/// A `MATCH` override whose distance cannot be computed (the cell has no
/// point) uses this fixed, documented confidence instead of the
/// distance/range formula. Distance-based overrides reuse `match_confidence`
/// and its 99 cap.
const MANUAL_OVERRIDE_FALLBACK_CONFIDENCE: i16 = 90;

/// The only Polish MNCs with a verified operator alias. A new entry requires a
/// verified operator alias first; MVNOs and every other MNC stay `unknown`.
const POLISH_MNCS: [(i16, &str); 4] = [(1, "plus"), (2, "t-mobile"), (3, "orange"), (6, "play")];

/// Active admin overrides: MNC -> verified operator key for MCC 260. The admin
/// API and DB check only allow the four keys from `POLISH_MNCS`.
type OperatorAliases = HashMap<i16, String>;

/// Active admin match overrides: cell id -> the decision the next rebuild
/// applies. Only `revoked_at IS NULL` rows are loaded.
type MatchOverrides = HashMap<i64, CellOverride>;

/// One active match override row.
struct CellOverride {
    action: String,
    target_site_key: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct OverrideRow {
    cell_site_id: i64,
    action: String,
    target_site_key: Option<String>,
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

pub fn match_radius_m(range_m: Option<i32>) -> f64 {
    f64::from(range_m.unwrap_or(DEFAULT_RANGE_M)).clamp(MIN_RANGE_M, MAX_RANGE_M)
}

pub fn operator_key_for_mnc(mnc: Option<i16>) -> &'static str {
    let Some(mnc) = mnc else {
        return UNKNOWN_OPERATOR;
    };
    POLISH_MNCS
        .iter()
        .find(|(candidate, _)| *candidate == mnc)
        .map(|(_, key)| *key)
        .unwrap_or(UNKNOWN_OPERATOR)
}

/// Resolves a cell MNC against the active admin alias map first, then the
/// built-in verified map. A missing alias never widens matching: unknown and
/// null MNCs still resolve to `unknown`.
fn operator_key_for_cell(mnc: Option<i16>, aliases: &OperatorAliases) -> String {
    let Some(mnc) = mnc else {
        return UNKNOWN_OPERATOR.to_string();
    };
    aliases
        .get(&mnc)
        .cloned()
        .unwrap_or_else(|| operator_key_for_mnc(Some(mnc)).to_string())
}

fn is_known_operator_key(key: &str) -> bool {
    POLISH_MNCS.iter().any(|(_, known)| *known == key)
}

pub fn operator_key_for_uke_name(name: Option<&str>) -> &'static str {
    let normalized = normalized_operator_name(name);
    if normalized.contains("plus") || normalized.contains("polkomtel") {
        "plus"
    } else if normalized.contains("t-mobile") || normalized.contains("tmobile") {
        "t-mobile"
    } else if normalized.contains("orange") {
        "orange"
    } else if normalized.contains("play") || normalized.contains("p4") {
        "play"
    } else {
        UNKNOWN_OPERATOR
    }
}

/// `GSM`/`UMTS`/`LTE`/`NR` may cross-match at one mast; `GSM-R`, `CDMA`, and
/// `IOT` are isolated; `UNKNOWN` never matches.
pub fn technologies_compatible(uke: &str, cell: &str) -> bool {
    let uke = uke.trim().to_ascii_uppercase();
    let cell = cell.trim().to_ascii_uppercase();
    if uke.is_empty() || cell.is_empty() || uke == "UNKNOWN" || cell == "UNKNOWN" {
        return false;
    }
    if uke == cell {
        return true;
    }
    const CELLULAR: [&str; 4] = ["GSM", "UMTS", "LTE", "NR"];
    CELLULAR.contains(&uke.as_str()) && CELLULAR.contains(&cell.as_str())
}

/// A stable, URL-path-safe derived key: `uke:` plus the first 16 lowercase hex
/// characters of `SHA-256(operator_identity + "|" + group_identity)`.
pub fn uke_site_key(operator_identity: &str, group_identity: &str) -> String {
    let digest = Sha256::digest(format!("{operator_identity}|{group_identity}").as_bytes());
    format!("uke:{}", hex::encode(&digest[..8]))
}

pub fn cell_site_key(cell_site_id: i64) -> String {
    format!("cell:{cell_site_id}")
}

/// The full key for one UKE group, following the grouping rule: two rows with
/// the same non-null `operator_id` and `site_ref` share an identity; otherwise
/// the identity is the normalized operator name plus the coordinates rounded
/// to five decimals. Identical keys are the only way rows merge.
pub fn uke_group_key(
    operator_id: Option<i32>,
    operator_name: Option<&str>,
    site_ref: Option<&str>,
    lat: f64,
    lon: f64,
) -> String {
    let normalized = normalized_operator_name(operator_name);
    let operator_identity = match operator_id {
        Some(id) => format!("id:{id}"),
        None => format!("name:{normalized}"),
    };
    let group_identity = match (operator_id, site_ref) {
        (Some(_), Some(reference)) => format!("site:{reference}"),
        _ => format!(
            "geo:{normalized}|{}|{}",
            coordinate_key(lat),
            coordinate_key(lon)
        ),
    };
    uke_site_key(&operator_identity, &group_identity)
}

fn normalized_operator_name(name: Option<&str>) -> String {
    name.unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn coordinate_key(value: f64) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    format!("{value:.5}")
}

fn date_to_utc(date: NaiveDate) -> Option<DateTime<Utc>> {
    date.and_hms_opt(0, 0, 0).map(|naive| naive.and_utc())
}

fn match_confidence(
    distance_m: f64,
    radius_m: f64,
    samples: Option<i32>,
    exact_radio: bool,
) -> i16 {
    let mut confidence = 100.0 - (distance_m / radius_m * 50.0);
    if samples.is_some_and(|samples| samples >= 20) {
        confidence += 10.0;
    }
    if exact_radio {
        confidence += 10.0;
    }
    confidence.clamp(0.0, 99.0).round() as i16
}

/// Great-circle distance in metres between two WGS84 points.
pub fn haversine_m(lon_a: f64, lat_a: f64, lon_b: f64, lat_b: f64) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let lat_a = lat_a.to_radians();
    let lat_b = lat_b.to_radians();
    let delta_lat = lat_b - lat_a;
    let delta_lon = (lon_b - lon_a).to_radians();
    let a = (delta_lat / 2.0).sin().powi(2)
        + lat_a.cos() * lat_b.cos() * (delta_lon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().atan2((1.0 - a).sqrt())
}

/// Confidence for an admin `MATCH` override.
///
/// Documented formula: the same distance/range scoring as an automatic match
/// (`match_confidence`, capped at 99) with the samples and exact-radio
/// bonuses, using the haversine distance from the cell estimate to the target
/// group point against the cell's own range. A cell without a usable point
/// uses the fixed `MANUAL_OVERRIDE_FALLBACK_CONFIDENCE`. The override
/// deliberately ignores the distance/radius *gate*: the admin decision stands
/// even for a distant cell, and the low derived confidence documents the weak
/// geometric support.
fn manual_override_confidence(group: &UkeGroup, cell: &CellRow, exact_radio: bool) -> i16 {
    let Some((cell_lon, cell_lat)) = cell.point() else {
        return MANUAL_OVERRIDE_FALLBACK_CONFIDENCE;
    };
    let distance_m = haversine_m(group.lon, group.lat, cell_lon, cell_lat);
    match_confidence(
        distance_m,
        match_radius_m(cell.range_m),
        cell.samples,
        exact_radio,
    )
}

// ---------------------------------------------------------------------------
// Loaded rows
// ---------------------------------------------------------------------------

#[derive(Debug, sqlx::FromRow)]
struct UkeRow {
    id: Uuid,
    operator_id: Option<i32>,
    operator_name: Option<String>,
    // The full authoritative source shape is loaded even where matching does
    // not consume a field; readers derive licences/provenance from the member
    // raw row, never from `bts_sites`.
    #[allow(dead_code)]
    source_type: String,
    site_ref: Option<String>,
    #[allow(dead_code)]
    permit_number: Option<String>,
    network_type: String,
    #[allow(dead_code)]
    band_min_hz: Option<i64>,
    #[allow(dead_code)]
    band_max_hz: Option<i64>,
    status: String,
    valid_from: Option<NaiveDate>,
    #[allow(dead_code)]
    valid_to: Option<NaiveDate>,
    last_seen_snapshot: Option<NaiveDate>,
    retrieved_at: Option<DateTime<Utc>>,
    #[allow(dead_code)]
    source_license: Option<String>,
    #[allow(dead_code)]
    source_dataset: Option<String>,
    #[allow(dead_code)]
    source_url: Option<String>,
    #[allow(dead_code)]
    location_name: Option<String>,
    #[allow(dead_code)]
    teryt_code: Option<String>,
    lon: f64,
    lat: f64,
}

struct UkeGroup {
    site_key: String,
    operator_key: String,
    lon: f64,
    lat: f64,
    rows: Vec<UkeRow>,
    live_techs: BTreeSet<String>,
    first_seen_at: Option<DateTime<Utc>>,
    last_seen_at: Option<DateTime<Utc>>,
    /// `(cell index, match confidence)` for cells that matched this group.
    matched: Vec<(usize, i16)>,
}

#[derive(Debug, sqlx::FromRow)]
struct CellRow {
    id: i64,
    radio: String,
    mnc: Option<i16>,
    range_m: Option<i32>,
    samples: Option<i32>,
    first_seen_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    fetched_at: DateTime<Utc>,
    lon: Option<f64>,
    lat: Option<f64>,
}

impl CellRow {
    fn point(&self) -> Option<(f64, f64)> {
        match (self.lon, self.lat) {
            (Some(lon), Some(lat)) => Some((lon, lat)),
            _ => None,
        }
    }

    fn last_seen_at(&self) -> DateTime<Utc> {
        self.updated_at.unwrap_or(self.fetched_at)
    }
}

#[derive(Debug, sqlx::FromRow)]
struct CandidateRow {
    network_site_id: Uuid,
    cell_site_id: i64,
    distance_m: f64,
}

#[derive(Debug, sqlx::FromRow)]
struct ClusterRow {
    mnc_key: i16,
    anchor_id: i64,
    cell_ids: Vec<i64>,
    first_seen_at: Option<DateTime<Utc>>,
    last_seen_at: DateTime<Utc>,
    lat: f64,
    lon: f64,
}

// ---------------------------------------------------------------------------
// Derived rows
// ---------------------------------------------------------------------------

struct DerivedSite {
    site_key: String,
    operator_key: String,
    location: Option<(f64, f64)>,
    location_precision: &'static str,
    match_state: &'static str,
    confidence: i16,
    match_method: &'static str,
    first_seen_at: Option<DateTime<Utc>>,
    last_seen_at: Option<DateTime<Utc>>,
}

struct DerivedMember {
    site_key: String,
    source_key: &'static str,
    network_site_id: Option<Uuid>,
    cell_site_id: Option<i64>,
    confidence: i16,
    match_method: &'static str,
}

/// One `cell:{id}` site and its member cells from the previous derived
/// snapshot, captured before the rebuild deletes it.
#[derive(Debug, sqlx::FromRow)]
struct PreviousCellSite {
    site_key: String,
    cell_ids: Vec<i64>,
}

#[derive(Debug, PartialEq, Eq)]
struct DerivedAlias {
    alias_key: String,
    site_key: String,
}

/// One site from the previous derived snapshot, captured before the rebuild
/// deletes it. `member_count` counts every `bts_site_members` row for the key.
#[derive(Debug, sqlx::FromRow)]
struct PreviousSite {
    site_key: String,
    operator_key: String,
    match_state: String,
    confidence: i16,
    match_method: Option<String>,
    lon: Option<f64>,
    lat: Option<f64>,
    member_count: i64,
}

/// One pending `bts_site_events` row. The summary carries only the sanitized
/// old/new comparison fields; raw payloads, source URLs, and tokens never
/// enter this struct.
struct PendingEvent {
    event_type: &'static str,
    site_key: String,
    operator_key: String,
    match_state: String,
    confidence: i16,
    /// `(longitude, latitude)`, or `None` for a site without a point.
    location: Option<(f64, f64)>,
    match_method: Option<String>,
    summary: serde_json::Value,
}

// ---------------------------------------------------------------------------
// Run
// ---------------------------------------------------------------------------

/// Rebuilds the derived BTS layer from the raw UKE and OpenCelliD rows. A
/// disabled/unapproved `BTS_MATCH` source is a clean no-op (`Ok(None)`) that
/// leaves the previous derived snapshot untouched. Any other failure rolls the
/// rebuild transaction back and records the failure on `source_freshness`.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let now = Utc::now();
    match run_inner(pool, policy, now).await {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            if let Err(freshness_error) = record_failure(pool, &error).await {
                tracing::error!(
                    %freshness_error,
                    "BTS matcher source freshness failure write failed"
                );
            }
            Err(error)
        }
    }
}

async fn run_inner(
    pool: &PgPool,
    policy: &SourcePolicy,
    now: DateTime<Utc>,
) -> Result<Option<RunStats>> {
    if !policy.enabled || policy.license_status != "approved" {
        return Ok(None);
    }

    let mut tx = pool.begin().await?;

    let bts_gate: Option<(bool, String)> =
        sqlx::query_as("SELECT enabled, license_status FROM source_catalog WHERE key = $1")
            .bind(SOURCE)
            .fetch_optional(&mut *tx)
            .await?;
    match bts_gate {
        Some((true, ref status)) if status == "approved" => {}
        _ => {
            tx.rollback().await?;
            return Ok(None);
        }
    }

    let opencellid_enabled: bool = sqlx::query_scalar(
        "SELECT enabled AND license_status = 'approved'
         FROM source_catalog WHERE key = 'OPENCELLID'",
    )
    .fetch_optional(&mut *tx)
    .await?
    .unwrap_or(false);

    let operator_aliases = load_operator_aliases(&mut tx).await?;
    let match_overrides = load_match_overrides(&mut tx).await?;

    // Read the pre-run freshness marker before this run updates it: it is what
    // distinguishes the one-time initial baseline from a permanently empty
    // source, so a later first site still emits `BTS_NEW`.
    let bts_match_last_success_at: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_success_at FROM source_freshness WHERE source_key = $1")
            .bind(SOURCE)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();

    // An older schema 43 database has no event table; the rebuild must still
    // succeed there, so the whole event path is skipped (including the previous
    // snapshot load) instead of aborting the transaction.
    let events_table_exists = bts_site_events_table_exists(&mut tx).await?;
    if !events_table_exists {
        tracing::warn!("bts_site_events is missing; skipping the BTS site event history");
    }
    let previous_sites = if events_table_exists {
        load_previous_sites(&mut tx).await?
    } else {
        Vec::new()
    };

    // A full rebuild: the derived rows are disposable and every run rewrites
    // them. The deletes stay inside the transaction so a later failure leaves
    // the previous snapshot intact. Previous `cell:` sites are captured first,
    // because the rebuild is the only place that still knows which cells used
    // to share a cluster key.
    let previous_cell_sites = load_previous_cell_sites(&mut tx).await?;
    sqlx::query("DELETE FROM bts_site_members")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM bts_sites")
        .execute(&mut *tx)
        .await?;

    let uke_rows: Vec<UkeRow> = sqlx::query_as(
        "SELECT n.id, n.operator_id, o.name AS operator_name,
                n.source_type, n.site_ref, n.permit_number, n.network_type,
                n.band_min_hz, n.band_max_hz, n.status::text AS status,
                n.valid_from, n.valid_to, n.last_seen_snapshot, n.retrieved_at,
                n.source_license, n.source_dataset, n.source_url, n.location_name,
                n.teryt_code,
                ST_X(n.location::geometry) AS lon,
                ST_Y(n.location::geometry) AS lat
           FROM network_sites n
           LEFT JOIN operators o ON o.id = n.operator_id
          WHERE n.site_category = 'BTS' AND n.location IS NOT NULL
          ORDER BY n.id",
    )
    .fetch_all(&mut *tx)
    .await
    .context("failed to load UKE BTS network sites")?;

    let cells: Vec<CellRow> = if opencellid_enabled {
        let cell_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM cell_sites
              WHERE source_key = 'OPENCELLID' AND active",
        )
        .fetch_one(&mut *tx)
        .await?;
        if cell_count > CELL_CAP {
            bail!(
                "OpenCelliD has {cell_count} active cells, above the {CELL_CAP}-cell matcher cap; \
                 refusing to run"
            );
        }

        sqlx::query_as(
            "SELECT id, radio, mnc, range_m, samples, first_seen_at, updated_at,
                    fetched_at,
                    ST_X(location::geometry) AS lon,
                    ST_Y(location::geometry) AS lat
               FROM cell_sites
              WHERE source_key = 'OPENCELLID' AND active
              ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await
        .context("failed to load active OpenCelliD cell sites")?
    } else {
        Vec::new()
    };

    let mut groups = build_groups(uke_rows);
    let network_site_index = network_site_group_index(&groups);
    let outcome = score_candidates(
        &mut tx,
        &mut groups,
        &cells,
        &network_site_index,
        &operator_aliases,
        &match_overrides,
    )
    .await?;
    let (sites, members) =
        build_derived(&mut tx, &groups, &cells, &outcome, &operator_aliases).await?;

    insert_sites(&mut tx, &sites, now).await?;
    insert_members(&mut tx, &members).await?;

    let aliases = derive_cluster_aliases(&previous_cell_sites, &sites, &members);
    insert_aliases(&mut tx, &aliases).await?;

    let mut event_count = 0usize;
    let mut pruned_events = 0u64;
    if events_table_exists {
        // The first snapshot of a fresh derived layer is a baseline: writing
        // one `BTS_NEW` per site would flood the watchdog. The freshness marker
        // makes this one-time: an empty layer before the very first success is
        // still later able to emit events for its first real rows.
        let has_events: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM bts_site_events)")
            .fetch_one(&mut *tx)
            .await?;
        let baseline =
            previous_sites.is_empty() && !has_events && bts_match_last_success_at.is_none();
        if baseline {
            tracing::info!("initial BTS snapshot baselined; no events");
        } else {
            let events = diff_events(&previous_sites, &sites, &members, &aliases);
            insert_events(&mut tx, &events).await?;
            pruned_events = prune_events(&mut tx, now).await?;
            event_count = events.len();
        }
    }

    sqlx::query(
        "INSERT INTO source_freshness
             (source_key, last_success_at, last_attempt_at, last_error, stale,
              data_freshness, stale_after_secs, updated_at)
         VALUES ($1, now(), now(), NULL, false, 'HOURLY', 7200, now())
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = now(),
             last_attempt_at = now(),
             last_error = NULL,
             stale = false,
             data_freshness = 'HOURLY',
             stale_after_secs = 7200,
             updated_at = now()",
    )
    .bind(SOURCE)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let stats = RunStats {
        seen: i64::try_from(groups.len() + cells.len()).unwrap_or(i64::MAX),
        changed: i64::try_from(sites.len() + members.len()).unwrap_or(i64::MAX),
        skipped: false,
    };
    tracing::info!(
        uke_groups = groups.len(),
        cells = cells.len(),
        sites = sites.len(),
        members = members.len(),
        aliases = aliases.len(),
        events = event_count,
        pruned = pruned_events,
        "derived BTS sites rebuilt"
    );
    Ok(Some(stats))
}

/// Loads the active admin MNC aliases once at the start of a run.
///
/// Only MCC 260 is relevant to the Polish OpenCelliD input. A missing table
/// (an older database that has not applied migration 0042) and an empty table
/// both fall back to the built-in map; `to_regclass` avoids aborting the
/// rebuild transaction with an undefined-table error. Unsupported keys are
/// ignored defensively so a malformed row can never turn into a match.
async fn load_operator_aliases(
    tx: &mut sqlx::Transaction<'_, Postgres>,
) -> Result<OperatorAliases> {
    let table_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('public.bts_operator_mnc_aliases') IS NOT NULL")
            .fetch_one(&mut **tx)
            .await
            .context("failed to check the BTS operator alias table")?;
    if !table_exists {
        tracing::warn!("bts_operator_mnc_aliases is missing; using the built-in operator MNC map");
        return Ok(HashMap::new());
    }

    let rows: Vec<(i16, String)> = sqlx::query_as(
        "SELECT mnc, operator_key
           FROM bts_operator_mnc_aliases
          WHERE mcc = 260 AND is_active
          ORDER BY mnc",
    )
    .fetch_all(&mut **tx)
    .await
    .context("failed to load active BTS operator aliases")?;

    let mut aliases = HashMap::with_capacity(rows.len());
    for (mnc, operator_key) in rows {
        if is_known_operator_key(&operator_key) {
            aliases.insert(mnc, operator_key);
        } else {
            tracing::warn!(
                mnc,
                %operator_key,
                "ignoring BTS operator alias with an unsupported operator key"
            );
        }
    }

    Ok(aliases)
}

/// Loads the active admin match overrides once at the start of a run.
///
/// Only `revoked_at IS NULL` rows apply. A missing table (an older database
/// that has not applied migration 0043) is a clean no-op via `to_regclass`, so
/// an override-free database behaves exactly like a pre-D01 one. The DB CHECKs
/// already constrain `action`; the loader stores the row shape verbatim and
/// the scoring step ignores anything unexpected.
async fn load_match_overrides(tx: &mut sqlx::Transaction<'_, Postgres>) -> Result<MatchOverrides> {
    let table_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('public.bts_match_overrides') IS NOT NULL")
            .fetch_one(&mut **tx)
            .await
            .context("failed to check the BTS match override table")?;
    if !table_exists {
        tracing::warn!("bts_match_overrides is missing; ignoring admin match overrides");
        return Ok(HashMap::new());
    }

    let rows: Vec<OverrideRow> = sqlx::query_as(
        "SELECT cell_site_id, action, target_site_key
           FROM bts_match_overrides
          WHERE revoked_at IS NULL
          ORDER BY id",
    )
    .fetch_all(&mut **tx)
    .await
    .context("failed to load active BTS match overrides")?;

    let mut overrides = HashMap::with_capacity(rows.len());
    for row in rows {
        overrides.insert(
            row.cell_site_id,
            CellOverride {
                action: row.action,
                target_site_key: row.target_site_key,
            },
        );
    }
    Ok(overrides)
}

/// Records a rebuild failure on `source_freshness`. Failures update
/// `last_attempt_at` and `last_error` but never flip `stale`; the freshness
/// watchdog and the UI decide staleness from `last_success_at` (and
/// `stale_after_secs`), which only a successful run advances.
async fn record_failure(pool: &PgPool, error: &anyhow::Error) -> Result<()> {
    let message: String = error.to_string().chars().take(2_000).collect();
    sqlx::query(
        "INSERT INTO source_freshness (source_key, last_attempt_at, last_error)
         SELECT key, now(), $2 FROM source_catalog WHERE key = $1
         ON CONFLICT (source_key) DO UPDATE SET
             last_attempt_at = now(),
             last_error = EXCLUDED.last_error",
    )
    .bind(SOURCE)
    .bind(message)
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Grouping and scoring
// ---------------------------------------------------------------------------

fn build_groups(rows: Vec<UkeRow>) -> Vec<UkeGroup> {
    let mut groups: BTreeMap<String, UkeGroup> = BTreeMap::new();
    for row in rows {
        let site_key = uke_group_key(
            row.operator_id,
            row.operator_name.as_deref(),
            row.site_ref.as_deref(),
            row.lat,
            row.lon,
        );
        let operator_key = operator_key_for_uke_name(row.operator_name.as_deref());
        let group = groups.entry(site_key.clone()).or_insert_with(|| UkeGroup {
            site_key,
            operator_key: operator_key.to_string(),
            lon: row.lon,
            lat: row.lat,
            rows: Vec::new(),
            live_techs: BTreeSet::new(),
            first_seen_at: None,
            last_seen_at: None,
            matched: Vec::new(),
        });

        if matches!(row.status.as_str(), "ACTIVE" | "EXPIRED") {
            group
                .live_techs
                .insert(row.network_type.trim().to_ascii_uppercase());
        }
        if let Some(first) = row.valid_from.and_then(date_to_utc) {
            group.first_seen_at = Some(
                group
                    .first_seen_at
                    .map_or(first, |current| current.min(first)),
            );
        }
        let seen = row
            .last_seen_snapshot
            .and_then(date_to_utc)
            .or(row.retrieved_at);
        if let Some(seen) = seen {
            group.last_seen_at = Some(group.last_seen_at.map_or(seen, |current| current.max(seen)));
        }
        group.rows.push(row);
    }
    groups.into_values().collect()
}

struct ScoreOutcome {
    matched_confidence: Vec<Option<i16>>,
    ambiguous: Vec<bool>,
    /// Cell indices attached by an admin `MATCH` override, stamped
    /// `manual_override` instead of `operator_tech_distance`.
    manual_matches: BTreeSet<usize>,
}

/// Generates candidate pairs in one PostGIS query and scores only those pairs.
/// The query joins the raw UKE permit points to nearby cell estimates through
/// the existing GiST indexes and needs no temporary table (the matcher role
/// has no TEMP privilege). Cells whose MNC is neither a verified Polish MNC nor
/// covered by an active admin alias are filtered out before scoring.
async fn score_candidates(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    groups: &mut [UkeGroup],
    cells: &[CellRow],
    network_site_groups: &HashMap<Uuid, usize>,
    operator_aliases: &OperatorAliases,
    overrides: &MatchOverrides,
) -> Result<ScoreOutcome> {
    let mut outcome = ScoreOutcome {
        matched_confidence: vec![None; cells.len()],
        ambiguous: vec![false; cells.len()],
        manual_matches: BTreeSet::new(),
    };
    if groups.is_empty() || cells.is_empty() {
        return Ok(outcome);
    }

    // Active admin overrides are applied before the automatic candidate
    // scoring. A successful MATCH fills the cell's confidence slot and the
    // group's member list; a LEAVE_CELL_ONLY cell simply never joins the
    // automatic scoring below. A MATCH whose target is missing or violates
    // the operator/technology policy is logged and left to the normal result.
    let group_by_key: HashMap<String, usize> = groups
        .iter()
        .enumerate()
        .map(|(index, group)| (group.site_key.clone(), index))
        .collect();
    for (cell_idx, cell) in cells.iter().enumerate() {
        let Some(override_row) = overrides.get(&cell.id) else {
            continue;
        };
        match override_row.action.as_str() {
            "LEAVE_CELL_ONLY" => {
                // Never joins UKE matching and never becomes AMBIGUOUS; it
                // may cluster with same-MNC cells or stay its own cell site.
                continue;
            }
            "MATCH" => {
                let Some(target_site_key) = override_row.target_site_key.as_deref() else {
                    tracing::warn!(
                        cell_site_id = cell.id,
                        "ignoring a MATCH override without a target site key"
                    );
                    continue;
                };
                let Some(&group_idx) = group_by_key.get(target_site_key) else {
                    tracing::warn!(
                        cell_site_id = cell.id,
                        %target_site_key,
                        "ignoring a MATCH override whose target is not a current UKE group"
                    );
                    continue;
                };
                let group = &groups[group_idx];
                let cell_operator = operator_key_for_cell(cell.mnc, operator_aliases);
                let cell_radio = cell.radio.trim().to_ascii_uppercase();
                let compatible = cell_operator != UNKNOWN_OPERATOR
                    && group.operator_key == cell_operator
                    && group
                        .live_techs
                        .iter()
                        .any(|tech| technologies_compatible(tech, &cell_radio));
                if !compatible {
                    tracing::warn!(
                        cell_site_id = cell.id,
                        %target_site_key,
                        %cell_operator,
                        group_operator = %group.operator_key,
                        "ignoring a MATCH override with an incompatible operator/technology policy"
                    );
                    continue;
                }
                let exact_radio = group.live_techs.contains(&cell_radio);
                let confidence = manual_override_confidence(group, cell, exact_radio);
                outcome.matched_confidence[cell_idx] = Some(confidence);
                groups[group_idx].matched.push((cell_idx, confidence));
                outcome.manual_matches.insert(cell_idx);
            }
            other => {
                tracing::warn!(
                    cell_site_id = cell.id,
                    %other,
                    "ignoring a match override with an unknown action"
                );
            }
        }
    }

    // The built-in MNCs stay candidates even when an active alias remaps one of
    // them to another operator, and every aliased MNC joins the SQL filter.
    let mut known_mnc_set: BTreeSet<i16> = POLISH_MNCS.iter().map(|(mnc, _)| *mnc).collect();
    known_mnc_set.extend(operator_aliases.keys().copied());
    let known_mncs: Vec<i16> = known_mnc_set.into_iter().collect();
    let candidates: Vec<CandidateRow> = sqlx::query_as(
        "SELECT n.id AS network_site_id, c.id AS cell_site_id,
                ST_Distance(n.location, c.location) AS distance_m
           FROM network_sites n
           JOIN cell_sites c
             ON c.source_key = 'OPENCELLID'
            AND c.active
            AND c.location IS NOT NULL
            AND c.mnc = ANY($1)
            AND ST_DWithin(n.location, c.location, $2)
          WHERE n.site_category = 'BTS' AND n.location IS NOT NULL
          ORDER BY n.id, c.id",
    )
    .bind(known_mncs.as_slice())
    .bind(CANDIDATE_RADIUS_M)
    .fetch_all(&mut **tx)
    .await
    .context("failed to generate BTS candidate pairs")?;

    let cell_index: HashMap<i64, usize> = cells
        .iter()
        .enumerate()
        .map(|(index, cell)| (cell.id, index))
        .collect();

    // Several UKE rows (bands) of one site can produce the same group/cell
    // pair. Keep the closest member point so a single site is scored once.
    let mut pair_distances: HashMap<(usize, usize), f64> = HashMap::new();
    for candidate in candidates {
        let Some(&cell_idx) = cell_index.get(&candidate.cell_site_id) else {
            continue;
        };
        let Some(&group_idx) = network_site_groups.get(&candidate.network_site_id) else {
            continue;
        };
        pair_distances
            .entry((cell_idx, group_idx))
            .and_modify(|distance| *distance = distance.min(candidate.distance_m))
            .or_insert(candidate.distance_m);
    }

    let mut pairs: Vec<(usize, usize, f64)> = pair_distances
        .into_iter()
        .map(|((cell_idx, group_idx), distance)| (cell_idx, group_idx, distance))
        .collect();
    pairs.sort_by_key(|(cell_idx, group_idx, _)| (*cell_idx, *group_idx));

    let mut by_cell: HashMap<usize, Vec<(i16, f64, usize)>> = HashMap::new();
    for (cell_idx, group_idx, distance_m) in pairs {
        let cell = &cells[cell_idx];
        if let Some(override_row) = overrides.get(&cell.id) {
            // A LEAVE_CELL_ONLY cell never joins UKE matching, and a MATCH
            // override that already attached must not be scored twice. A
            // skipped MATCH (missing/incompatible target) falls through to
            // the automatic scoring, which is the "leave the normal result"
            // path.
            if override_row.action == "LEAVE_CELL_ONLY"
                || outcome.matched_confidence[cell_idx].is_some()
            {
                continue;
            }
        }
        let cell_operator = operator_key_for_cell(cell.mnc, operator_aliases);
        if cell_operator == UNKNOWN_OPERATOR {
            continue;
        }
        let group = &groups[group_idx];
        if group.operator_key != cell_operator {
            continue;
        }
        let cell_radio = cell.radio.trim().to_ascii_uppercase();
        let exact_radio = group.live_techs.contains(&cell_radio);
        let compatible = group
            .live_techs
            .iter()
            .any(|tech| technologies_compatible(tech, &cell_radio));
        if !compatible {
            continue;
        }
        let radius = match_radius_m(cell.range_m);
        if distance_m > radius {
            continue;
        }
        let confidence = match_confidence(distance_m, radius, cell.samples, exact_radio);
        by_cell
            .entry(cell_idx)
            .or_default()
            .push((confidence, distance_m, group_idx));
    }

    for (cell_idx, mut candidates) in by_cell {
        candidates.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.total_cmp(&right.1))
                .then_with(|| groups[left.2].site_key.cmp(&groups[right.2].site_key))
        });
        let best = candidates[0];
        let clear_winner = candidates.len() == 1 || best.0 - candidates[1].0 >= MIN_CONFIDENCE_GAP;
        if best.0 >= MIN_MATCH_CONFIDENCE && clear_winner {
            outcome.matched_confidence[cell_idx] = Some(best.0);
            groups[best.2].matched.push((cell_idx, best.0));
        } else {
            // The cell is never attached to a UKE site; `build_derived` turns
            // it into its own AMBIGUOUS `cell:{id}` site.
            outcome.ambiguous[cell_idx] = true;
        }
    }

    Ok(outcome)
}

fn network_site_group_index(groups: &[UkeGroup]) -> HashMap<Uuid, usize> {
    let mut index = HashMap::new();
    for (group_index, group) in groups.iter().enumerate() {
        for row in &group.rows {
            index.insert(row.id, group_index);
        }
    }
    index
}

// ---------------------------------------------------------------------------
// Derived row construction
// ---------------------------------------------------------------------------

async fn build_derived(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    groups: &[UkeGroup],
    cells: &[CellRow],
    outcome: &ScoreOutcome,
    operator_aliases: &OperatorAliases,
) -> Result<(Vec<DerivedSite>, Vec<DerivedMember>)> {
    let mut sites: Vec<DerivedSite> = Vec::new();
    let mut members: Vec<DerivedMember> = Vec::new();

    for group in groups {
        let matched = !group.matched.is_empty();
        let confidence = if matched {
            group
                .matched
                .iter()
                .map(|(_, confidence)| *confidence)
                .min()
                .unwrap_or(100)
        } else {
            100
        };
        let all_matched_are_manual = matched
            && group
                .matched
                .iter()
                .all(|(cell_idx, _)| outcome.manual_matches.contains(cell_idx));
        let match_method = if all_matched_are_manual {
            MANUAL_OVERRIDE_METHOD
        } else if matched {
            "operator_tech_distance"
        } else {
            "uke_only"
        };
        sites.push(DerivedSite {
            site_key: group.site_key.clone(),
            operator_key: group.operator_key.clone(),
            location: Some((group.lon, group.lat)),
            location_precision: UKE_PERMIT_PRECISION,
            match_state: if matched { "MATCHED" } else { "UKE_ONLY" },
            confidence,
            match_method,
            first_seen_at: group.first_seen_at,
            last_seen_at: group.last_seen_at,
        });
        for row in &group.rows {
            members.push(DerivedMember {
                site_key: group.site_key.clone(),
                source_key: "UKE",
                network_site_id: Some(row.id),
                cell_site_id: None,
                // The permit identity itself is certain; the match confidence
                // lives on the matched cell member and the site row.
                confidence: 100,
                match_method,
            });
        }
        for (cell_idx, confidence) in &group.matched {
            let member_method = if outcome.manual_matches.contains(cell_idx) {
                MANUAL_OVERRIDE_METHOD
            } else {
                "operator_tech_distance"
            };
            members.push(DerivedMember {
                site_key: group.site_key.clone(),
                source_key: "OPENCELLID",
                network_site_id: None,
                cell_site_id: Some(cells[*cell_idx].id),
                confidence: *confidence,
                match_method: member_method,
            });
        }
    }

    for (index, cell) in cells.iter().enumerate() {
        if !outcome.ambiguous[index] {
            continue;
        }
        let site_key = cell_site_key(cell.id);
        sites.push(DerivedSite {
            site_key: site_key.clone(),
            operator_key: operator_key_for_cell(cell.mnc, operator_aliases),
            location: cell.point(),
            location_precision: ESTIMATED_PRECISION,
            match_state: "AMBIGUOUS",
            confidence: 0,
            match_method: "multiple_candidates",
            first_seen_at: cell.first_seen_at,
            last_seen_at: Some(cell.last_seen_at()),
        });
        members.push(DerivedMember {
            site_key,
            source_key: "OPENCELLID",
            network_site_id: None,
            cell_site_id: Some(cell.id),
            confidence: 0,
            match_method: "multiple_candidates",
        });
    }

    let clusterable: Vec<i64> = cells
        .iter()
        .enumerate()
        .filter(|(index, cell)| {
            outcome.matched_confidence[*index].is_none()
                && !outcome.ambiguous[*index]
                && cell.point().is_some()
        })
        .map(|(_, cell)| cell.id)
        .collect();

    if !clusterable.is_empty() {
        // Clustering happens in a metric CRS (UTM 34N, EPSG:32634) so `eps`
        // is a real distance in metres. EPSG:3857 units shrink with latitude
        // (~0.61 m per unit at Poland's ~52° N), which silently shrank the
        // intended 150 m radius to ~92 m. UTM 34N covers Poland with metre
        // accuracy and needs no datum grid for WGS84 round-trips. The cluster
        // centroid is transformed back to 4326 before it is stored.
        let clusters: Vec<ClusterRow> = sqlx::query_as(
            "WITH candidates AS (
                 SELECT c.id, c.mcc, COALESCE(c.mnc, -1::smallint) AS mnc_key,
                        c.first_seen_at, c.updated_at, c.fetched_at, c.location,
                        ST_ClusterDBSCAN(
                            ST_Transform(c.location::geometry, 32634), 150, 1
                        ) OVER (
                            PARTITION BY c.mcc, COALESCE(c.mnc, -1::smallint)
                        ) AS cluster
                   FROM cell_sites c
                  WHERE c.source_key = 'OPENCELLID'
                    AND c.active
                    AND c.location IS NOT NULL
                    AND c.id = ANY($1)
             )
             SELECT mnc_key,
                    min(id) AS anchor_id,
                    array_agg(id ORDER BY id) AS cell_ids,
                    min(first_seen_at) AS first_seen_at,
                    max(coalesce(updated_at, fetched_at)) AS last_seen_at,
                    ST_Y(ST_Transform(
                        ST_Centroid(ST_Collect(ST_Transform(location::geometry, 32634))),
                        4326
                    )) AS lat,
                    ST_X(ST_Transform(
                        ST_Centroid(ST_Collect(ST_Transform(location::geometry, 32634))),
                        4326
                    )) AS lon
               FROM candidates
              GROUP BY mcc, mnc_key, cluster
              ORDER BY min(id)",
        )
        .bind(clusterable.as_slice())
        .fetch_all(&mut **tx)
        .await
        .context("failed to cluster unmatched OpenCelliD cells")?;

        for cluster in clusters {
            let site_key = cell_site_key(cluster.anchor_id);
            let mnc = (cluster.mnc_key >= 0).then_some(cluster.mnc_key);
            sites.push(DerivedSite {
                site_key: site_key.clone(),
                operator_key: operator_key_for_cell(mnc, operator_aliases),
                location: Some((cluster.lon, cluster.lat)),
                location_precision: ESTIMATED_PRECISION,
                match_state: "OPENCELLID_ONLY",
                confidence: 0,
                match_method: "cell_cluster",
                first_seen_at: cluster.first_seen_at,
                last_seen_at: Some(cluster.last_seen_at),
            });
            for cell_id in cluster.cell_ids {
                members.push(DerivedMember {
                    site_key: site_key.clone(),
                    source_key: "OPENCELLID",
                    network_site_id: None,
                    cell_site_id: Some(cell_id),
                    confidence: 0,
                    match_method: "cell_cluster",
                });
            }
        }
    }

    for (index, cell) in cells.iter().enumerate() {
        if outcome.matched_confidence[index].is_some()
            || outcome.ambiguous[index]
            || cell.point().is_some()
        {
            continue;
        }
        let site_key = cell_site_key(cell.id);
        sites.push(DerivedSite {
            site_key: site_key.clone(),
            operator_key: operator_key_for_cell(cell.mnc, operator_aliases),
            location: None,
            location_precision: UNKNOWN_PRECISION,
            match_state: "OPENCELLID_ONLY",
            confidence: 0,
            match_method: "cell_cluster",
            first_seen_at: cell.first_seen_at,
            last_seen_at: Some(cell.last_seen_at()),
        });
        members.push(DerivedMember {
            site_key,
            source_key: "OPENCELLID",
            network_site_id: None,
            cell_site_id: Some(cell.id),
            confidence: 0,
            match_method: "cell_cluster",
        });
    }

    sites.sort_by(|left, right| left.site_key.cmp(&right.site_key));
    members.sort_by(|left, right| {
        left.site_key
            .cmp(&right.site_key)
            .then_with(|| left.source_key.cmp(right.source_key))
            .then_with(|| left.cell_site_id.cmp(&right.cell_site_id))
            .then_with(|| left.network_site_id.cmp(&right.network_site_id))
    });

    Ok((sites, members))
}

// ---------------------------------------------------------------------------
// Batch inserts
// ---------------------------------------------------------------------------

async fn insert_sites(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    sites: &[DerivedSite],
    refreshed_at: DateTime<Utc>,
) -> Result<()> {
    for chunk in sites.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO bts_sites
                 (site_key, operator_key, location, location_precision, match_state,
                  confidence, match_method, refreshed_at, first_seen_at, last_seen_at) ",
        );
        query.push_values(chunk.iter(), |mut row, site| {
            row.push_bind(&site.site_key).push_bind(&site.operator_key);
            match site.location {
                Some((lon, lat)) => {
                    row.push("ST_SetSRID(ST_MakePoint(")
                        .push_bind_unseparated(lon)
                        .push_unseparated(", ")
                        .push_bind_unseparated(lat)
                        .push_unseparated("), 4326)::geography");
                }
                None => {
                    row.push("NULL::geography");
                }
            }
            row.push_bind(site.location_precision)
                .push_bind(site.match_state)
                .push_bind(site.confidence)
                .push_bind(site.match_method)
                .push_bind(refreshed_at)
                .push_bind(site.first_seen_at)
                .push_bind(site.last_seen_at);
        });
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

async fn insert_members(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    members: &[DerivedMember],
) -> Result<()> {
    for chunk in members.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO bts_site_members
                 (site_key, source_key, network_site_id, cell_site_id, confidence,
                  match_method) ",
        );
        query.push_values(chunk.iter(), |mut row, member| {
            row.push_bind(&member.site_key)
                .push_bind(member.source_key)
                .push_bind(member.network_site_id)
                .push_bind(member.cell_site_id)
                .push_bind(member.confidence)
                .push_bind(member.match_method);
        });
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Stable cluster aliases
// ---------------------------------------------------------------------------

async fn load_previous_cell_sites(
    tx: &mut sqlx::Transaction<'_, Postgres>,
) -> Result<Vec<PreviousCellSite>> {
    sqlx::query_as(
        "SELECT s.site_key,
                array_agg(m.cell_site_id ORDER BY m.cell_site_id) AS cell_ids
           FROM bts_sites s
           JOIN bts_site_members m
             ON m.site_key = s.site_key
            AND m.source_key = 'OPENCELLID'
          WHERE s.site_key LIKE 'cell:%'
          GROUP BY s.site_key
          ORDER BY s.site_key",
    )
    .fetch_all(&mut **tx)
    .await
    .context("failed to load previous derived cell sites")
}

/// An old `cell:` key becomes an alias only when it no longer exists and every
/// one of its member cells now belongs to exactly one new `cell:` site. Missing
/// members and split memberships deliberately produce no alias: the old URL
/// cannot be represented by a single new cluster. UKE keys never qualify.
fn derive_cluster_aliases(
    previous: &[PreviousCellSite],
    sites: &[DerivedSite],
    members: &[DerivedMember],
) -> Vec<DerivedAlias> {
    let current_site_keys: BTreeSet<&str> =
        sites.iter().map(|site| site.site_key.as_str()).collect();
    let cell_to_site: HashMap<i64, &str> = members
        .iter()
        .filter(|member| member.source_key == "OPENCELLID")
        .filter_map(|member| {
            member
                .cell_site_id
                .map(|cell_site_id| (cell_site_id, member.site_key.as_str()))
        })
        .collect();

    let mut aliases = Vec::new();
    for old in previous {
        if !old.site_key.starts_with("cell:") || current_site_keys.contains(old.site_key.as_str()) {
            continue;
        }
        let Some((&first_cell, remaining)) = old.cell_ids.split_first() else {
            continue;
        };
        let Some(&target) = cell_to_site.get(&first_cell) else {
            continue;
        };
        if !target.starts_with("cell:") {
            continue;
        }
        if remaining
            .iter()
            .any(|cell_id| cell_to_site.get(cell_id).copied() != Some(target))
        {
            continue;
        }
        aliases.push(DerivedAlias {
            alias_key: old.site_key.clone(),
            site_key: target.to_string(),
        });
    }
    aliases.sort_by(|left, right| left.alias_key.cmp(&right.alias_key));
    aliases
}

async fn insert_aliases(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    aliases: &[DerivedAlias],
) -> Result<()> {
    for chunk in aliases.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO bts_site_aliases (alias_key, site_key, reason) ",
        );
        query.push_values(chunk.iter(), |mut row, alias| {
            row.push_bind(&alias.alias_key)
                .push_bind(&alias.site_key)
                .push_bind("cluster_membership_changed");
        });
        query.push(" ON CONFLICT (alias_key) DO UPDATE SET site_key = EXCLUDED.site_key");
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Site event diff
// ---------------------------------------------------------------------------

/// Loads the pre-rebuild derived sites and their member counts. This runs
/// before the deletes inside the same transaction, so the diff compares the
/// previous snapshot with the rows built by the current run.
async fn load_previous_sites(
    tx: &mut sqlx::Transaction<'_, Postgres>,
) -> Result<Vec<PreviousSite>> {
    sqlx::query_as(
        "SELECT s.site_key,
                s.operator_key,
                s.match_state,
                s.confidence,
                s.match_method,
                ST_X(s.location::geometry) AS lon,
                ST_Y(s.location::geometry) AS lat,
                COALESCE(m.member_count, 0) AS member_count
           FROM bts_sites s
           LEFT JOIN (
                SELECT site_key, count(*) AS member_count
                  FROM bts_site_members
                 GROUP BY site_key
           ) m ON m.site_key = s.site_key
          ORDER BY s.site_key",
    )
    .fetch_all(&mut **tx)
    .await
    .context("failed to load previous derived BTS sites")
}

/// Compares the previous snapshot with the freshly built rows and returns the
/// site events for this run.
///
/// Precedence, one event per site: a direct `site_key` continuation first; an
/// unclaimed new key reachable through a cluster alias second; then
/// `BTS_EXPIRED` for vanished old keys and `BTS_NEW` for unclaimed new keys.
/// Extra alias predecessors on the same target are absorbed: a merge is one
/// changed site, not an expiry plus an arrival.
fn diff_events(
    previous: &[PreviousSite],
    sites: &[DerivedSite],
    members: &[DerivedMember],
    aliases: &[DerivedAlias],
) -> Vec<PendingEvent> {
    let new_by_key: HashMap<&str, &DerivedSite> = sites
        .iter()
        .map(|site| (site.site_key.as_str(), site))
        .collect();
    let mut new_member_count: HashMap<&str, i64> = HashMap::new();
    for member in members {
        *new_member_count
            .entry(member.site_key.as_str())
            .or_insert(0) += 1;
    }
    let alias_target: HashMap<&str, &str> = aliases
        .iter()
        .map(|alias| (alias.alias_key.as_str(), alias.site_key.as_str()))
        .collect();

    let mut events = Vec::new();
    let mut claimed: BTreeSet<&str> = BTreeSet::new();

    // Direct continuations: same key on both sides.
    for old in previous {
        let Some(new) = new_by_key.get(old.site_key.as_str()) else {
            continue;
        };
        claimed.insert(new.site_key.as_str());
        let member_count = new_member_count
            .get(new.site_key.as_str())
            .copied()
            .unwrap_or(0);
        if let Some(event_type) = diff_event_type(old, new, member_count) {
            events.push(changed_event(event_type, None, old, new, member_count));
        }
    }

    // Alias continuations: an old cluster key that moved to a new `cell:` key.
    // Group by target so a merge picks one representative.
    let mut alias_groups: BTreeMap<&str, Vec<&PreviousSite>> = BTreeMap::new();
    for old in previous {
        if new_by_key.contains_key(old.site_key.as_str()) {
            continue;
        }
        let Some(target) = alias_target.get(old.site_key.as_str()).copied() else {
            continue;
        };
        if !new_by_key.contains_key(target) || claimed.contains(target) {
            continue;
        }
        alias_groups.entry(target).or_default().push(old);
    }
    for (target, mut candidates) in alias_groups {
        if claimed.contains(target) {
            continue;
        }
        // The largest previous cluster is the best predecessor; the key
        // tie-break keeps the output deterministic.
        candidates.sort_by(|left, right| {
            right
                .member_count
                .cmp(&left.member_count)
                .then_with(|| left.site_key.cmp(&right.site_key))
        });
        let chosen = candidates[0];
        let Some(new) = new_by_key.get(target) else {
            continue;
        };
        claimed.insert(target);
        let member_count = new_member_count.get(target).copied().unwrap_or(0);
        if let Some(event_type) = diff_event_type(chosen, new, member_count) {
            events.push(changed_event(
                event_type,
                Some(&chosen.site_key),
                chosen,
                new,
                member_count,
            ));
        }
    }

    // Expired: an old key that no longer exists and has no alias target in the
    // current snapshot. An old key whose alias target exists is absorbed, even
    // when a direct continuation or another predecessor claimed that target.
    for old in previous {
        if new_by_key.contains_key(old.site_key.as_str()) {
            continue;
        }
        if let Some(target) = alias_target.get(old.site_key.as_str())
            && new_by_key.contains_key(*target)
        {
            continue;
        }
        events.push(expired_event(old));
    }

    // New: a current key that no continuation or alias predecessor claimed.
    for new in sites {
        if claimed.contains(new.site_key.as_str()) {
            continue;
        }
        let member_count = new_member_count
            .get(new.site_key.as_str())
            .copied()
            .unwrap_or(0);
        events.push(new_event(new, member_count));
    }

    events.sort_by(|left, right| {
        left.site_key
            .cmp(&right.site_key)
            .then_with(|| left.event_type.cmp(right.event_type))
    });
    events
}

/// The event kind for a continued site, or `None` when nothing visible
/// changed. `BTS_MATCH_CHANGED` takes precedence over `BTS_CHANGED`.
fn diff_event_type(
    old: &PreviousSite,
    new: &DerivedSite,
    new_member_count: i64,
) -> Option<&'static str> {
    if old.match_state != new.match_state || old.match_method.as_deref() != Some(new.match_method) {
        return Some(EVENT_MATCH_CHANGED);
    }
    let (location_moved, _) = location_change(old, new);
    if old.operator_key != new.operator_key
        || old.member_count != new_member_count
        || location_moved
        || (new.confidence - old.confidence).abs() >= EVENT_CONFIDENCE_THRESHOLD
    {
        return Some(EVENT_CHANGED);
    }
    None
}

fn previous_location(old: &PreviousSite) -> Option<(f64, f64)> {
    match (old.lon, old.lat) {
        (Some(lon), Some(lat)) => Some((lon, lat)),
        _ => None,
    }
}

/// Returns whether the site moved and the rounded distance in metres when both
/// sides have a point. Exactly one point is a move with no computable delta.
fn location_change(old: &PreviousSite, new: &DerivedSite) -> (bool, Option<i64>) {
    match (previous_location(old), new.location) {
        (Some((old_lon, old_lat)), Some((new_lon, new_lat))) => {
            let distance_m = haversine_m(old_lon, old_lat, new_lon, new_lat);
            (
                distance_m > EVENT_LOCATION_THRESHOLD_M,
                Some(distance_m.round() as i64),
            )
        }
        (None, None) => (false, None),
        _ => (true, None),
    }
}

/// Always emits every summary key, with `null` where that side has no value.
fn event_summary(
    previous_site_key: Option<&str>,
    old: Option<&PreviousSite>,
    new: Option<&DerivedSite>,
    new_member_count: Option<i64>,
    location_delta_m: Option<i64>,
) -> serde_json::Value {
    serde_json::json!({
        "previous_site_key": previous_site_key,
        "old_match_state": old.map(|site| site.match_state.as_str()),
        "new_match_state": new.map(|site| site.match_state),
        "old_confidence": old.map(|site| site.confidence),
        "new_confidence": new.map(|site| site.confidence),
        "old_match_method": old.and_then(|site| site.match_method.as_deref()),
        "new_match_method": new.map(|site| site.match_method),
        "old_operator_key": old.map(|site| site.operator_key.as_str()),
        "new_operator_key": new.map(|site| site.operator_key.as_str()),
        "old_member_count": old.map(|site| site.member_count),
        "new_member_count": new_member_count,
        "location_delta_m": location_delta_m,
    })
}

fn new_event(new: &DerivedSite, new_member_count: i64) -> PendingEvent {
    PendingEvent {
        event_type: EVENT_NEW,
        site_key: new.site_key.clone(),
        operator_key: new.operator_key.clone(),
        match_state: new.match_state.to_string(),
        confidence: new.confidence,
        location: new.location,
        match_method: Some(new.match_method.to_string()),
        summary: event_summary(None, None, Some(new), Some(new_member_count), None),
    }
}

fn expired_event(old: &PreviousSite) -> PendingEvent {
    PendingEvent {
        event_type: EVENT_EXPIRED,
        site_key: old.site_key.clone(),
        operator_key: old.operator_key.clone(),
        match_state: old.match_state.clone(),
        confidence: old.confidence,
        location: previous_location(old),
        match_method: old.match_method.clone(),
        summary: event_summary(None, Some(old), None, None, None),
    }
}

fn changed_event(
    event_type: &'static str,
    previous_site_key: Option<&str>,
    old: &PreviousSite,
    new: &DerivedSite,
    new_member_count: i64,
) -> PendingEvent {
    let (_, location_delta_m) = location_change(old, new);
    PendingEvent {
        event_type,
        site_key: new.site_key.clone(),
        operator_key: new.operator_key.clone(),
        match_state: new.match_state.to_string(),
        confidence: new.confidence,
        location: new.location,
        match_method: Some(new.match_method.to_string()),
        summary: event_summary(
            previous_site_key,
            Some(old),
            Some(new),
            Some(new_member_count),
            location_delta_m,
        ),
    }
}

/// `to_regclass` keeps an older database (schema 43) from aborting the rebuild
/// transaction with an undefined-table error.
async fn bts_site_events_table_exists(tx: &mut sqlx::Transaction<'_, Postgres>) -> Result<bool> {
    sqlx::query_scalar("SELECT to_regclass('public.bts_site_events') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .context("failed to check the BTS site event table")
}

async fn insert_events(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    events: &[PendingEvent],
) -> Result<()> {
    for chunk in events.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO bts_site_events
                 (event_type, site_key, operator_key, match_state, confidence,
                  location, match_method, summary) ",
        );
        query.push_values(chunk.iter(), |mut row, event| {
            row.push_bind(event.event_type)
                .push_bind(&event.site_key)
                .push_bind(&event.operator_key)
                .push_bind(&event.match_state)
                .push_bind(event.confidence);
            match event.location {
                Some((lon, lat)) => {
                    row.push("ST_SetSRID(ST_MakePoint(")
                        .push_bind_unseparated(lon)
                        .push_unseparated(", ")
                        .push_bind_unseparated(lat)
                        .push_unseparated("), 4326)::geography");
                }
                None => {
                    row.push("NULL::geography");
                }
            }
            row.push_bind(event.match_method.as_deref())
                .push_bind(&event.summary);
        });
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

/// Deletes events older than the retention window, but never one the watchdog
/// has not consumed yet (`id <= alert_scan_state.last_id`). A missing cursor
/// row means nothing is deleted.
async fn prune_events(tx: &mut sqlx::Transaction<'_, Postgres>, now: DateTime<Utc>) -> Result<u64> {
    let cutoff = now - chrono::Duration::days(EVENT_RETENTION_DAYS);
    let result = sqlx::query(
        "DELETE FROM bts_site_events
          WHERE created_at < $1
            AND id <= COALESCE(
                (SELECT last_id FROM alert_scan_state WHERE stream = 'bts_site_events'),
                0
            )",
    )
    .bind(cutoff)
    .execute(&mut **tx)
    .await
    .context("failed to prune consumed BTS site events")?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn previous(site_key: &str, member_count: i64) -> PreviousSite {
        PreviousSite {
            site_key: site_key.to_string(),
            operator_key: "orange".to_string(),
            match_state: "UKE_ONLY".to_string(),
            confidence: 100,
            match_method: Some("uke_only".to_string()),
            lon: Some(21.0),
            lat: Some(52.2),
            member_count,
        }
    }

    fn derived(site_key: &str) -> DerivedSite {
        DerivedSite {
            site_key: site_key.to_string(),
            operator_key: "orange".to_string(),
            location: Some((21.0, 52.2)),
            location_precision: UKE_PERMIT_PRECISION,
            match_state: "UKE_ONLY",
            confidence: 100,
            match_method: "uke_only",
            first_seen_at: None,
            last_seen_at: None,
        }
    }

    fn previous_cell(site_key: &str, member_count: i64) -> PreviousSite {
        PreviousSite {
            site_key: site_key.to_string(),
            operator_key: "unknown".to_string(),
            match_state: "OPENCELLID_ONLY".to_string(),
            confidence: 0,
            match_method: Some("cell_cluster".to_string()),
            lon: Some(21.0),
            lat: Some(52.2),
            member_count,
        }
    }

    fn derived_cell(site_key: &str) -> DerivedSite {
        DerivedSite {
            site_key: site_key.to_string(),
            operator_key: "unknown".to_string(),
            location: Some((21.0, 52.2)),
            location_precision: ESTIMATED_PRECISION,
            match_state: "OPENCELLID_ONLY",
            confidence: 0,
            match_method: "cell_cluster",
            first_seen_at: None,
            last_seen_at: None,
        }
    }

    fn uke_member(site_key: &str) -> DerivedMember {
        DerivedMember {
            site_key: site_key.to_string(),
            source_key: "UKE",
            network_site_id: None,
            cell_site_id: None,
            confidence: 100,
            match_method: "uke_only",
        }
    }

    fn cell_member(site_key: &str) -> DerivedMember {
        DerivedMember {
            site_key: site_key.to_string(),
            source_key: "OPENCELLID",
            network_site_id: None,
            cell_site_id: None,
            confidence: 0,
            match_method: "cell_cluster",
        }
    }

    fn alias(alias_key: &str, site_key: &str) -> DerivedAlias {
        DerivedAlias {
            alias_key: alias_key.to_string(),
            site_key: site_key.to_string(),
        }
    }

    fn metres_north(lat: f64, metres: f64) -> f64 {
        lat + metres / 111_195.0
    }

    /// A meridian offset derived from `haversine_m`'s own Earth radius. At the
    /// equator, a 100.0 m offset round-trips to exactly 100.0 m, so the
    /// boundary case can distinguish the strict `>` comparison from `>=`.
    fn exact_metres_north(metres: f64) -> f64 {
        (metres / 6_371_000.0).to_degrees()
    }

    #[test]
    fn diff_emits_new_for_an_unseen_site() {
        let site = derived("uke:0000000000000001");
        let events = diff_events(&[], &[site], &[uke_member("uke:0000000000000001")], &[]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "BTS_NEW");
        assert_eq!(events[0].site_key, "uke:0000000000000001");
        assert_eq!(events[0].match_state, "UKE_ONLY");
        assert_eq!(events[0].confidence, 100);
        assert_eq!(events[0].match_method.as_deref(), Some("uke_only"));
        assert!(events[0].location.is_some());
    }

    #[test]
    fn diff_emits_expired_for_a_vanished_site() {
        let old = previous("uke:0000000000000002", 1);
        let events = diff_events(&[old], &[], &[], &[]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "BTS_EXPIRED");
        assert_eq!(events[0].site_key, "uke:0000000000000002");
        assert_eq!(events[0].operator_key, "orange");
        assert_eq!(events[0].match_state, "UKE_ONLY");
        assert_eq!(events[0].confidence, 100);
        assert_eq!(events[0].match_method.as_deref(), Some("uke_only"));
        assert_eq!(events[0].location, Some((21.0, 52.2)));
        assert_eq!(events[0].summary["old_match_state"], "UKE_ONLY");
        assert_eq!(
            events[0].summary["new_match_state"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn diff_prefers_match_changed_over_changed() {
        let key = "uke:0000000000000003";
        let old = previous(key, 1);
        let mut new = derived(key);
        new.match_state = "MATCHED";
        new.match_method = "operator_tech_distance";
        new.confidence = 90;
        let events = diff_events(&[old], &[new], &[uke_member(key)], &[]);
        assert_eq!(events.len(), 1, "one site emits at most one event");
        assert_eq!(events[0].event_type, "BTS_MATCH_CHANGED");
    }

    #[test]
    fn diff_emits_changed_on_operator_member_location_or_confidence() {
        let key = "uke:0000000000000004";

        // Operator change.
        let mut old = previous(key, 1);
        old.operator_key = "plus".to_string();
        let new = derived(key);
        let events = diff_events(&[old], &[new], &[uke_member(key)], &[]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "BTS_CHANGED");

        // Member count change.
        let old = previous(key, 1);
        let new = derived(key);
        let events = diff_events(&[old], &[new], &[uke_member(key), uke_member(key)], &[]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "BTS_CHANGED");

        // Location moved just under the threshold: no event.
        let old = previous(key, 1);
        let mut new = derived(key);
        new.location = Some((21.0, metres_north(52.2, 99.9)));
        let events = diff_events(&[old], &[new], &[uke_member(key)], &[]);
        assert!(events.is_empty(), "99.9 m is not over the 100 m threshold");

        // Location moved just over the threshold: an event.
        let old = previous(key, 1);
        let mut new = derived(key);
        new.location = Some((21.0, metres_north(52.2, 100.1)));
        let events = diff_events(&[old], &[new], &[uke_member(key)], &[]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "BTS_CHANGED");

        // Confidence delta of 4: no event.
        let old = previous(key, 1);
        let mut new = derived(key);
        new.confidence = 96;
        let events = diff_events(&[old], &[new], &[uke_member(key)], &[]);
        assert!(events.is_empty(), "a delta of 4 is below the threshold");

        // Confidence delta of 5: an event.
        let old = previous(key, 1);
        let mut new = derived(key);
        new.confidence = 95;
        let events = diff_events(&[old], &[new], &[uke_member(key)], &[]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "BTS_CHANGED");
    }

    #[test]
    fn diff_does_not_emit_for_an_unchanged_site() {
        let key = "uke:0000000000000005";
        let events = diff_events(
            &[previous(key, 1)],
            &[derived(key)],
            &[uke_member(key)],
            &[],
        );
        assert!(events.is_empty());
    }

    #[test]
    fn diff_prefers_a_direct_continuation_over_an_alias_predecessor() {
        let old_direct = previous_cell("cell:2", 1);
        let old_alias = previous_cell("cell:1", 1);
        let new = derived_cell("cell:2");
        let members = [cell_member("cell:2"), cell_member("cell:2")];
        let aliases = [alias("cell:1", "cell:2")];

        let events = diff_events(&[old_direct, old_alias], &[new], &members, &aliases);

        assert_eq!(events.len(), 1, "the alias predecessor is absorbed");
        assert_eq!(events[0].event_type, "BTS_CHANGED");
        assert_eq!(events[0].site_key, "cell:2");
        assert_eq!(
            events[0].summary["previous_site_key"],
            serde_json::Value::Null,
            "a direct continuation has no previous_site_key"
        );
    }

    #[test]
    fn diff_absorbs_extra_alias_predecessors_in_a_merge() {
        let old_small = previous_cell("cell:1", 1);
        let old_large = previous_cell("cell:2", 3);
        let new = derived_cell("cell:9");
        let members = [
            cell_member("cell:9"),
            cell_member("cell:9"),
            cell_member("cell:9"),
            cell_member("cell:9"),
        ];
        let aliases = [alias("cell:1", "cell:9"), alias("cell:2", "cell:9")];

        let events = diff_events(&[old_small, old_large], &[new], &members, &aliases);

        assert_eq!(events.len(), 1, "one merged target emits one event");
        assert_eq!(events[0].event_type, "BTS_CHANGED");
        assert_eq!(events[0].site_key, "cell:9");
        assert_eq!(
            events[0].summary["previous_site_key"], "cell:2",
            "the predecessor with the largest member count wins the comparison"
        );
    }

    #[test]
    fn diff_summary_has_exactly_the_sanitized_keys() {
        let key = "uke:0000000000000006";
        let old = previous(key, 1);
        let mut new = derived(key);
        new.match_state = "MATCHED";
        new.match_method = "operator_tech_distance";
        new.confidence = 96;
        let events = diff_events(&[old], &[new], &[uke_member(key), cell_member(key)], &[]);
        assert_eq!(events.len(), 1);
        let summary = events[0]
            .summary
            .as_object()
            .expect("the summary is an object");
        let keys: std::collections::BTreeSet<&str> = summary.keys().map(String::as_str).collect();
        let expected: std::collections::BTreeSet<&str> = [
            "previous_site_key",
            "old_match_state",
            "new_match_state",
            "old_confidence",
            "new_confidence",
            "old_match_method",
            "new_match_method",
            "old_operator_key",
            "new_operator_key",
            "old_member_count",
            "new_member_count",
            "location_delta_m",
        ]
        .into_iter()
        .collect();
        assert_eq!(keys, expected);
        for forbidden in ["raw", "payload", "url"] {
            assert!(!summary.contains_key(forbidden));
        }
    }

    #[test]
    fn location_threshold_is_strictly_greater_than_100_metres() {
        let key = "uke:0000000000000007";
        for (metres, expected_event) in [(99.9, false), (100.0, false), (100.1, true)] {
            let new_lat = exact_metres_north(metres);
            if metres == 100.0 {
                assert_eq!(
                    haversine_m(21.0, 0.0, 21.0, new_lat),
                    100.0,
                    "the boundary fixture must compute to exactly 100.0 m; a `>=` comparison \
                     would otherwise not be caught"
                );
            }
            let old = PreviousSite {
                lat: Some(0.0),
                ..previous(key, 1)
            };
            let mut new = derived(key);
            new.location = Some((21.0, new_lat));
            let events = diff_events(&[old], &[new], &[uke_member(key)], &[]);
            assert_eq!(
                !events.is_empty(),
                expected_event,
                "a {metres} m move is {expected_event} event(s)"
            );
        }
    }
}
