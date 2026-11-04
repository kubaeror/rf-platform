//! Rebuilds the derived state-history read models from `station_history`.
//!
//! The ingestor records one `station_history` row per station change with the
//! full station payload in `after`. The state-history tables normally get one
//! row per trigger firing, but a database restored from a backup, a schema
//! upgrade that adds a trigger, or a bug can leave them incomplete. This
//! module rebuilds them from the durable change log.
//!
//! The rebuild is a derived read-model operation: truncate the three state
//! tables, replay every station history row ordered by `(snapshot_date, id)`,
//! then record the current network sites. It runs in one transaction so a
//! failure leaves the previous state history intact.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::ApiError;

/// Rows written by a successful state-history backfill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackfillCounts {
    pub stations: u64,
    pub channels: u64,
    pub network_sites: u64,
}

/// Rebuilds `station_state_history`, `station_channel_state_history`, and
/// `network_site_state_history` from the change log.
pub async fn backfill_state_history(pool: &PgPool) -> Result<BackfillCounts, ApiError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(db_error("starting the backfill transaction"))?;

    match backfill_in_transaction(&mut tx).await {
        Ok(counts) => {
            tx.commit()
                .await
                .map_err(db_error("committing the state history backfill"))?;
            Ok(counts)
        }
        Err(error) => {
            if let Err(rollback_error) = tx.rollback().await {
                tracing::error!(%rollback_error, "state history backfill rollback failed");
            }
            Err(error)
        }
    }
}

/// Cursor row advanced after the channel history is rebuilt.
const CHANNEL_STREAM: &str = "station_channel_state_history";

async fn backfill_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<BackfillCounts, ApiError> {
    // The matcher locks this row before reading `station_channel_state_history`.
    // Take the same lock before `TRUNCATE` so both transactions acquire locks
    // in the same order. Without it the matcher can hold the row lock and wait
    // for the table's ACCESS SHARE lock while the backfill holds ACCESS
    // EXCLUSIVE and waits for the row lock, which deadlocks.
    sqlx::query(
        "INSERT INTO alert_scan_state (stream, last_id) VALUES ($1, 0) \
         ON CONFLICT (stream) DO NOTHING",
    )
    .bind(CHANNEL_STREAM)
    .execute(&mut **tx)
    .await
    .map_err(db_error("creating the channel scan state"))?;
    sqlx::query("SELECT last_id FROM alert_scan_state WHERE stream = $1 FOR UPDATE")
        .bind(CHANNEL_STREAM)
        .execute(&mut **tx)
        .await
        .map_err(db_error("locking the channel scan state"))?;

    sqlx::query(
        "TRUNCATE station_state_history, station_channel_state_history, \
         network_site_state_history",
    )
    .execute(&mut **tx)
    .await
    .map_err(db_error("truncating the state history tables"))?;

    let operators: HashMap<String, i32> =
        sqlx::query_as::<_, (String, i32)>("SELECT name, id FROM operators")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_error("reading operators"))?
            .into_iter()
            .collect();

    let mut counts = BackfillCounts {
        stations: 0,
        channels: 0,
        network_sites: 0,
    };

    // Read one history row at a time instead of buffering the whole change log.
    // `station_history` can be large, and the backfill holds the state-table
    // locks for the whole transaction.
    let mut cursor: Option<(NaiveDate, i64)> = None;
    loop {
        let row: Option<(i64, Uuid, NaiveDate, String)> = sqlx::query_as(
            "SELECT id, station_id, snapshot_date, after::text \
             FROM station_history \
             WHERE $1::date IS NULL \
                OR (snapshot_date, id) > ($1::date, $2::bigint) \
             ORDER BY snapshot_date, id \
             LIMIT 1",
        )
        .bind(cursor.map(|(snapshot_date, _)| snapshot_date))
        .bind(cursor.map(|(_, history_id)| history_id))
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error("reading station history"))?;

        let Some((history_id, station_id, snapshot_date, after_text)) = row else {
            break;
        };
        cursor = Some((snapshot_date, history_id));

        let after: Value = serde_json::from_str(&after_text).map_err(|error| {
            tracing::error!(
                %error,
                %station_id,
                %snapshot_date,
                "station history payload is not valid JSON"
            );
            invalid_payload()
        })?;
        if !after.is_object() {
            tracing::error!(
                %station_id,
                %snapshot_date,
                "station history payload is not a JSON object"
            );
            return Err(invalid_payload());
        }

        let operator_id = after
            .get("operator_name")
            .and_then(Value::as_str)
            .and_then(|name| operators.get(name).copied());

        sqlx::query(INSERT_STATION_STATE)
            .bind(station_id)
            .bind(snapshot_date)
            .bind(&after)
            .bind(operator_id)
            .execute(&mut **tx)
            .await
            .map_err(db_error("inserting a station state row"))?;
        counts.stations += 1;

        // Absent and explicit-null channels are tolerated for older payloads;
        // any other non-array shape is a corrupt payload, not an empty station.
        let channels: &[Value] = match after.get("channels") {
            None | Some(Value::Null) => &[],
            Some(Value::Array(channels)) => channels,
            Some(_) => {
                tracing::error!(
                    %station_id,
                    %snapshot_date,
                    "station history channels payload is not an array"
                );
                return Err(invalid_payload());
            }
        };

        for channel in channels {
            if !channel.is_object() {
                tracing::error!(
                    %station_id,
                    %snapshot_date,
                    "station history channel payload is not a JSON object"
                );
                return Err(invalid_payload());
            }

            sqlx::query(INSERT_CHANNEL_STATE)
                .bind(station_id)
                .bind(snapshot_date)
                .bind(channel)
                .execute(&mut **tx)
                .await
                .map_err(db_error("inserting a channel state row"))?;
            counts.channels += 1;
        }
    }

    let sites = sqlx::query(INSERT_NETWORK_SITE_STATE)
        .execute(&mut **tx)
        .await
        .map_err(db_error("inserting network site state rows"))?;
    counts.network_sites = sites.rows_affected();

    // `TRUNCATE` does not reset the identity sequence, so the rebuilt channel
    // rows continue above the matcher's old cursor. Move the cursor past every
    // rebuilt row in the same transaction; otherwise the next matcher pass
    // would replay the whole channel history as new alerts. The row was
    // created and locked before the truncate, so a plain update is enough.
    sqlx::query(
        "UPDATE alert_scan_state \
         SET last_id = (SELECT COALESCE(MAX(id), 0) FROM station_channel_state_history), \
             updated_at = now() \
         WHERE stream = $1",
    )
    .bind(CHANNEL_STREAM)
    .execute(&mut **tx)
    .await
    .map_err(db_error("resetting the channel scan state"))?;

    Ok(counts)
}

