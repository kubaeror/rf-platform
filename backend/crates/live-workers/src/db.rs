//! Shared writes for live repeaters and radiosondes.
//!
//! BrandMeister and FM Poland both normalize their payloads into
//! [`RepeaterDraft`] values and hand them to [`upsert_repeaters`]. The writer
//! keeps `live_repeaters` current and appends to `live_repeater_history` only
//! when the row hash or the status changes, so the 6b matcher sees one row per
//! meaningful event.
//!
//! The whole upsert and the reconciliation pass run in one transaction. A
//! malformed or empty source response must be rejected by the parser before
//! this function is called, because `reconcile=true` marks every row of the
//! source that is absent from `drafts` as `OFFLINE`.
//!
//! SondeHub positions use [`upsert_sonde_position`], which keeps one current
//! `live_sondes` row and appends deduplicated `sonde_positions` history, and
//! [`sweep_landed`], which ages out quiet sondes.
//!
//! WebSDR receivers are seeded with [`upsert_web_sdr_receiver`] and checked by
//! [`record_web_sdr_check`], which updates the current receiver row and appends
//! one `web_sdr_checks` row in a single transaction.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, QueryBuilder, Transaction};
use uuid::Uuid;

use std::collections::{HashMap, HashSet};

use crate::RunStats;
use crate::receiver_check::ReceiverCheck;

/// A WGS84 point.
///
/// The live workers deliberately do not depend on the API crate's geo types.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
}

/// One validated APRS station packet ready for `live_aprs`.
///
/// `last_seen_at` is ingest time, not the packet timestamp: retention and
/// freshness must follow receipt, while `observed_at` records the packet clock
/// when the format carries one.
#[derive(Debug, Clone, PartialEq)]
pub struct AprsDraft {
    pub callsign: String,
    pub base_callsign: String,
    pub ssid: Option<String>,
    pub packet_type: &'static str,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub altitude_m: Option<f64>,
    pub speed_kmh: Option<f64>,
    pub course_deg: Option<f64>,
    pub symbol_table: Option<String>,
    pub symbol_code: Option<String>,
    pub comment: Option<String>,
    pub weather: Option<Value>,
    pub telemetry: Option<Value>,
    pub observed_at: Option<DateTime<Utc>>,
    pub last_seen_at: DateTime<Utc>,
    pub raw: Value,
    pub confidence: &'static str,
}

impl AprsDraft {
    pub fn from_packet(packet: &crate::sources::aprs::AprsPacket, seen_at: DateTime<Utc>) -> Self {
        Self {
            callsign: packet.callsign.clone(),
            base_callsign: packet.base_callsign.clone(),
            ssid: packet.ssid.clone(),
            packet_type: packet.packet_type,
            lat: packet.lat,
            lon: packet.lon,
            altitude_m: packet.altitude_m,
            speed_kmh: packet.speed_kmh,
            course_deg: packet.course_deg,
            symbol_table: packet.symbol_table.map(|value| value.to_string()),
            symbol_code: packet.symbol_code.map(|value| value.to_string()),
            comment: packet.comment.clone(),
            weather: packet.weather.clone(),
            telemetry: packet.telemetry.clone(),
            observed_at: packet.observed_at,
            last_seen_at: seen_at,
            raw: serde_json::json!({ "tnc2": packet.raw }),
            confidence: packet.confidence,
        }
    }
}

/// One normalized Meshtastic or MeshCore node ready for `live_mesh_nodes`.
///
/// Coordinates are WGS84 decimal degrees. `last_seen_at` is the source clock
/// (`max(seenBy)` or `last_advert`), never the poll time; `first_seen_at` is
/// our platform's first ingest time.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshNodeDraft {
    /// `MESHTASTIC` or `MESHCORE`.
    pub source: String,
    pub node_id: String,
    pub node_id_native: Option<String>,
    pub long_name: Option<String>,
    pub short_name: Option<String>,
    pub role: Option<String>,
    pub hardware: Option<String>,
    pub firmware: Option<String>,
    pub region: Option<String>,
    pub modem_preset: Option<String>,
    pub radio_params: Option<Value>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub altitude_m: Option<i32>,
    pub precision_bits: Option<i16>,
    pub battery_pct: Option<i16>,
    pub voltage_v: Option<f64>,
    pub snr: Option<f32>,
    pub rssi: Option<i16>,
    pub hops: Option<i16>,
    pub last_seen_at: DateTime<Utc>,
    pub last_position_at: Option<DateTime<Utc>>,
    pub source_updated_at: Option<DateTime<Utc>>,
    pub first_seen_at: DateTime<Utc>,
    /// Full source object, internal only.
    pub raw: Value,
    pub license: &'static str,
    pub attribution: &'static str,
    pub confidence: f32,
    pub row_hash: String,
}

impl MeshNodeDraft {
    pub fn has_position(&self) -> bool {
        self.lat.is_some() && self.lon.is_some()
    }
}

/// Conditional-GET/body-hash state for one mesh source.
#[derive(Debug, Clone, Default)]
pub struct MeshSourceState {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub body_sha256: Option<String>,
    pub last_item_count: Option<i32>,
}

type MeshSourceStateRow = (Option<String>, Option<String>, Option<String>, Option<i32>);

pub async fn load_mesh_source_state(
    pool: &PgPool,
    source: &str,
) -> anyhow::Result<MeshSourceState> {
    let row: Option<MeshSourceStateRow> = sqlx::query_as(
        "SELECT etag, last_modified, body_sha256, last_item_count \
             FROM mesh_source_state WHERE source = $1",
    )
    .bind(source)
    .fetch_optional(pool)
    .await?;

    Ok(row
        .map(
            |(etag, last_modified, body_sha256, last_item_count)| MeshSourceState {
                etag,
                last_modified,
                body_sha256,
                last_item_count,
            },
        )
        .unwrap_or_default())
}

pub async fn record_mesh_source_success(
    pool: &PgPool,
    source: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
    body_sha256: Option<&str>,
    item_count: Option<i32>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO mesh_source_state
             (source, etag, last_modified, body_sha256, last_poll_at,
              last_success_at, last_item_count, last_error)
         VALUES ($1, $2, $3, $4, now(), now(), $5, NULL)
         ON CONFLICT (source) DO UPDATE SET
             etag = COALESCE(EXCLUDED.etag, mesh_source_state.etag),
             last_modified = COALESCE(
                 EXCLUDED.last_modified, mesh_source_state.last_modified
             ),
             body_sha256 = COALESCE(
                 EXCLUDED.body_sha256, mesh_source_state.body_sha256
             ),
             last_poll_at = now(),
             last_success_at = now(),
             last_item_count = COALESCE(
                 EXCLUDED.last_item_count, mesh_source_state.last_item_count
             ),
             last_error = NULL",
    )
    .bind(source)
    .bind(etag)
    .bind(last_modified)
    .bind(body_sha256)
    .bind(item_count)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn record_mesh_source_error(
    pool: &PgPool,
    source: &str,
    error: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO mesh_source_state (source, last_poll_at, last_error)
         VALUES ($1, now(), $2)
         ON CONFLICT (source) DO UPDATE SET
             last_poll_at = now(),
             last_error = $2",
    )
    .bind(source)
    .bind(error)
    .execute(pool)
    .await?;

    Ok(())
}

/// A normalized live repeater ready for `live_repeaters`.
#[derive(Debug, Clone, PartialEq)]
pub struct RepeaterDraft {
    /// `BRANDMEISTER` or `FM_POLAND`.
    pub source_type: &'static str,
    /// Source device id or node key.
    pub source_id: String,
    pub callsign: Option<String>,
    pub name: Option<String>,
    /// `REPEATER`, `HOTSPOT`, `NODE`, `VOIP`, or `UNKNOWN`.
    pub repeater_kind: &'static str,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    /// Repeater transmit / user receive frequency.
    pub freq_tx_hz: Option<i64>,
    /// Repeater receive / user transmit frequency.
    pub freq_rx_hz: Option<i64>,
    pub color_code: Option<i16>,
    /// CTCSS ×10 (100.0 Hz → 1000).
    pub ctcss_tenths_hz: Option<i32>,
    pub mode: Option<String>,
    /// `ONLINE`, `OFFLINE`, or `UNKNOWN`.
    pub status: &'static str,
    pub description: Option<String>,
    pub website: Option<String>,
    pub last_seen_at: Option<DateTime<Utc>>,
    /// Full source object, internal only.
    pub raw: Value,
    /// SHA-256 of the normalized typed fields; see [`repeater_row_hash`].
    pub row_hash: String,
}

type Tx<'a> = Transaction<'a, Postgres>;

const SELECT_EXISTING_SQL: &str = r"
SELECT id, row_hash, status
FROM live_repeaters
WHERE source_type = $1 AND source_id = $2
FOR UPDATE
";

const INSERT_SQL: &str = r"
INSERT INTO live_repeaters
    (source_type, source_id, callsign, name, repeater_kind, location,
     location_name, freq_tx_hz, freq_rx_hz, color_code, ctcss_tenths_hz,
     mode, status, description, website, last_seen_at, last_changed_at,
     raw, row_hash)
VALUES
    ($1, $2, $3, $4, $5,
     CASE WHEN $6::double precision IS NULL OR $7::double precision IS NULL
          THEN NULL
          ELSE ST_SetSRID(ST_MakePoint($7::double precision, $6::double precision), 4326)::geography
     END,
     $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, now(), $18, $19)
ON CONFLICT (source_type, source_id) DO NOTHING
RETURNING id
";

const UPDATE_SQL: &str = r"
UPDATE live_repeaters SET
    callsign = $2,
    name = $3,
    repeater_kind = $4,
    location = CASE WHEN $5::double precision IS NULL OR $6::double precision IS NULL
                    THEN NULL
                    ELSE ST_SetSRID(ST_MakePoint($6::double precision, $5::double precision), 4326)::geography
               END,
    location_name = $7,
    freq_tx_hz = $8,
    freq_rx_hz = $9,
    color_code = $10,
    ctcss_tenths_hz = $11,
    mode = $12,
    status = $13,
    description = $14,
    website = $15,
    last_seen_at = COALESCE($16, last_seen_at),
    last_changed_at = now(),
    raw = $17,
    row_hash = $18
