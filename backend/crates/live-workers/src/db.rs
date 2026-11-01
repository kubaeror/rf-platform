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

use chrono::{DateTime, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::RunStats;

/// A WGS84 point.
///
/// The live workers deliberately do not depend on the API crate's geo types.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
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
                let id: Uuid = sqlx::query_scalar(INSERT_SQL)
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
                    .fetch_one(&mut *tx)
                    .await?;

                insert_history(&mut tx, id, draft, observed_at, "NEW").await?;
                changed += 1;
            }
            Some((id, existing_hash, _)) if existing_hash != draft.row_hash => {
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
                    .execute(&mut *tx)
                    .await?;

                insert_history(&mut tx, id, draft, observed_at, "CHANGED").await?;
                changed += 1;
            }
            Some((id, _, existing_status)) if existing_status != draft.status => {
                sqlx::query(UPDATE_STATUS_SQL)
                    .bind(id)
                    .bind(draft.status)
                    .bind(draft.last_seen_at)
                    .execute(&mut *tx)
                    .await?;

                insert_history(&mut tx, id, draft, observed_at, "STATUS").await?;
                changed += 1;
            }
            Some((id, _, _)) => {
                sqlx::query(UPDATE_SEEN_SQL)
                    .bind(id)
                    .bind(draft.last_seen_at)
                    .execute(&mut *tx)
                    .await?;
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

/// Compute the row hash for a draft.
///
/// The hash covers the normalized typed fields and excludes `last_seen_at`,
/// `status`, and `raw`: status is derived from the source timestamp, so
/// including it would turn a status-only transition into a content change and
/// hide the `STATUS` history kind. Source types share this contract.
pub fn repeater_row_hash(draft: &RepeaterDraft) -> String {
    let fields = [
        Some(draft.source_type.to_string()),
        Some(draft.source_id.clone()),
        draft.callsign.clone(),
        draft.name.clone(),
        Some(draft.repeater_kind.to_string()),
        draft
            .location
            .map(|point| format!("{:.6},{:.6}", point.lat, point.lon)),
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

        // Content change: CHANGED and last_changed_at is set.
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
        assert!(last_changed_at.is_some());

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

        // Status-only change: STATUS, and the row hash stays the same.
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
}