/// The fixed error returned for malformed `station_history.after` payloads.
fn invalid_payload() -> ApiError {
    ApiError::internal("state history backfill failed: invalid station history payload")
}

/// Builds a sanitized error mapper: the database error is logged, but the
/// returned message only names the failed step and never includes the SQL or
/// connection details.
fn db_error(context: &'static str) -> impl FnOnce(sqlx::Error) -> ApiError {
    move |error| {
        tracing::error!(%error, context, "state history backfill database error");
        ApiError::internal(format!("state history backfill failed while {context}"))
    }
}

// Older `station_history.after` payloads predate the provenance and
// first/last-seen fields. `->>` yields NULL for an absent key, so those rows
// backfill the metadata columns as NULL instead of failing.
const INSERT_STATION_STATE: &str = "\
INSERT INTO station_state_history (\
    station_id, snapshot_date, business_key, source_type, source_record_id, \
    permit_number, permit_status, operator_id, station_name, station_kind, \
    network_type, location, location_name, location_precision, teryt_code, \
    coverage_radius_km, point_b_location, link_group_key, link_length_km, \
    link_bearing_deg, callsign, status, valid_from, valid_to, \
    first_seen_snapshot, last_seen_snapshot, last_confirmed_at, data_quality, \
    occurrence_count, source_dataset, source_file, source_url, source_license, \
    retrieved_at\
) VALUES (\
    $1, $2, \
    $3::jsonb->>'business_key', \
    $3::jsonb->>'source_type', \
    $3::jsonb->>'source_record_id', \
    $3::jsonb->>'permit_number', \
    $3::jsonb->>'permit_status', \
    $4, \
    $3::jsonb->>'station_name', \
    $3::jsonb->>'station_kind', \
    $3::jsonb->>'network_type', \
    CASE \
        WHEN ($3::jsonb->'location'->>'lat') IS NULL \
          OR ($3::jsonb->'location'->>'lon') IS NULL \
        THEN NULL \
        ELSE ST_SetSRID(ST_MakePoint(\
            ($3::jsonb->'location'->>'lon')::float8, \
            ($3::jsonb->'location'->>'lat')::float8\
        ), 4326)::geography \
    END, \
    $3::jsonb->>'location_name', \
    COALESCE($3::jsonb->>'location_precision', 'UNKNOWN')::location_precision, \
    $3::jsonb->>'teryt_code', \
    ($3::jsonb->>'coverage_radius_km')::numeric, \
    CASE \
        WHEN ($3::jsonb->'point_b_location'->>'lat') IS NULL \
          OR ($3::jsonb->'point_b_location'->>'lon') IS NULL \
        THEN NULL \
        ELSE ST_SetSRID(ST_MakePoint(\
            ($3::jsonb->'point_b_location'->>'lon')::float8, \
            ($3::jsonb->'point_b_location'->>'lat')::float8\
        ), 4326)::geography \
    END, \
    $3::jsonb->>'link_group_key', \
    ($3::jsonb->>'link_length_km')::numeric, \
    ($3::jsonb->>'link_bearing_deg')::numeric, \
    $3::jsonb->>'callsign', \
    COALESCE($3::jsonb->>'status', 'ACTIVE')::station_status, \
    ($3::jsonb->>'valid_from')::date, \
    ($3::jsonb->>'valid_to')::date, \
    ($3::jsonb->>'first_seen_snapshot')::date, \
    ($3::jsonb->>'last_seen_snapshot')::date, \
    ($3::jsonb->>'last_confirmed_at')::timestamptz, \
    COALESCE($3::jsonb->>'data_quality', 'UNKNOWN')::data_quality, \
    COALESCE(($3::jsonb->>'occurrence_count')::int, 1), \
    $3::jsonb->>'source_dataset', \
    $3::jsonb->>'source_file', \
    $3::jsonb->>'source_url', \
    $3::jsonb->>'source_license', \
    ($3::jsonb->>'retrieved_at')::timestamptz\
)";