WHERE id = $1
";

const UPDATE_STATUS_SQL: &str = r"
UPDATE live_repeaters
SET status = $2,
    last_seen_at = COALESCE($3, last_seen_at),
    last_changed_at = now()
WHERE id = $1
";

const UPDATE_SEEN_SQL: &str = r"
UPDATE live_repeaters
SET last_seen_at = COALESCE($2, last_seen_at)
WHERE id = $1
";

const INSERT_HISTORY_SQL: &str = r"
INSERT INTO live_repeater_history
    (repeater_id, source_type, source_id, observed_at, status, change_kind,
     freq_tx_hz, freq_rx_hz, color_code, mode, row_hash)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
";

const RECONCILE_SQL: &str = r"
UPDATE live_repeaters
SET status = 'OFFLINE',
    last_changed_at = now()
WHERE source_type = $1
  AND NOT (source_id = ANY($2::text[]))
  AND status <> 'OFFLINE'
RETURNING id, source_id, freq_tx_hz, freq_rx_hz, color_code, mode, row_hash
";

/// Upsert `drafts` into `live_repeaters` and append history on real changes.
///
/// Per draft:
/// - new row → `NEW` history;
/// - changed row hash → full update plus `CHANGED` history;
/// - changed status only → status update plus `STATUS` history;
/// - unchanged → only `last_seen_at` moves.
///
/// When `reconcile` is true, rows of `source_type` absent from `drafts` become
/// `OFFLINE` and get an `OFFLINE` history row only when they were not already
/// offline. Their `last_seen_at` is left untouched.
pub async fn upsert_repeaters(
    pool: &PgPool,
    source_type: &str,
    drafts: &[RepeaterDraft],
    reconcile: bool,
) -> anyhow::Result<RunStats> {
    let observed_at = Utc::now();
    let mut tx = pool.begin().await?;
    let mut changed = 0_i64;

    for draft in drafts {
        if draft.source_type != source_type {
            anyhow::bail!(
                "draft source_type {:?} does not match {source_type:?}",
                draft.source_type
            );
        }

        let existing: Option<(Uuid, String, String)> = sqlx::query_as(SELECT_EXISTING_SQL)
            .bind(source_type)
            .bind(&draft.source_id)
            .fetch_optional(&mut *tx)
            .await?;

        match existing {
            None => {
                // A concurrent insert can win between the locking select and
                // this insert. `ON CONFLICT DO NOTHING` turns that race into a
                // no-op, then the row is re-read and handled like any other
                // existing row instead of failing the whole batch.
                let inserted: Option<Uuid> = sqlx::query_scalar(INSERT_SQL)
                    .bind(source_type)
                    .bind(&draft.source_id)
                    .bind(draft.callsign.as_deref())
                    .bind(draft.name.as_deref())
                    .bind(draft.repeater_kind)
                    .bind(draft.location.map(|point| point.lat))
                    .bind(draft.location.map(|point| point.lon))
                    .bind(draft.location_name.as_deref())
                    .bind(draft.freq_tx_hz)
                    .bind(draft.freq_rx_hz)
                    .bind(draft.color_code)
                    .bind(draft.ctcss_tenths_hz)
                    .bind(draft.mode.as_deref())
                    .bind(draft.status)
                    .bind(draft.description.as_deref())
                    .bind(draft.website.as_deref())
                    .bind(draft.last_seen_at)
                    .bind(&draft.raw)
                    .bind(&draft.row_hash)
                    .fetch_optional(&mut *tx)
                    .await?;

                match inserted {
                    Some(id) => {
                        insert_history(&mut tx, id, draft, observed_at, "NEW").await?;
                        changed += 1;
                    }
                    None => {
                        let existing: (Uuid, String, String) = sqlx::query_as(SELECT_EXISTING_SQL)
                            .bind(source_type)
                            .bind(&draft.source_id)
                            .fetch_one(&mut *tx)
                            .await?;
                        if update_existing(&mut tx, draft, existing, observed_at).await? {
                            changed += 1;
                        }
                    }
                }
            }
            Some((id, existing_hash, existing_status)) => {
                if update_existing(
                    &mut tx,
                    draft,
                    (id, existing_hash, existing_status),
                    observed_at,
                )
                .await?
                {
                    changed += 1;
                }
            }
        }
    }

    if reconcile {
        changed += reconcile_absent(&mut tx, source_type, drafts, observed_at).await?;
    }

    tx.commit().await?;

    Ok(RunStats {
        seen: i64::try_from(drafts.len()).unwrap_or(i64::MAX),
        changed,
    })
}

/// Apply a draft to an existing row and report whether anything changed.
async fn update_existing(
    tx: &mut Tx<'_>,
    draft: &RepeaterDraft,
    existing: (Uuid, String, String),
    observed_at: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let (id, existing_hash, existing_status) = existing;

    if existing_hash != draft.row_hash {
        sqlx::query(UPDATE_SQL)
            .bind(id)
            .bind(draft.callsign.as_deref())
            .bind(draft.name.as_deref())
            .bind(draft.repeater_kind)
            .bind(draft.location.map(|point| point.lat))
            .bind(draft.location.map(|point| point.lon))
            .bind(draft.location_name.as_deref())
            .bind(draft.freq_tx_hz)
            .bind(draft.freq_rx_hz)
            .bind(draft.color_code)
            .bind(draft.ctcss_tenths_hz)
            .bind(draft.mode.as_deref())
            .bind(draft.status)
            .bind(draft.description.as_deref())
            .bind(draft.website.as_deref())
            .bind(draft.last_seen_at)
            .bind(&draft.raw)
            .bind(&draft.row_hash)
            .execute(&mut **tx)
            .await?;

        insert_history(tx, id, draft, observed_at, "CHANGED").await?;
        return Ok(true);
    }

    if existing_status != draft.status {
        sqlx::query(UPDATE_STATUS_SQL)
            .bind(id)
            .bind(draft.status)
            .bind(draft.last_seen_at)
            .execute(&mut **tx)
            .await?;

        insert_history(tx, id, draft, observed_at, "STATUS").await?;
        return Ok(true);
    }

    sqlx::query(UPDATE_SEEN_SQL)
        .bind(id)
        .bind(draft.last_seen_at)
        .execute(&mut **tx)
        .await?;

    Ok(false)
}

/// Compute the row hash for a draft.
///
/// The hash covers the normalized typed fields and excludes `last_seen_at`,
/// `status`, and `raw`: status is derived from the source timestamp, so
/// including it would turn a status-only transition into a content change and
/// hide the `STATUS` history kind. Source types share this contract.
///
/// Coordinates use the shortest round-trip (`Debug`) representation, not a
/// fixed decimal count, so a real location change is never hidden by rounding.
pub fn repeater_row_hash(draft: &RepeaterDraft) -> String {
    let fields = [
        Some(draft.source_type.to_string()),
        Some(draft.source_id.clone()),
        draft.callsign.clone(),
        draft.name.clone(),
        Some(draft.repeater_kind.to_string()),
        draft
            .location
            .map(|point| format!("{:?},{:?}", point.lat, point.lon)),
        draft.location_name.clone(),
        draft.freq_tx_hz.map(|value| value.to_string()),
        draft.freq_rx_hz.map(|value| value.to_string()),
        draft.color_code.map(|value| value.to_string()),
        draft.ctcss_tenths_hz.map(|value| value.to_string()),
        draft.mode.clone(),
        draft.description.clone(),
        draft.website.clone(),
    ];
    let bytes = serde_json::to_vec(&fields).expect("canonical field arrays are serializable");
    hex::encode(Sha256::digest(bytes))
}

async fn insert_history(
    tx: &mut Tx<'_>,
    repeater_id: Uuid,
    draft: &RepeaterDraft,
    observed_at: DateTime<Utc>,
    change_kind: &str,
) -> anyhow::Result<()> {
    sqlx::query(INSERT_HISTORY_SQL)
        .bind(repeater_id)
        .bind(draft.source_type)
        .bind(&draft.source_id)
        .bind(observed_at)
        .bind(draft.status)
        .bind(change_kind)
        .bind(draft.freq_tx_hz)
        .bind(draft.freq_rx_hz)
        .bind(draft.color_code)
        .bind(draft.mode.as_deref())
        .bind(&draft.row_hash)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Mark absent rows offline and append `OFFLINE` history for each transition.
///
/// Returns the number of rows that actually changed status.
async fn reconcile_absent(
    tx: &mut Tx<'_>,
    source_type: &str,
    drafts: &[RepeaterDraft],
    observed_at: DateTime<Utc>,
) -> anyhow::Result<i64> {
    let present: Vec<String> = drafts.iter().map(|draft| draft.source_id.clone()).collect();

    type OfflineRow = (
        Uuid,
        String,
        Option<i64>,
        Option<i64>,
        Option<i16>,
        Option<String>,
        String,
    );

    let offline: Vec<OfflineRow> = sqlx::query_as(RECONCILE_SQL)
        .bind(source_type)
        .bind(&present)
        .fetch_all(&mut **tx)
        .await?;

    for (id, source_id, freq_tx_hz, freq_rx_hz, color_code, mode, row_hash) in &offline {
        sqlx::query(INSERT_HISTORY_SQL)
            .bind(id)
            .bind(source_type)
            .bind(source_id)
            .bind(observed_at)
            .bind("OFFLINE")
            .bind("OFFLINE")
            .bind(freq_tx_hz)
            .bind(freq_rx_hz)
            .bind(color_code)
            .bind(mode.as_deref())
            .bind(row_hash)
            .execute(&mut **tx)
            .await?;
    }

    Ok(i64::try_from(offline.len()).unwrap_or(i64::MAX))
}

const UPSERT_SONDE_SQL: &str = r"
INSERT INTO live_sondes
    (serial, sonde_type, manufacturer, frequency_hz, status, last_seen_at,
     latest_position, latest_alt_m, latest_vel_v_mps, latest_vel_h_mps,
     latest_heading_deg, raw)
VALUES
    ($1, $2, $3, $4, 'ACTIVE', $5,
     ST_SetSRID(ST_MakePoint($6::double precision, $7::double precision), 4326)::geography,
     $8, $9, $10, $11, $12)
ON CONFLICT (serial) DO UPDATE SET
    sonde_type = COALESCE(EXCLUDED.sonde_type, live_sondes.sonde_type),
    manufacturer = COALESCE(EXCLUDED.manufacturer, live_sondes.manufacturer),
    frequency_hz = COALESCE(EXCLUDED.frequency_hz, live_sondes.frequency_hz),
    status = 'ACTIVE',
    last_seen_at = EXCLUDED.last_seen_at,
    latest_position = EXCLUDED.latest_position,
    latest_alt_m = EXCLUDED.latest_alt_m,
    latest_vel_v_mps = EXCLUDED.latest_vel_v_mps,
    latest_vel_h_mps = EXCLUDED.latest_vel_h_mps,
    latest_heading_deg = EXCLUDED.latest_heading_deg,
    raw = EXCLUDED.raw
WHERE live_sondes.last_seen_at IS NULL
   OR EXCLUDED.last_seen_at >= live_sondes.last_seen_at
";

const INSERT_SONDE_POSITION_SQL: &str = r"
INSERT INTO sonde_positions
    (serial, observed_at, location, alt_m, vel_v_mps, vel_h_mps, heading_deg,
     temperature_c, humidity_pct, pressure_hpa, snr_db, raw)
VALUES
    ($1, $2,
     ST_SetSRID(ST_MakePoint($3::double precision, $4::double precision), 4326)::geography,
     $5, $6, $7, $8, $9, $10, $11, $12, $13)
ON CONFLICT (serial, observed_at) DO NOTHING
";

const SWEEP_LANDED_SQL: &str = r"
UPDATE live_sondes
SET status = 'LANDED'
WHERE status = 'ACTIVE'
  AND last_seen_at < now() - interval '30 minutes'
";

const UPSERT_APRS_SQL: &str = r"
INSERT INTO live_aprs
    (source, callsign, base_callsign, ssid, packet_type, lat, lon, location,
     altitude_m, speed_kmh, course_deg, symbol_table, symbol_code, comment,
     weather, telemetry, observed_at, last_seen_at, packet_count, raw, license,
     attribution, confidence)
VALUES
    ('APRS_IS', $1, $2, $3, $4, $5, $6,
     CASE WHEN $5::double precision IS NULL OR $6::double precision IS NULL
          THEN NULL
          ELSE ST_SetSRID(ST_MakePoint($6::double precision, $5::double precision), 4326)::geography
     END,
     $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, 1, $17,
     'AMATEUR_RADIO_PUBLIC', 'APRS-IS / T2POLAND', $18)
ON CONFLICT (source, callsign) DO UPDATE SET
    base_callsign = EXCLUDED.base_callsign,
    ssid = EXCLUDED.ssid,
    packet_type = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN EXCLUDED.packet_type ELSE live_aprs.packet_type END,
    lat = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) AND EXCLUDED.lat IS NOT NULL THEN EXCLUDED.lat ELSE live_aprs.lat END,
    lon = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) AND EXCLUDED.lon IS NOT NULL THEN EXCLUDED.lon ELSE live_aprs.lon END,
    location = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) AND EXCLUDED.location IS NOT NULL THEN EXCLUDED.location ELSE live_aprs.location END,
    altitude_m = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN COALESCE(EXCLUDED.altitude_m, live_aprs.altitude_m)
        ELSE live_aprs.altitude_m END,
    speed_kmh = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN COALESCE(EXCLUDED.speed_kmh, live_aprs.speed_kmh)
        ELSE live_aprs.speed_kmh END,
    course_deg = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN COALESCE(EXCLUDED.course_deg, live_aprs.course_deg)
        ELSE live_aprs.course_deg END,
    symbol_table = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN COALESCE(EXCLUDED.symbol_table, live_aprs.symbol_table)
        ELSE live_aprs.symbol_table END,
    symbol_code = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN COALESCE(EXCLUDED.symbol_code, live_aprs.symbol_code)
        ELSE live_aprs.symbol_code END,
    comment = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN COALESCE(EXCLUDED.comment, live_aprs.comment)
        ELSE live_aprs.comment END,
    weather = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN COALESCE(EXCLUDED.weather, live_aprs.weather)
        ELSE live_aprs.weather END,
    telemetry = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN COALESCE(EXCLUDED.telemetry, live_aprs.telemetry)
        ELSE live_aprs.telemetry END,
    observed_at = CASE WHEN (
            EXCLUDED.observed_at IS NOT NULL
            AND (live_aprs.observed_at IS NULL
                 OR EXCLUDED.observed_at >= live_aprs.observed_at)
        ) THEN EXCLUDED.observed_at ELSE live_aprs.observed_at END,
    -- Receipt-time fields always advance; an out-of-order packet is still a
    -- fresh observation of the station and must not disappear from the map.
    last_seen_at = GREATEST(live_aprs.last_seen_at, EXCLUDED.last_seen_at),
    packet_count = live_aprs.packet_count + 1,
    raw = EXCLUDED.raw,
    confidence = CASE WHEN (
            EXCLUDED.observed_at IS NULL
            OR live_aprs.observed_at IS NULL
            OR EXCLUDED.observed_at >= live_aprs.observed_at
        ) THEN EXCLUDED.confidence ELSE live_aprs.confidence END
RETURNING 1
";

/// Upsert an APRS batch and report how many rows changed current state.
///
/// The single transaction keeps a flush atomic. A packet older than the row's
/// current `observed_at` does not overwrite position/weather/telemetry/type,
/// but its receipt still advances `last_seen_at`, `packet_count`, and `raw`.
/// Every accepted packet increments `packet_count`.
pub async fn upsert_aprs_batch(pool: &PgPool, drafts: &[AprsDraft]) -> anyhow::Result<RunStats> {
    if drafts.is_empty() {
        return Ok(RunStats::default());
    }

    let mut tx = pool.begin().await?;
    let mut changed = 0_i64;

    for draft in drafts {
        let updated: Option<i32> = sqlx::query_scalar(UPSERT_APRS_SQL)
            .bind(&draft.callsign)
            .bind(&draft.base_callsign)
            .bind(draft.ssid.as_deref())
            .bind(draft.packet_type)
            .bind(draft.lat)
            .bind(draft.lon)
            .bind(draft.altitude_m)
            .bind(draft.speed_kmh)
            .bind(draft.course_deg)
            .bind(draft.symbol_table.as_deref())
            .bind(draft.symbol_code.as_deref())
            .bind(draft.comment.as_deref())
            .bind(&draft.weather)
            .bind(&draft.telemetry)
            .bind(draft.observed_at)
            .bind(draft.last_seen_at)
            .bind(&draft.raw)
            .bind(draft.confidence)
            .fetch_optional(&mut *tx)
            .await?;
        if updated.is_some() {
            changed += 1;
        }
    }

    tx.commit().await?;

    Ok(RunStats {
        seen: i64::try_from(drafts.len()).unwrap_or(i64::MAX),
        changed,
    })
}

/// Upsert one sonde position and its current state.
///
/// `live_sondes` keeps the latest position and is marked `ACTIVE`. An
/// out-of-order message never regresses that current state. `sonde_positions`
/// appends history and deduplicates on `(serial, observed_at)`, so an MQTT
/// redelivery is harmless.
///
/// Returns `true` when the position row was newly inserted.
pub async fn upsert_sonde_position(
    pool: &PgPool,
    update: &crate::sources::sondehub::SondeUpdate,
) -> anyhow::Result<bool> {
    let mut tx = pool.begin().await?;

    sqlx::query(UPSERT_SONDE_SQL)
        .bind(&update.serial)
        .bind(update.sonde_type.as_deref())
        .bind(update.manufacturer.as_deref())
        .bind(update.frequency_hz)
        .bind(update.observed_at)
        .bind(update.location.lon)
        .bind(update.location.lat)
        .bind(update.alt_m)
        .bind(update.vel_v_mps)
        .bind(update.vel_h_mps)
        .bind(update.heading_deg)
        .bind(&update.raw)
        .execute(&mut *tx)
        .await?;

    let inserted = sqlx::query(INSERT_SONDE_POSITION_SQL)
        .bind(&update.serial)
        .bind(update.observed_at)
        .bind(update.location.lon)
        .bind(update.location.lat)
        .bind(update.alt_m)
        .bind(update.vel_v_mps)
        .bind(update.vel_h_mps)
        .bind(update.heading_deg)
        .bind(update.temperature_c)
        .bind(update.humidity_pct)
        .bind(update.pressure_hpa)
        .bind(update.snr_db)
        .bind(&update.raw)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        > 0;

    tx.commit().await?;

    Ok(inserted)
}

/// Mark active sondes whose last position is older than 30 minutes `LANDED`.
///
/// Returns the number of rows that changed status.
pub async fn sweep_landed(pool: &PgPool) -> anyhow::Result<u64> {
    let result = sqlx::query(SWEEP_LANDED_SQL).execute(pool).await?;
    Ok(result.rows_affected())
}

/// One active receiver selected for a WebSDR health check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSdrTarget {
    pub id: Uuid,
    pub name: String,
    pub url: String,
    /// Status before this run, used to count transitions.
    pub status: String,
    /// `WEBSDR`, `KIWISDR`, `OPENWEBRX`, `PHANTOM`, or `OTHER`.
    pub sdr_type: String,
}