const INSERT_CHANNEL_STATE: &str = "\
INSERT INTO station_channel_state_history (\
    station_id, snapshot_date, channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, \
    emission_code, modulation, is_digital, modulation_source, erp_dbw, erp_watts, \
    eirp_dbm, antenna_height_agl, azimuth_deg, elevation_deg, antenna_gain_db, \
    polarization, channel_role, status, valid_from, valid_to, last_seen_snapshot\
) VALUES (\
    $1, $2, \
    $3::jsonb->>'channel_key', \
    ($3::jsonb->>'freq_tx_hz')::bigint, \
    ($3::jsonb->>'freq_rx_hz')::bigint, \
    ($3::jsonb->>'bandwidth_hz')::int, \
    $3::jsonb->>'emission_code', \
    COALESCE($3::jsonb->>'modulation', 'UNKNOWN'), \
    ($3::jsonb->>'is_digital')::boolean, \
    COALESCE($3::jsonb->>'modulation_source', 'NONE'), \
    ($3::jsonb->>'erp_dbw')::numeric, \
    ($3::jsonb->>'erp_watts')::numeric, \
    ($3::jsonb->>'eirp_dbm')::numeric, \
    ($3::jsonb->>'antenna_height_agl')::numeric, \
    ($3::jsonb->>'azimuth_deg')::numeric, \
    ($3::jsonb->>'elevation_deg')::numeric, \
    ($3::jsonb->>'antenna_gain_db')::numeric, \
    $3::jsonb->>'polarization', \
    COALESCE($3::jsonb->>'channel_role', 'TX'), \
    COALESCE($3::jsonb->>'status', 'ACTIVE')::station_status, \
    ($3::jsonb->>'valid_from')::date, \
    ($3::jsonb->>'valid_to')::date, \
    ($3::jsonb->>'last_seen_snapshot')::date\
)";

const INSERT_NETWORK_SITE_STATE: &str = "\
INSERT INTO network_site_state_history (\
    site_id, snapshot_date, business_key, source_type, source_record_id, \
    permit_number, operator_id, network_type, band_min_hz, band_max_hz, center_hz, \
    site_ref, location, location_name, teryt_code, status, valid_from, valid_to, \
    last_seen_snapshot, source_dataset, source_file, source_url, source_license, \
    retrieved_at\
) \
SELECT \
    id, COALESCE(last_seen_snapshot, CURRENT_DATE), business_key, source_type, \
    source_record_id, permit_number, operator_id, network_type, band_min_hz, \
    band_max_hz, center_hz, site_ref, location, location_name, teryt_code, status, \
    valid_from, valid_to, last_seen_snapshot, source_dataset, source_file, \
    source_url, source_license, retrieved_at \
FROM network_sites \
ORDER BY id";