/// A curated WebSDR receiver ready to upsert.
#[derive(Debug, Clone, PartialEq)]
pub struct WebSdrReceiverDraft {
    pub name: String,
    pub url: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub bands: Option<String>,
}

/// One receiver from an approved KiwiSDR directory snapshot.
///
/// Imported rows are inserted `is_active=false`; an existing row keeps its
/// admin-owned fields (notes, created_by, is_active, status, health).
#[derive(Debug, Clone, PartialEq)]
pub struct WebSdrImportDraft {
    pub external_id: String,
    pub name: String,
    pub url: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub bands: Option<String>,
    pub bands_hz: Option<Value>,
    pub users_max: Option<i32>,
    pub ext_api: Option<i16>,
    pub grid_locator: Option<String>,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: &'static str,
    pub is_flagged: bool,
}

const SELECT_ACTIVE_WEBSDR_SQL: &str = r"
SELECT id, name, url, status, sdr_type
FROM web_sdr_receivers
WHERE is_active
ORDER BY id
";

const UPSERT_WEBSDR_SQL: &str = r"
INSERT INTO web_sdr_receivers
    (name, url, location, location_name, bands, source, is_active)
VALUES
    ($1, $2,
     CASE WHEN $3::double precision IS NULL OR $4::double precision IS NULL
          THEN NULL
          ELSE ST_SetSRID(ST_MakePoint($4::double precision, $3::double precision), 4326)::geography
     END,
     $5, $6, 'MANUAL', true)
ON CONFLICT (url) DO UPDATE SET
    name = EXCLUDED.name,
    location = EXCLUDED.location,
    location_name = EXCLUDED.location_name,
    bands = EXCLUDED.bands
WHERE web_sdr_receivers.name IS DISTINCT FROM EXCLUDED.name
   OR ST_AsEWKT(web_sdr_receivers.location::geometry)
      IS DISTINCT FROM ST_AsEWKT(EXCLUDED.location::geometry)
   OR web_sdr_receivers.location_name IS DISTINCT FROM EXCLUDED.location_name
   OR web_sdr_receivers.bands IS DISTINCT FROM EXCLUDED.bands
RETURNING id
";

const UPDATE_WEBSDR_CHECK_SQL: &str = r"
UPDATE web_sdr_receivers
SET status = $2,
    users = CASE WHEN $9 = 304 THEN users ELSE $3 END,
    users_max = COALESCE($4, users_max),
    ext_api = COALESCE($5, ext_api),
    bands_hz = COALESCE($6, bands_hz),
    last_checked_at = $7,
    last_online_at = CASE WHEN $2 = 'ONLINE' THEN $7 ELSE last_online_at END,
    health_fail_count = CASE WHEN $2 = 'ONLINE' THEN 0
                             ELSE health_fail_count + 1 END,
    last_error = $8
WHERE id = $1
";

const INSERT_WEBSDR_CHECK_SQL: &str = r"
INSERT INTO web_sdr_checks
    (receiver_id, checked_at, status, http_status, latency_ms, users, users_max,
     sdr_type, error)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
";

/// Load every active receiver for a health-check run.
pub async fn active_web_sdr_targets(pool: &PgPool) -> anyhow::Result<Vec<WebSdrTarget>> {
    let rows: Vec<(Uuid, String, String, String, String)> =
        sqlx::query_as(SELECT_ACTIVE_WEBSDR_SQL)
            .fetch_all(pool)
            .await?;

    Ok(rows
        .into_iter()
        .map(|(id, name, url, status, sdr_type)| WebSdrTarget {
            id,
            name,
            url,
            status,
            sdr_type,
        })
        .collect())
}

/// Insert a curated receiver or refresh it by URL.
///
/// Returns `true` when a row was inserted or a curated field changed. Existing
/// rows keep their status, users, and `is_active` flag so re-running the seed
/// does not undo admin actions.
pub async fn upsert_web_sdr_receiver(
    pool: &PgPool,
    draft: &WebSdrReceiverDraft,
) -> anyhow::Result<bool> {
    let id: Option<Uuid> = sqlx::query_scalar(UPSERT_WEBSDR_SQL)
        .bind(&draft.name)
        .bind(&draft.url)
        .bind(draft.location.map(|point| point.lat))
        .bind(draft.location.map(|point| point.lon))
        .bind(draft.location_name.as_deref())
        .bind(draft.bands.as_deref())
        .fetch_optional(pool)
        .await?;

    Ok(id.is_some())
}

/// Insert or refresh one imported receiver.
///
/// The upsert key is `(source, external_id)`. Existing rows keep `is_active`,
/// `notes`, `created_by`, `status`, `users`, and health columns; the import only
/// refreshes directory metadata and stages new rows inactive.
pub async fn upsert_imported_web_sdr(
    pool: &PgPool,
    draft: &WebSdrImportDraft,
) -> anyhow::Result<bool> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers
             (name, url, location, location_name, bands, bands_hz, users_max,
              ext_api, grid_locator, source, sdr_type, external_id, source_url,
              license, attribution, confidence, is_flagged, is_active,
              last_imported_at)
         VALUES
             ($1, $2,
              CASE WHEN $3::double precision IS NULL OR $4::double precision IS NULL
                   THEN NULL
                   ELSE ST_SetSRID(ST_MakePoint($4::double precision, $3::double precision), 4326)::geography
              END,
              $5, $6, $7, $8, $9, $10, 'KIWISDR', 'KIWISDR', $11, $12,
              $13, $14, $15, $16, false, now())
         ON CONFLICT (source, external_id) WHERE external_id IS NOT NULL
         DO UPDATE SET
             name = EXCLUDED.name,
             url = EXCLUDED.url,
             location = EXCLUDED.location,
             location_name = EXCLUDED.location_name,
             bands = EXCLUDED.bands,
             bands_hz = EXCLUDED.bands_hz,
             users_max = EXCLUDED.users_max,
             ext_api = EXCLUDED.ext_api,
             grid_locator = EXCLUDED.grid_locator,
             sdr_type = EXCLUDED.sdr_type,
             source_url = EXCLUDED.source_url,
             license = EXCLUDED.license,
             attribution = EXCLUDED.attribution,
             confidence = EXCLUDED.confidence,
             is_flagged = EXCLUDED.is_flagged,
             last_imported_at = now()
         RETURNING id",
    )
    .bind(&draft.name)
    .bind(&draft.url)
    .bind(draft.location.map(|point| point.lat))
    .bind(draft.location.map(|point| point.lon))
    .bind(draft.location_name.as_deref())
    .bind(draft.bands.as_deref())
    .bind(&draft.bands_hz)
    .bind(draft.users_max)
    .bind(draft.ext_api)
    .bind(draft.grid_locator.as_deref())
    .bind(&draft.external_id)
    .bind(draft.source_url.as_deref())
    .bind(draft.license.as_deref())
    .bind(draft.attribution.as_deref())
    .bind(draft.confidence)
    .bind(draft.is_flagged)
    .fetch_optional(pool)
    .await?;

    Ok(id.is_some())
}

/// Update one receiver and append its check to `web_sdr_checks`.
///
/// The update and the history insert share a transaction. Returns `false` when
/// the receiver was deleted while the check was running; no history row is
/// written in that case.
pub async fn record_web_sdr_check(
    pool: &PgPool,
    receiver_id: Uuid,
    check: &ReceiverCheck,
) -> anyhow::Result<bool> {
    let checked_at = Utc::now();
    let mut tx = pool.begin().await?;

    let updated = sqlx::query(UPDATE_WEBSDR_CHECK_SQL)
        .bind(receiver_id)
        .bind(check.status)
        .bind(check.users)
        .bind(check.users_max)
        .bind(check.ext_api)
        .bind(&check.bands_hz)
        .bind(checked_at)
        .bind(check.error.as_deref())
        .bind(check.http_status)
        .execute(&mut *tx)
        .await?
        .rows_affected();

    if updated == 0 {
        tx.rollback().await?;
        return Ok(false);
    }

    sqlx::query(INSERT_WEBSDR_CHECK_SQL)
        .bind(receiver_id)
        .bind(checked_at)
        .bind(check.status)
        .bind(check.http_status)
        .bind(check.latency_ms)
        .bind(check.users)
        .bind(check.users_max)
        .bind(check.sdr_type.as_deref())
        .bind(check.error.as_deref())
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(true)
}

/// Number of mesh rows per multi-row INSERT/UPDATE statement.
const MESH_BATCH_SIZE: usize = 500;

const SELECT_MESH_EXISTING_SQL: &str = r"
SELECT node_id,
       ST_Y(location::geometry)::float8 AS lat,
       ST_X(location::geometry)::float8 AS lon,
       row_hash,
       last_position_at
FROM live_mesh_nodes
WHERE source = $1
";

const UPDATE_MESH_NODE_SQL: &str = r"
UPDATE live_mesh_nodes SET
    node_id_native = $3,
    long_name = $4,
    short_name = $5,
    role = $6,
    hardware = $7,
    firmware = $8,
    region = $9,
    modem_preset = $10,
    radio_params = $11,
    location = CASE WHEN $12::double precision IS NULL OR $13::double precision IS NULL
                    THEN NULL
                    ELSE ST_SetSRID(ST_MakePoint($13::double precision, $12::double precision), 4326)::geography
               END,
    altitude_m = $14,
    precision_m = $15,
    battery_level = $16,
    voltage = $17,
    snr = $18,
    rssi = $19,
    hops = $20,
    last_seen_at = GREATEST(live_mesh_nodes.last_seen_at, $21),
    last_position_at = COALESCE($22, live_mesh_nodes.last_position_at),
    source_updated_at = COALESCE($23, live_mesh_nodes.source_updated_at),
    raw = $24,
    license = $25,
    attribution = $26,
    confidence = $27,
    row_hash = $28,
    updated_at = now()
WHERE source = $1 AND node_id = $2
";

const TOUCH_MESH_NODE_SQL: &str = r"
UPDATE live_mesh_nodes SET
    last_seen_at = GREATEST(live_mesh_nodes.last_seen_at, $3),
    last_position_at = COALESCE($4, live_mesh_nodes.last_position_at),
    updated_at = now()
WHERE source = $1 AND node_id = $2
";

/// Load the active suppression set. Workers fail closed when this query fails.
pub async fn active_mesh_optouts(pool: &PgPool) -> anyhow::Result<HashSet<(String, String)>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT source, node_id FROM mesh_node_optouts WHERE revoked_at IS NULL")
            .fetch_all(pool)
            .await?;

    Ok(rows.into_iter().collect())
}

/// Delete the live row and all history for one suppressed node.
async fn purge_mesh_node(tx: &mut Tx<'_>, source: &str, node_id: &str) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM live_mesh_nodes WHERE source = $1 AND node_id = $2")
        .bind(source)
        .bind(node_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM mesh_node_positions WHERE source = $1 AND node_id = $2")
        .bind(source)
        .bind(node_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Add or re-activate an opt-out and purge the node immediately.
///
/// The opt-out row is retained for audit. Revoking it does not restore data;
/// the node reappears only after a later successful poll.
pub async fn add_mesh_optout(
    pool: &PgPool,
    source: &str,
    node_id: &str,
    reason: Option<&str>,
    requested_by_hash: Option<&str>,
    created_by: Option<Uuid>,
) -> anyhow::Result<i64> {
    let mut tx = pool.begin().await?;

    let id: i64 = sqlx::query_scalar(
        "INSERT INTO mesh_node_optouts
             (source, node_id, reason, requested_by_hash, created_by, status)
         VALUES ($1, $2, $3, $4, $5, 'ACTIVE')
         ON CONFLICT (source, node_id) DO UPDATE SET
             reason = COALESCE(EXCLUDED.reason, mesh_node_optouts.reason),
             requested_by_hash = COALESCE(
                 EXCLUDED.requested_by_hash, mesh_node_optouts.requested_by_hash
             ),
             created_by = COALESCE(EXCLUDED.created_by, mesh_node_optouts.created_by),
             status = 'ACTIVE',
             revoked_at = NULL,
             revoked_by = NULL,
             requested_at = now()
         RETURNING id",
    )
    .bind(source)
    .bind(node_id)
    .bind(reason)
    .bind(requested_by_hash)
    .bind(created_by)
    .fetch_one(&mut *tx)
    .await?;

    purge_mesh_node(&mut tx, source, node_id).await?;
    tx.commit().await?;

    Ok(id)
}

/// Hard-delete one opt-out row. Used by tests and operators; the admin API
/// revokes instead so the audit trail survives.
pub async fn delete_mesh_optout(pool: &PgPool, source: &str, node_id: &str) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM mesh_node_optouts WHERE source = $1 AND node_id = $2")
        .bind(source)
        .bind(node_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Mark an opt-out `REVOKED`. Returns `false` for an unknown id.
pub async fn revoke_mesh_optout(
    pool: &PgPool,
    id: i64,
    revoked_by: Option<Uuid>,
) -> anyhow::Result<bool> {
    let changed = sqlx::query(
        "UPDATE mesh_node_optouts
         SET status = 'REVOKED', revoked_at = now(), revoked_by = $2
         WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(revoked_by)
    .execute(pool)
    .await?
    .rows_affected();

    Ok(changed > 0)
}

/// One existing live mesh row loaded before an upsert.
#[derive(Debug, Clone)]
pub struct MeshExisting {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub row_hash: String,
    pub last_position_at: Option<DateTime<Utc>>,
}

/// Upsert normalized mesh nodes and append sparse position history.
///
/// Active opt-outs are loaded inside the transaction and checked before every
/// write. Metadata is rewritten only when `row_hash` changes; an unchanged row
/// only advances `last_seen_at`/`last_position_at`. History is inserted for a
/// new position, a move of more than 50 m, or a gap of six hours, using the
/// source timestamp so a redelivery is idempotent.
pub async fn upsert_mesh_nodes(
    pool: &PgPool,
    drafts: &[MeshNodeDraft],
) -> anyhow::Result<RunStats> {
    if drafts.is_empty() {
        return Ok(RunStats::default());
    }

    let source = drafts[0].source.as_str();
    if drafts.iter().any(|draft| draft.source != source) {
        anyhow::bail!("a mesh upsert may contain only one source");
    }

    let mut tx = pool.begin().await?;
    let optouts = active_mesh_optouts_in(&mut tx).await?;
    let mut existing: HashMap<String, MeshExisting> = sqlx::query_as::<
        _,
        (
            String,
            Option<f64>,
            Option<f64>,
            String,
            Option<DateTime<Utc>>,
        ),
    >(SELECT_MESH_EXISTING_SQL)
    .bind(source)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|(node_id, lat, lon, row_hash, last_position_at)| {
        (
            node_id,
            MeshExisting {
                lat,
                lon,
                row_hash,
                last_position_at,
            },
        )
    })
    .collect();

    let mut seen = 0_i64;
    let mut changed = 0_i64;
    let observed_now = Utc::now();
    let mut inserts: Vec<&MeshNodeDraft> = Vec::new();
    let mut history: Vec<&MeshNodeDraft> = Vec::new();

    for draft in drafts {
        if optouts.contains(&(draft.source.clone(), draft.node_id.clone())) {
            continue;
        }
        seen += 1;

        match existing.get(&draft.node_id).cloned() {
            Some(row) => {
                if row.row_hash != draft.row_hash {
                    bind_mesh_update(&mut tx, draft).await?;
                    changed += 1;
                } else {
                    sqlx::query(TOUCH_MESH_NODE_SQL)
                        .bind(&draft.source)
                        .bind(&draft.node_id)
                        .bind(draft.last_seen_at)
                        .bind(draft.last_position_at)
                        .execute(&mut *tx)
                        .await?;
                }

                if should_insert_mesh_history(&row, draft, observed_now) {
                    history.push(draft);
                }
            }
            None => {
                inserts.push(draft);
                if draft.has_position() {
                    history.push(draft);
                }
                changed += 1;
            }
        }

        let previous_last_position = existing
            .get(&draft.node_id)
            .and_then(|row| row.last_position_at);
        existing.insert(
            draft.node_id.clone(),
            MeshExisting {
                lat: draft.lat,
                lon: draft.lon,
                row_hash: draft.row_hash.clone(),
                last_position_at: draft.last_position_at.or(previous_last_position),
            },
        );
    }

    insert_mesh_nodes_batch(&mut tx, &inserts).await?;
    insert_mesh_history_batch(&mut tx, &history).await?;

    tx.commit().await?;

    Ok(RunStats { seen, changed })
}

async fn active_mesh_optouts_in(tx: &mut Tx<'_>) -> anyhow::Result<HashSet<(String, String)>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT source, node_id FROM mesh_node_optouts WHERE revoked_at IS NULL")
            .fetch_all(&mut **tx)
            .await?;

    Ok(rows.into_iter().collect())
}

async fn insert_mesh_nodes_batch(tx: &mut Tx<'_>, drafts: &[&MeshNodeDraft]) -> anyhow::Result<()> {
    for chunk in drafts.chunks(MESH_BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO live_mesh_nodes
                 (source, node_id, node_id_native, long_name, short_name, role,
                  hardware, firmware, region, modem_preset, radio_params, location,
                  altitude_m, precision_m, battery_level, voltage, snr, rssi, hops,
                  last_seen_at, last_position_at, source_updated_at, first_seen_at,
                  raw, license, attribution, confidence, row_hash)
             VALUES ",
        );
        for (index, draft) in chunk.iter().enumerate() {
            if index > 0 {
                query.push(", ");
            }
            query.push("(");
            query.push_bind(&draft.source);
            query.push(", ");
            query.push_bind(&draft.node_id);
            query.push(", ");
            query.push_bind(draft.node_id_native.as_deref());
            query.push(", ");
            query.push_bind(draft.long_name.as_deref());
            query.push(", ");
            query.push_bind(draft.short_name.as_deref());
            query.push(", ");
            query.push_bind(draft.role.as_deref());
            query.push(", ");
            query.push_bind(draft.hardware.as_deref());
            query.push(", ");
            query.push_bind(draft.firmware.as_deref());
            query.push(", ");
            query.push_bind(draft.region.as_deref());
            query.push(", ");
            query.push_bind(draft.modem_preset.as_deref());
            query.push(", ");
            query.push_bind(&draft.radio_params);
            query.push(", ");
            push_mesh_location(&mut query, draft);
            query.push(", ");
            query.push_bind(draft.altitude_m);
            query.push(", ");
            query.push_bind(draft.precision_bits);
            query.push(", ");
            query.push_bind(draft.battery_pct);
            query.push(", ");
            query.push_bind(draft.voltage_v);
            query.push(", ");
            query.push_bind(draft.snr);
            query.push(", ");
            query.push_bind(draft.rssi);
            query.push(", ");
            query.push_bind(draft.hops);
            query.push(", ");
            query.push_bind(draft.last_seen_at);
            query.push(", ");
            query.push_bind(draft.last_position_at);
            query.push(", ");
            query.push_bind(draft.source_updated_at);
            query.push(", ");
            query.push_bind(draft.first_seen_at);
            query.push(", ");
            query.push_bind(&draft.raw);
            query.push(", ");
            query.push_bind(draft.license);
            query.push(", ");
            query.push_bind(draft.attribution);
            query.push(", ");
            query.push_bind(draft.confidence);
            query.push(", ");
            query.push_bind(&draft.row_hash);
            query.push(")");
        }
        query.push(" ON CONFLICT (source, node_id) DO NOTHING");
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

fn push_mesh_location(query: &mut QueryBuilder<Postgres>, draft: &MeshNodeDraft) {
    query.push("CASE WHEN ");
    query.push_bind(draft.lat);
    query.push("::float8 IS NULL OR ");
    query.push_bind(draft.lon);
    query.push("::float8 IS NULL THEN NULL ELSE ST_SetSRID(ST_MakePoint(");
    query.push_bind(draft.lon);
    query.push("::float8, ");
    query.push_bind(draft.lat);
    query.push("::float8), 4326)::geography END");
}

async fn bind_mesh_update(tx: &mut Tx<'_>, draft: &MeshNodeDraft) -> anyhow::Result<()> {
    sqlx::query(UPDATE_MESH_NODE_SQL)
        .bind(&draft.source)
        .bind(&draft.node_id)
        .bind(draft.node_id_native.as_deref())
        .bind(draft.long_name.as_deref())
        .bind(draft.short_name.as_deref())
        .bind(draft.role.as_deref())
        .bind(draft.hardware.as_deref())
        .bind(draft.firmware.as_deref())
        .bind(draft.region.as_deref())
        .bind(draft.modem_preset.as_deref())
        .bind(&draft.radio_params)
        .bind(draft.lat)
        .bind(draft.lon)
        .bind(draft.altitude_m)
        .bind(draft.precision_bits)
        .bind(draft.battery_pct)
        .bind(draft.voltage_v)
        .bind(draft.snr)
        .bind(draft.rssi)
        .bind(draft.hops)
        .bind(draft.last_seen_at)
        .bind(draft.last_position_at)
        .bind(draft.source_updated_at)
        .bind(&draft.raw)
        .bind(draft.license)
        .bind(draft.attribution)
        .bind(draft.confidence)
        .bind(&draft.row_hash)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn should_insert_mesh_history(
    row: &MeshExisting,
    draft: &MeshNodeDraft,
    now: DateTime<Utc>,
) -> bool {
    if !draft.has_position() {
        return false;
    }
    let observed_at = draft.last_position_at.unwrap_or(draft.last_seen_at);
    let moved = match (row.lat, row.lon, draft.lat, draft.lon) {
        (Some(old_lat), Some(old_lon), Some(new_lat), Some(new_lon)) => {
            haversine_km(old_lat, old_lon, new_lat, new_lon) > 0.05
        }
        _ => true,
    };
    let stale = row
        .last_position_at
        .is_none_or(|last| observed_at - last >= chrono::TimeDelta::hours(6))
        || observed_at > now + chrono::TimeDelta::minutes(15);
    moved || stale
}

/// Delete every live row and history point that has an active opt-out.
///
/// Workers call this before a run so an opt-out recorded outside the admin API
/// (CLI/SQL) is still enforced on the next poll.
pub async fn purge_active_mesh_optouts(pool: &PgPool) -> anyhow::Result<u64> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "DELETE FROM live_mesh_nodes l
         USING mesh_node_optouts o
         WHERE o.revoked_at IS NULL
           AND l.source = o.source
           AND l.node_id = o.node_id",
    )
    .execute(&mut *tx)
    .await?;
    let deleted = sqlx::query(
        "DELETE FROM mesh_node_positions p
         USING mesh_node_optouts o
         WHERE o.revoked_at IS NULL
           AND p.source = o.source
           AND p.node_id = o.node_id",
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(deleted)
}

async fn insert_mesh_history_batch(
    tx: &mut Tx<'_>,
    drafts: &[&MeshNodeDraft],
) -> anyhow::Result<()> {
    for chunk in drafts.chunks(MESH_BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO mesh_node_positions
                 (source, node_id, observed_at, location, altitude_m, precision_m,
                  snr, rssi, hops, raw)
             VALUES ",
        );
        for (index, draft) in chunk.iter().enumerate() {
            if index > 0 {
                query.push(", ");
            }
            query.push("(");
            query.push_bind(&draft.source);
            query.push(", ");
            query.push_bind(&draft.node_id);
            query.push(", ");
            query.push_bind(draft.last_position_at.unwrap_or(draft.last_seen_at));
            query.push(", ");
            push_mesh_point(&mut query, draft);
            query.push(", ");
            query.push_bind(draft.altitude_m);
            query.push(", ");
            query.push_bind(draft.precision_bits);
            query.push(", ");
            query.push_bind(draft.snr);
            query.push(", ");
            query.push_bind(draft.rssi);
            query.push(", ");
            query.push_bind(draft.hops);
            query.push(", ");
            query.push_bind(&draft.raw);
            query.push(")");
        }
        query.push(" ON CONFLICT (source, node_id, observed_at) DO NOTHING");
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

fn push_mesh_point(query: &mut QueryBuilder<Postgres>, draft: &MeshNodeDraft) {
    query.push("ST_SetSRID(ST_MakePoint(");
    query.push_bind(draft.lon);
    query.push("::float8, ");
    query.push_bind(draft.lat);
    query.push("::float8), 4326)::geography");
}

fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const EARTH_RADIUS_KM: f64 = 6371.0088;
    let lat1 = lat1.to_radians();
    let lat2 = lat2.to_radians();
    let delta_lat = (lat2 - lat1) / 2.0;
    let delta_lon = (lon2 - lon1).to_radians() / 2.0;
    let a = delta_lat.sin().powi(2) + lat1.cos() * lat2.cos() * delta_lon.sin().powi(2);
    2.0 * EARTH_RADIUS_KM * a.sqrt().asin()
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use serde_json::json;

    use super::*;

    fn draft(
        source_id: &str,
        freq_tx_hz: Option<i64>,
        status: &'static str,
        row_hash: String,
    ) -> RepeaterDraft {
        RepeaterDraft {
            source_type: "BRANDMEISTER",
            source_id: source_id.to_string(),
            callsign: Some(source_id.to_uppercase()),
            name: Some("Test".to_string()),
            repeater_kind: "REPEATER",
            location: Some(GeoPoint {
                lat: 52.0,
                lon: 21.0,
            }),
            location_name: None,
            freq_tx_hz,
            freq_rx_hz: freq_tx_hz.map(|hz| hz + 600_000),
            color_code: Some(1),
            ctcss_tenths_hz: None,
            mode: Some("DMR".to_string()),
            status,
            description: Some("test repeater".to_string()),
            website: None,
            last_seen_at: Some(Utc::now()),
            raw: json!({ "id": source_id }),
            row_hash,
        }
    }

    async fn history(pool: &PgPool, source_id: &str) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT change_kind, status FROM live_repeater_history \
             WHERE source_id = $1 ORDER BY id",
        )
        .bind(source_id)
        .fetch_all(pool)
        .await
        .expect("history rows")
    }

    async fn status_of(pool: &PgPool, source_id: &str) -> (String, Option<DateTime<Utc>>) {
        sqlx::query_as("SELECT status, last_seen_at FROM live_repeaters WHERE source_id = $1")
            .bind(source_id)
            .fetch_one(pool)
            .await
            .expect("repeater row")
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn upsert_repeaters_writes_history_only_on_change(pool: PgPool) {
        let first = draft("sp1aa", Some(145_250_000), "ONLINE", "a".repeat(64));
        let stats = upsert_repeaters(&pool, "BRANDMEISTER", std::slice::from_ref(&first), false)
            .await
            .expect("insert");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );
        assert_eq!(
            history(&pool, "sp1aa").await,
            vec![("NEW".to_string(), "ONLINE".to_string())]
        );

        // Same hash and status: only last_seen_at moves, no history row.
        let mut again = first.clone();
        again.last_seen_at = Some(Utc::now() + Duration::seconds(30));
        let stats = upsert_repeaters(&pool, "BRANDMEISTER", std::slice::from_ref(&again), false)
            .await
            .expect("unchanged");
        assert_eq!(stats.changed, 0);
        assert_eq!(history(&pool, "sp1aa").await.len(), 1);
        let (status, last_seen) = status_of(&pool, "sp1aa").await;
        assert_eq!(status, "ONLINE");
        // PostgreSQL keeps microseconds; compare at that precision.
        assert_eq!(
            last_seen.map(|value| value.timestamp_micros()),
            again.last_seen_at.map(|value| value.timestamp_micros())
        );

        // Content change: CHANGED and last_changed_at advances.
        sqlx::query(
            "UPDATE live_repeaters SET last_changed_at = now() - interval '1 hour' \
             WHERE source_id = 'sp1aa'",
        )
        .execute(&pool)
        .await
        .expect("reset last_changed_at");
        let before: DateTime<Utc> = sqlx::query_scalar(
            "SELECT last_changed_at FROM live_repeaters WHERE source_id = 'sp1aa'",
        )
        .fetch_one(&pool)
        .await
        .expect("last_changed_at before CHANGED");

        let mut content = first.clone();
        content.freq_tx_hz = Some(145_300_000);
        content.row_hash = repeater_row_hash(&content);
        let stats = upsert_repeaters(&pool, "BRANDMEISTER", std::slice::from_ref(&content), false)
            .await
            .expect("changed");
        assert_eq!(stats.changed, 1);
        assert_eq!(
            history(&pool, "sp1aa").await.last(),
            Some(&("CHANGED".to_string(), "ONLINE".to_string()))
        );
        let (freq_tx_hz, last_changed_at): (Option<i64>, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT freq_tx_hz, last_changed_at FROM live_repeaters WHERE source_id = 'sp1aa'",
        )
        .fetch_one(&pool)
        .await
        .expect("updated row");
        assert_eq!(freq_tx_hz, Some(145_300_000));
        let advanced = last_changed_at.expect("CHANGED sets last_changed_at");
        assert!(
            advanced > before,
            "last_changed_at must advance on CHANGED: {advanced} <= {before}"
        );

        // A content change without a source timestamp keeps the last known
        // `last_seen_at` instead of wiping it.
        let mut content_without_seen = content.clone();
        content_without_seen.description = Some("updated description".to_string());
        content_without_seen.last_seen_at = None;
        content_without_seen.row_hash = repeater_row_hash(&content_without_seen);
        upsert_repeaters(
            &pool,
            "BRANDMEISTER",
            std::slice::from_ref(&content_without_seen),
            false,
        )
        .await
        .expect("content change without last_seen");
        let (_, last_seen) = status_of(&pool, "sp1aa").await;
        assert_eq!(
            last_seen.map(|value| value.timestamp_micros()),
            content.last_seen_at.map(|value| value.timestamp_micros())
        );

        // Status-only change: STATUS, the row hash stays the same, and
        // last_changed_at advances.
        sqlx::query(
            "UPDATE live_repeaters SET last_changed_at = now() - interval '1 hour' \
             WHERE source_id = 'sp1aa'",
        )
        .execute(&pool)
        .await
        .expect("reset last_changed_at");
        let before: DateTime<Utc> = sqlx::query_scalar(
            "SELECT last_changed_at FROM live_repeaters WHERE source_id = 'sp1aa'",
        )
        .fetch_one(&pool)
        .await
        .expect("last_changed_at before STATUS");

        let mut status_change = content_without_seen.clone();
        status_change.status = "OFFLINE";
        status_change.row_hash = repeater_row_hash(&status_change);
        assert_eq!(status_change.row_hash, content_without_seen.row_hash);
        let stats = upsert_repeaters(
            &pool,
            "BRANDMEISTER",
            std::slice::from_ref(&status_change),
            false,
        )
        .await
        .expect("status change");
        assert_eq!(stats.changed, 1);
        assert_eq!(
            history(&pool, "sp1aa").await.last(),
            Some(&("STATUS".to_string(), "OFFLINE".to_string()))
        );
        assert_eq!(status_of(&pool, "sp1aa").await.0, "OFFLINE");
        let advanced: DateTime<Utc> = sqlx::query_scalar(
            "SELECT last_changed_at FROM live_repeaters WHERE source_id = 'sp1aa'",
        )
        .fetch_one(&pool)
        .await
        .expect("last_changed_at after STATUS");
        assert!(
            advanced > before,
            "last_changed_at must advance on STATUS: {advanced} <= {before}"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn reconcile_false_leaves_absent_rows_online(pool: PgPool) {
        let a = draft("sp1aa", Some(145_250_000), "ONLINE", "a".repeat(64));
        let b = draft("sp2bb", Some(145_500_000), "ONLINE", "b".repeat(64));
        upsert_repeaters(&pool, "BRANDMEISTER", &[a.clone(), b.clone()], true)
            .await
            .expect("initial insert");

        // B is absent, but reconciliation is disabled for this run.
        let stats = upsert_repeaters(&pool, "BRANDMEISTER", std::slice::from_ref(&a), false)
            .await
            .expect("non-reconciling run");
        assert_eq!(stats.changed, 0);
        assert_eq!(
            status_of(&pool, "sp2bb").await.0,
            "ONLINE",
            "reconcile=false must not mark an absent row offline"
        );
        assert_eq!(
            history(&pool, "sp2bb").await,
            vec![("NEW".to_string(), "ONLINE".to_string())]
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn reconcile_marks_absent_repeaters_offline_once(pool: PgPool) {
        // A foreign-source row must never be reconciled by a BrandMeister run.
        sqlx::query(
            "INSERT INTO live_repeaters (source_type, source_id, status, row_hash) \
             VALUES ('FM_POLAND', 'node1', 'ONLINE', $1)",
        )
        .bind("c".repeat(64))
        .execute(&pool)
        .await
        .expect("foreign row");

        let a = draft("sp1aa", Some(145_250_000), "ONLINE", "a".repeat(64));
        let b = draft("sp2bb", Some(145_500_000), "ONLINE", "b".repeat(64));
        let stats = upsert_repeaters(&pool, "BRANDMEISTER", &[a.clone(), b.clone()], true)
            .await
            .expect("initial insert");
        assert_eq!(
            stats,
            RunStats {
                seen: 2,
                changed: 2
            }
        );

        let (_, b_last_seen) = status_of(&pool, "sp2bb").await;

        // Only A is present now, so B becomes OFFLINE without losing last_seen.
        let stats = upsert_repeaters(&pool, "BRANDMEISTER", std::slice::from_ref(&a), true)
            .await
            .expect("reconcile");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        let (b_status, b_last_seen_after) = status_of(&pool, "sp2bb").await;
        assert_eq!(b_status, "OFFLINE");
        assert_eq!(b_last_seen_after, b_last_seen);
        assert_eq!(
            history(&pool, "sp2bb").await,
            vec![
                ("NEW".to_string(), "ONLINE".to_string()),
                ("OFFLINE".to_string(), "OFFLINE".to_string()),
            ]
        );
        assert_eq!(status_of(&pool, "sp1aa").await.0, "ONLINE");
        assert_eq!(
            status_of(&pool, "node1").await.0,
            "ONLINE",
            "another source must not be reconciled"
        );

        // A second reconcile is a no-op for rows already offline.
        let stats = upsert_repeaters(&pool, "BRANDMEISTER", std::slice::from_ref(&a), true)
            .await
            .expect("second reconcile");
        assert_eq!(stats.changed, 0);
        assert_eq!(history(&pool, "sp2bb").await.len(), 2);
        assert_eq!(history(&pool, "sp1aa").await.len(), 1);
    }

    #[test]
    fn row_hash_keeps_full_location_precision() {
        let first = draft("sp1aa", Some(145_250_000), "ONLINE", String::new());
        let mut moved = first.clone();
        moved.location = Some(GeoPoint {
            lat: first.location.expect("location").lat + 1e-9,
            lon: first.location.expect("location").lon,
        });

        assert_ne!(
            repeater_row_hash(&first),
            repeater_row_hash(&moved),
            "a sub-metre location change must still change the row hash"
        );
        assert_eq!(
            repeater_row_hash(&first),
            repeater_row_hash(&first.clone()),
            "the hash must be deterministic"
        );
    }

    fn sonde_update(
        observed_at: DateTime<Utc>,
        lat: f64,
        lon: f64,
        alt_m: f64,
    ) -> crate::sources::sondehub::SondeUpdate {
        crate::sources::sondehub::SondeUpdate {
            serial: "G3143820".to_string(),
            sonde_type: Some("RS41-SGP".to_string()),
            manufacturer: Some("Vaisala".to_string()),
            frequency_hz: Some(404_999_813),
            observed_at,
            location: GeoPoint { lat, lon },
            alt_m: Some(alt_m),
            vel_v_mps: Some(4.2),
            vel_h_mps: Some(11.5),
            heading_deg: Some(87.5),
            temperature_c: Some(-12.3),
            humidity_pct: Some(45.6),
            pressure_hpa: Some(875.2),
            snr_db: Some(21.4),
            raw: json!({ "serial": "G3143820" }),
        }
    }

    type SondeStateRow = (String, f64, f64, Option<f64>, Option<i64>);

    async fn sonde_state(pool: &PgPool, serial: &str) -> SondeStateRow {
        sqlx::query_as(
            "SELECT status, ST_Y(latest_position::geometry), ST_X(latest_position::geometry), \
                    latest_alt_m, frequency_hz \
             FROM live_sondes WHERE serial = $1",
        )
        .bind(serial)
        .fetch_one(pool)
        .await
        .expect("live sonde row")
    }

    async fn sonde_position_count(pool: &PgPool, serial: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM sonde_positions WHERE serial = $1")
            .bind(serial)
            .fetch_one(pool)
            .await
            .expect("position count")
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn sonde_position_insert_is_idempotent(pool: PgPool) {
        let observed_at = Utc::now() - Duration::minutes(5);
        let update = sonde_update(observed_at, 52.2, 21.0, 1234.5);

        assert!(
            upsert_sonde_position(&pool, &update)
                .await
                .expect("first insert"),
            "the first position must be inserted"
        );
        assert!(
            !upsert_sonde_position(&pool, &update)
                .await
                .expect("duplicate insert"),
            "a redelivered position must not be inserted twice"
        );
        assert_eq!(sonde_position_count(&pool, "G3143820").await, 1);

        let (status, lat, lon, alt, frequency) = sonde_state(&pool, "G3143820").await;
        assert_eq!(status, "ACTIVE");
        assert_eq!(lat, 52.2);
        assert_eq!(lon, 21.0);
        assert_eq!(alt, Some(1234.5));
        assert_eq!(frequency, Some(404_999_813));

        // A newer position appends history and becomes the current state.
        let newer = sonde_update(observed_at + Duration::minutes(1), 52.3, 21.1, 1300.0);
        assert!(
            upsert_sonde_position(&pool, &newer)
                .await
                .expect("newer position")
        );
        assert_eq!(sonde_position_count(&pool, "G3143820").await, 2);
        let (_, lat, lon, alt, _) = sonde_state(&pool, "G3143820").await;
        assert_eq!((lat, lon, alt), (52.3, 21.1, Some(1300.0)));

        // An out-of-order position is stored in history but must not regress
        // the current `live_sondes` row.
        let older = sonde_update(observed_at - Duration::minutes(1), 50.0, 20.0, 1000.0);
        assert!(
            upsert_sonde_position(&pool, &older)
                .await
                .expect("older position")
        );
        assert_eq!(sonde_position_count(&pool, "G3143820").await, 3);
        let (_, lat, lon, alt, _) = sonde_state(&pool, "G3143820").await;
        assert_eq!((lat, lon, alt), (52.3, 21.1, Some(1300.0)));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn sonde_upsert_preserves_metadata_and_reactivates_landed(pool: PgPool) {
        let observed_at = Utc::now() - Duration::minutes(10);
        let first = sonde_update(observed_at, 52.2, 21.0, 1000.0);
        upsert_sonde_position(&pool, &first)
            .await
            .expect("first position");

        // A message without optional metadata must not erase the values that
        // were learned from an earlier message.
        let mut metadata_less =
            sonde_update(observed_at + Duration::minutes(1), 52.3, 21.1, 1100.0);
        metadata_less.sonde_type = None;
        metadata_less.manufacturer = None;
        metadata_less.frequency_hz = None;
        upsert_sonde_position(&pool, &metadata_less)
            .await
            .expect("metadata-less position");

        let metadata: (Option<String>, Option<String>, Option<i64>) = sqlx::query_as(
            "SELECT sonde_type, manufacturer, frequency_hz FROM live_sondes WHERE serial = $1",
        )
        .bind("G3143820")
        .fetch_one(&pool)
        .await
        .expect("sonde metadata");
        assert_eq!(
            metadata,
            (
                Some("RS41-SGP".to_string()),
                Some("Vaisala".to_string()),
                Some(404_999_813)
            ),
            "COALESCE must preserve previously known metadata"
        );

        // A landed sonde that reports again becomes ACTIVE.
        sqlx::query("UPDATE live_sondes SET status = 'LANDED' WHERE serial = $1")
            .bind("G3143820")
            .execute(&pool)
            .await
            .expect("mark landed");
        let revived = sonde_update(observed_at + Duration::minutes(2), 52.4, 21.2, 1200.0);
        upsert_sonde_position(&pool, &revived)
            .await
            .expect("reviving position");

        let (status,): (String,) =
            sqlx::query_as("SELECT status FROM live_sondes WHERE serial = $1")
                .bind("G3143820")
                .fetch_one(&pool)
                .await
                .expect("sonde status");
        assert_eq!(status, "ACTIVE");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn sweep_landed_marks_stale_sondes(pool: PgPool) {
        sqlx::query(
            "INSERT INTO live_sondes (serial, status, last_seen_at, latest_position) VALUES
                ('STALE', 'ACTIVE', now() - interval '31 minutes',
                 ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography),
                ('FRESH', 'ACTIVE', now(),
                 ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography),
                ('ALREADY', 'LANDED', now() - interval '31 minutes',
                 ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography),
                ('UNKNOWN', 'UNKNOWN', now() - interval '31 minutes', NULL)",
        )
        .execute(&pool)
        .await
        .expect("sonde rows");

        let swept = sweep_landed(&pool).await.expect("sweep");
        assert_eq!(swept, 1, "only the stale ACTIVE sonde changes");

        let statuses: Vec<(String, String)> =
            sqlx::query_as("SELECT serial, status FROM live_sondes ORDER BY serial")
                .fetch_all(&pool)
                .await
                .expect("statuses");
        assert_eq!(
            statuses,
            vec![
                ("ALREADY".to_string(), "LANDED".to_string()),
                ("FRESH".to_string(), "ACTIVE".to_string()),
                ("STALE".to_string(), "LANDED".to_string()),
                ("UNKNOWN".to_string(), "UNKNOWN".to_string()),
            ]
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn aprs_batch_upsert_keeps_current_state_and_counts_packets(pool: PgPool) {
        let seen = Utc::now();
        let first = AprsDraft {
            callsign: "SQ9IAB-13".to_string(),
            base_callsign: "SQ9IAB".to_string(),
            ssid: Some("13".to_string()),
            packet_type: "WEATHER",
            lat: Some(49.9815),
            lon: Some(20.072167),
            altitude_m: None,
            speed_kmh: None,
            course_deg: None,
            symbol_table: Some("/".to_string()),
            symbol_code: Some("_".to_string()),
            comment: Some("op. Rafal".to_string()),
            weather: Some(json!({"temp_c": 0.56})),
            telemetry: None,
            observed_at: Some(seen - Duration::minutes(2)),
            last_seen_at: seen - Duration::minutes(2),
            raw: json!({"tnc2": "first"}),
            confidence: "HIGH",
        };
        let stats = upsert_aprs_batch(&pool, std::slice::from_ref(&first))
            .await
            .expect("first APRS upsert");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        // A positionless telemetry packet updates the type/telemetry but keeps
        // the last known position, weather, comment and symbol.
        let telemetry = AprsDraft {
            packet_type: "TELEMETRY",
            lat: None,
            lon: None,
            weather: None,
            telemetry: Some(json!({"format": "TNC2", "sequence": "012"})),
            observed_at: None,
            last_seen_at: seen,
            raw: json!({"tnc2": "second"}),
            ..first.clone()
        };
        let stats = upsert_aprs_batch(&pool, std::slice::from_ref(&telemetry))
            .await
            .expect("telemetry APRS upsert");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        // An out-of-order position must not regress position/weather/type, but
        // its receipt still advances last_seen/packet_count and raw.
        let older_seen = seen + Duration::minutes(1);
        let older = AprsDraft {
            lat: Some(50.0),
            lon: Some(19.0),
            packet_type: "POSITION",
            observed_at: Some(seen - Duration::minutes(5)),
            last_seen_at: older_seen,
            raw: json!({"tnc2": "older"}),
            ..first.clone()
        };
        let stats = upsert_aprs_batch(&pool, std::slice::from_ref(&older))
            .await
            .expect("old APRS upsert");
        assert_eq!(
            stats.changed, 1,
            "an older packet still advances receipt-time state"
        );

        type AprsDbRow = (
            String,
            f64,
            f64,
            Option<Value>,
            Option<Value>,
            Option<String>,
            i32,
            DateTime<Utc>,
            String,
        );
        let row: AprsDbRow = sqlx::query_as(
            "SELECT packet_type, ST_Y(location::geometry), ST_X(location::geometry), \
                    weather, telemetry, comment, packet_count, last_seen_at, raw->>'tnc2' \
             FROM live_aprs WHERE callsign = 'SQ9IAB-13'",
        )
        .fetch_one(&pool)
        .await
        .expect("APRS row");
        assert_eq!(row.0, "TELEMETRY");
        assert_eq!(row.1, 49.9815);
        assert_eq!(row.2, 20.072167);
        assert_eq!(row.3, Some(json!({"temp_c": 0.56})));
        assert_eq!(row.4, Some(json!({"format": "TNC2", "sequence": "012"})));
        assert_eq!(row.5.as_deref(), Some("op. Rafal"));
        assert_eq!(row.6, 3, "every accepted packet counts");
        assert_eq!(
            row.7.timestamp_micros(),
            older_seen.timestamp_micros(),
            "last_seen_at uses receipt time even for an older packet"
        );
        assert_eq!(row.8, "older", "raw tracks the latest received line");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn websdr_check_updates_status_and_writes_history(pool: PgPool) {
        type ReceiverStateRow = (
            String,
            Option<i32>,
            Option<DateTime<Utc>>,
            Option<DateTime<Utc>>,
        );
        type CheckRow = (
            String,
            Option<i32>,
            Option<i32>,
            Option<i32>,
            Option<String>,
        );

        let receiver_id: Uuid = sqlx::query_scalar(
            "INSERT INTO web_sdr_receivers (name, url, status)
             VALUES ('Test receiver', 'https://example.com/sdr', 'UNKNOWN')
             RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .expect("receiver row");

        let online = ReceiverCheck {
            status: "ONLINE",
            http_status: Some(200),
            latency_ms: Some(42),
            users: Some(3),
            users_max: Some(8),
            ext_api: Some(0),
            bands_hz: None,
            sdr_type: Some("KIWISDR".to_string()),
            error: None,
        };
        assert!(
            record_web_sdr_check(&pool, receiver_id, &online)
                .await
                .expect("record online"),
            "an existing receiver must be updated"
        );

        let (status, users, last_checked_at, last_online_at): ReceiverStateRow = sqlx::query_as(
            "SELECT status, users, last_checked_at, last_online_at
             FROM web_sdr_receivers WHERE id = $1",
        )
        .bind(receiver_id)
        .fetch_one(&pool)
        .await
        .expect("updated receiver");
        assert_eq!(status, "ONLINE");
        assert_eq!(users, Some(3));
        assert!(last_checked_at.is_some());
        assert!(last_online_at.is_some());
        let first_online_at = last_online_at;

        let checks: Vec<CheckRow> = sqlx::query_as(
            "SELECT status, http_status, latency_ms, users, error
                 FROM web_sdr_checks WHERE receiver_id = $1 ORDER BY id",
        )
        .bind(receiver_id)
        .fetch_all(&pool)
        .await
        .expect("check history");
        assert_eq!(
            checks,
            vec![("ONLINE".to_string(), Some(200), Some(42), Some(3), None)]
        );

        // A later failure appends history, clears users, and keeps the last
        // online timestamp.
        let offline = ReceiverCheck {
            status: "OFFLINE",
            http_status: Some(503),
            latency_ms: Some(10),
            users: None,
            users_max: None,
            ext_api: None,
            bands_hz: None,
            sdr_type: Some("WEBSDR".to_string()),
            error: Some("HTTP 503".to_string()),
        };
        assert!(
            record_web_sdr_check(&pool, receiver_id, &offline)
                .await
                .expect("record offline")
        );

        let (status, users, last_online_at): (String, Option<i32>, Option<DateTime<Utc>>) =
            sqlx::query_as(
                "SELECT status, users, last_online_at
                 FROM web_sdr_receivers WHERE id = $1",
            )
            .bind(receiver_id)
            .fetch_one(&pool)
            .await
            .expect("offline receiver");
        assert_eq!(status, "OFFLINE");
        assert_eq!(users, None);
        assert_eq!(last_online_at, first_online_at);

        let checks: Vec<(String, Option<i32>, Option<String>)> = sqlx::query_as(
            "SELECT status, http_status, error
             FROM web_sdr_checks WHERE receiver_id = $1 ORDER BY id",
        )
        .bind(receiver_id)
        .fetch_all(&pool)
        .await
        .expect("check history after failure");
        assert_eq!(
            checks,
            vec![
                ("ONLINE".to_string(), Some(200), None),
                (
                    "OFFLINE".to_string(),
                    Some(503),
                    Some("HTTP 503".to_string())
                ),
            ]
        );

        // A receiver deleted while its check was in flight is not an error and
        // must not leave an orphan history row.
        assert!(
            !record_web_sdr_check(&pool, Uuid::new_v4(), &online)
                .await
                .expect("missing receiver"),
            "a deleted receiver must not be recorded"
        );
    }
}
