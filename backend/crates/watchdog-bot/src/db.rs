//! Database loading, event construction, and alert insertion.
//!
//! The matcher owns four history streams. For each stream it advances an
//! `alert_scan_state` cursor in the same transaction that inserts the matched
//! alerts, so a crash can never acknowledge rows whose alerts were not
//! written.

use anyhow::Context;
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::config::Config;
use crate::matcher::{
    AlertCandidate, ChannelFields, EventKind, GeoPoint, WatchdogRow, bts_deep_link,
    channel_event_kind, format_frequency, json_location, json_string, match_method_label,
    match_state_label, modulation_label, operator_label, repeater_deep_link, repeater_event_kind,
    station_deep_link, station_event_kind, status_label,
};

/// Rows read per matcher batch. One transaction covers one batch.
const BATCH_SIZE: i64 = 500;

/// Cursor name for `station_history`.
pub const STATION_STREAM: &str = "station_history";
/// Cursor name for `station_channel_state_history`.
pub const CHANNEL_STREAM: &str = "station_channel_state_history";
/// Cursor name for `live_repeater_history`.
pub const REPEATER_STREAM: &str = "live_repeater_history";
/// Cursor name for `bts_site_events`.
pub const BTS_STREAM: &str = "bts_site_events";

const STATION_BATCH_SQL: &str = r"
SELECT id, station_id, action::text AS action, snapshot_date, after
FROM station_history
WHERE id > $1
ORDER BY id
LIMIT $2
";

const CHANNEL_BATCH_SQL: &str = r"
SELECT h.id,
       h.station_id,
       btrim(h.channel_key::text) AS channel_key,
       h.snapshot_date,
       h.freq_tx_hz,
       h.freq_rx_hz,
       h.status::text AS status,
       h.erp_dbw::double precision AS erp_dbw,
       h.modulation,
       h.channel_role,
       p.id AS prev_id,
       p.freq_tx_hz AS prev_freq_tx_hz,
       p.freq_rx_hz AS prev_freq_rx_hz,
       p.status::text AS prev_status,
       p.erp_dbw::double precision AS prev_erp_dbw,
       p.modulation AS prev_modulation,
       p.channel_role AS prev_channel_role,
       s.station_name,
       s.callsign,
       s.teryt_code AS station_teryt_code,
       ST_Y(s.location::geometry) AS station_lat,
       ST_X(s.location::geometry) AS station_lon,
       EXISTS (
           SELECT 1
           FROM station_history sh
           WHERE sh.station_id = h.station_id
             AND sh.snapshot_date = h.snapshot_date
             AND sh.action = 'EXPIRED'
       ) AS station_expired
FROM station_channel_state_history h
LEFT JOIN LATERAL (
    SELECT previous.*
    FROM station_channel_state_history previous
    WHERE previous.station_id = h.station_id
      AND previous.channel_key = h.channel_key
      AND previous.id < h.id
    ORDER BY previous.id DESC
    LIMIT 1
) p ON true
LEFT JOIN stations s ON s.id = h.station_id
WHERE h.id > $1
ORDER BY h.id
LIMIT $2
";

const REPEATER_BATCH_SQL: &str = r"
SELECT h.id,
       h.repeater_id,
       h.source_type,
       h.source_id,
       h.observed_at,
       h.status,
       h.change_kind,
       h.freq_tx_hz,
       h.freq_rx_hz,
       h.mode,
       r.callsign,
       r.name,
       r.location_name,
       r.freq_tx_hz AS current_freq_tx_hz,
       ST_Y(r.location::geometry) AS current_lat,
       ST_X(r.location::geometry) AS current_lon
FROM live_repeater_history h
LEFT JOIN live_repeaters r ON r.id = h.repeater_id
WHERE h.id > $1
ORDER BY h.id
LIMIT $2
";

const BTS_BATCH_SQL: &str = r"
SELECT id, event_type, site_key, operator_key, match_state, confidence,
       match_method,
       ST_Y(location::geometry) AS lat,
       ST_X(location::geometry) AS lon,
       summary
FROM bts_site_events
WHERE id > $1
ORDER BY id
LIMIT $2
";

const WATCHDOG_SQL: &str = r"
SELECT id,
       user_id,
       name,
       channel_type,
       target_endpoint,
       ST_Y(center_point::geometry) AS center_lat,
       ST_X(center_point::geometry) AS center_lon,
       radius_meters,
       teryt_code,
       station_id,
       bts_site_key,
       satellite_norad_id,
       freq_min_hz,
       freq_max_hz,
       event_types,
       is_active,
       quiet_hours_start_min,
       quiet_hours_end_min,
       quiet_hours_timezone,
       digest_enabled,
       digest_hour,
       last_digest_at
FROM watchdogs
WHERE is_active
  AND user_id IS NOT NULL
ORDER BY id
";

const INSERT_ALERT_SQL: &str = r"
INSERT INTO alert_events
    (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
     payload, dedupe_key)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
ON CONFLICT (watchdog_id, dedupe_key) DO NOTHING
RETURNING id
";

/// Run one matcher pass over every history stream and return the number of
/// alert events inserted.
pub async fn run_matcher(pool: &PgPool, config: &Config) -> anyhow::Result<usize> {
    let stations = process_station_history(pool, config)
        .await
        .context("matching station history")?;
    let channels = process_channel_history(pool, config)
        .await
        .context("matching channel history")?;
    let repeaters = process_repeater_history(pool, config)
        .await
        .context("matching live repeater history")?;
    let bts = process_bts_events(pool, config)
        .await
        .context("matching BTS site events")?;
    Ok(stations + channels + repeaters + bts)
}

#[derive(Debug, sqlx::FromRow)]
struct StationHistoryRow {
    id: i64,
    station_id: Uuid,
    action: String,
    snapshot_date: NaiveDate,
    after: Value,
}

#[derive(Debug, sqlx::FromRow)]
struct ChannelHistoryRow {
    id: i64,
    station_id: Uuid,
    channel_key: String,
    snapshot_date: NaiveDate,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    status: String,
    erp_dbw: Option<f64>,
    modulation: String,
    channel_role: String,
    prev_id: Option<i64>,
    prev_freq_tx_hz: Option<i64>,
    prev_freq_rx_hz: Option<i64>,
    prev_status: Option<String>,
    prev_erp_dbw: Option<f64>,
    prev_modulation: Option<String>,
    prev_channel_role: Option<String>,
    station_name: Option<String>,
    callsign: Option<String>,
    station_teryt_code: Option<String>,
    station_lat: Option<f64>,
    station_lon: Option<f64>,
    station_expired: bool,
}

#[derive(Debug, sqlx::FromRow)]
struct RepeaterHistoryRow {
    id: i64,
    repeater_id: Uuid,
    source_type: String,
    source_id: String,
    observed_at: DateTime<Utc>,
    status: String,
    change_kind: String,
    freq_tx_hz: Option<i64>,
    freq_rx_hz: Option<i64>,
    mode: Option<String>,
    callsign: Option<String>,
    name: Option<String>,
    location_name: Option<String>,
    current_freq_tx_hz: Option<i64>,
    current_lat: Option<f64>,
    current_lon: Option<f64>,
}

#[derive(Debug, sqlx::FromRow)]
struct BtsEventRow {
    id: i64,
    event_type: String,
    site_key: String,
    operator_key: String,
    match_state: String,
    confidence: i16,
    match_method: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    summary: Value,
}

#[derive(sqlx::FromRow)]
struct WatchdogDbRow {
    id: Uuid,
    user_id: Option<Uuid>,
    name: String,
    channel_type: String,
    target_endpoint: String,
    center_lat: Option<f64>,
    center_lon: Option<f64>,
    radius_meters: Option<i32>,
    teryt_code: Option<String>,
    station_id: Option<Uuid>,
    bts_site_key: Option<String>,
    satellite_norad_id: Option<i64>,
    freq_min_hz: Option<i64>,
    freq_max_hz: Option<i64>,
    event_types: Vec<String>,
    is_active: bool,
    quiet_hours_start_min: Option<i16>,
    quiet_hours_end_min: Option<i16>,
    quiet_hours_timezone: String,
    digest_enabled: bool,
    digest_hour: i16,
    last_digest_at: Option<DateTime<Utc>>,
}

impl std::fmt::Debug for WatchdogDbRow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchdogDbRow")
            .field("id", &self.id)
            .field("user_id", &self.user_id)
            .field("name", &self.name)
            .field("channel_type", &self.channel_type)
            .field("target_endpoint", &"<redacted>")
            .field("center_lat", &self.center_lat)
            .field("center_lon", &self.center_lon)
            .field("radius_meters", &self.radius_meters)
            .field("teryt_code", &self.teryt_code)
            .field("station_id", &self.station_id)
            .field("bts_site_key", &self.bts_site_key)
            .field("satellite_norad_id", &self.satellite_norad_id)
            .field("freq_min_hz", &self.freq_min_hz)
            .field("freq_max_hz", &self.freq_max_hz)
            .field("event_types", &self.event_types)
            .field("is_active", &self.is_active)
            .finish()
    }
}

impl WatchdogDbRow {
    fn into_watchdog(self) -> WatchdogRow {
        WatchdogRow {
            id: self.id,
            user_id: self.user_id,
            name: self.name,
            channel_type: self.channel_type,
            target_endpoint: self.target_endpoint,
            center: match (self.center_lat, self.center_lon) {
                (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
                _ => None,
            },
            radius_meters: self.radius_meters,
            teryt_code: self.teryt_code,
            station_id: self.station_id,
            bts_site_key: self.bts_site_key,
            satellite_norad_id: self.satellite_norad_id,
            freq_min_hz: self.freq_min_hz,
            freq_max_hz: self.freq_max_hz,
            event_types: self.event_types,
            is_active: self.is_active,
            quiet_hours_start_min: self.quiet_hours_start_min,
            quiet_hours_end_min: self.quiet_hours_end_min,
            quiet_hours_timezone: self.quiet_hours_timezone,
            digest_enabled: self.digest_enabled,
            digest_hour: self.digest_hour,
            last_digest_at: self.last_digest_at,
        }
    }
}

/// Load every active, owned watchdog once for a batch. Event-type filtering
/// happens in memory through [`crate::matcher::matches`], so a batch of history
/// rows no longer issues one watchdog query per candidate event.
async fn load_active_watchdogs(
    tx: &mut Transaction<'_, Postgres>,
) -> anyhow::Result<Vec<WatchdogRow>> {
    let rows: Vec<WatchdogDbRow> = sqlx::query_as(WATCHDOG_SQL)
        .fetch_all(&mut **tx)
        .await
        .context("loading active watchdogs")?;
    Ok(rows.into_iter().map(WatchdogDbRow::into_watchdog).collect())
}

async fn process_station_history(pool: &PgPool, config: &Config) -> anyhow::Result<usize> {
    let mut inserted = 0;

    loop {
        let mut tx = pool.begin().await?;
        let last_id = scan_state_for_update(&mut tx, STATION_STREAM).await?;
        let rows: Vec<StationHistoryRow> = sqlx::query_as(STATION_BATCH_SQL)
            .bind(last_id)
            .bind(BATCH_SIZE)
            .fetch_all(&mut *tx)
            .await
            .context("loading station history")?;

        if rows.is_empty() {
            tx.commit().await?;
            break;
        }

        let watchdogs = load_active_watchdogs(&mut tx).await?;
        for row in &rows {
            if let Some(candidate) = station_candidate(row, config) {
                inserted += insert_matches(&mut tx, &watchdogs, &candidate).await?;
            }
        }

        let max_id = rows.last().map(|row| row.id).expect("batch is non-empty");
        set_scan_state(&mut tx, STATION_STREAM, max_id).await?;
        let full_batch = rows.len() as i64 == BATCH_SIZE;
        tx.commit().await?;

        if !full_batch {
            break;
        }
    }

    Ok(inserted)
}

async fn process_channel_history(pool: &PgPool, config: &Config) -> anyhow::Result<usize> {
    let mut inserted = 0;

    loop {
        let mut tx = pool.begin().await?;
        let last_id = scan_state_for_update(&mut tx, CHANNEL_STREAM).await?;
        let rows: Vec<ChannelHistoryRow> = sqlx::query_as(CHANNEL_BATCH_SQL)
            .bind(last_id)
            .bind(BATCH_SIZE)
            .fetch_all(&mut *tx)
            .await
            .context("loading channel history")?;

        if rows.is_empty() {
            tx.commit().await?;
            break;
        }

        let watchdogs = load_active_watchdogs(&mut tx).await?;
        for row in &rows {
            if let Some(candidate) = channel_candidate(row, config) {
                inserted += insert_matches(&mut tx, &watchdogs, &candidate).await?;
            }
        }

        let max_id = rows.last().map(|row| row.id).expect("batch is non-empty");
        set_scan_state(&mut tx, CHANNEL_STREAM, max_id).await?;
        let full_batch = rows.len() as i64 == BATCH_SIZE;
        tx.commit().await?;

        if !full_batch {
            break;
        }
    }

    Ok(inserted)
}

async fn process_repeater_history(pool: &PgPool, config: &Config) -> anyhow::Result<usize> {
    let mut inserted = 0;

    loop {
        let mut tx = pool.begin().await?;
        let last_id = scan_state_for_update(&mut tx, REPEATER_STREAM).await?;
        let rows: Vec<RepeaterHistoryRow> = sqlx::query_as(REPEATER_BATCH_SQL)
            .bind(last_id)
            .bind(BATCH_SIZE)
            .fetch_all(&mut *tx)
            .await
            .context("loading live repeater history")?;

        if rows.is_empty() {
            tx.commit().await?;
            break;
        }

        let watchdogs = load_active_watchdogs(&mut tx).await?;
        for row in &rows {
            if let Some(candidate) = repeater_candidate(row, config) {
                inserted += insert_matches(&mut tx, &watchdogs, &candidate).await?;
            }
        }

        let max_id = rows.last().map(|row| row.id).expect("batch is non-empty");
        set_scan_state(&mut tx, REPEATER_STREAM, max_id).await?;
        let full_batch = rows.len() as i64 == BATCH_SIZE;
        tx.commit().await?;

        if !full_batch {
            break;
        }
    }

    Ok(inserted)
}

async fn process_bts_events(pool: &PgPool, config: &Config) -> anyhow::Result<usize> {
    if !bts_site_events_table_exists(pool).await? {
        tracing::warn!(
            "bts_site_events is missing; run migration 0044 to enable the BTS watchdog stream"
        );
        return Ok(0);
    }

    let mut inserted = 0;

    loop {
        let mut tx = pool.begin().await?;
        let last_id = scan_state_for_update(&mut tx, BTS_STREAM).await?;
        let rows: Vec<BtsEventRow> = sqlx::query_as(BTS_BATCH_SQL)
            .bind(last_id)
            .bind(BATCH_SIZE)
            .fetch_all(&mut *tx)
            .await
            .context("loading BTS site events")?;

        if rows.is_empty() {
            tx.commit().await?;
            break;
        }

        let watchdogs = load_active_watchdogs(&mut tx).await?;
        for row in &rows {
            if let Some(candidate) = bts_candidate(row, config) {
                inserted += insert_matches(&mut tx, &watchdogs, &candidate).await?;
            }
        }

        let max_id = rows.last().map(|row| row.id).expect("batch is non-empty");
        set_scan_state(&mut tx, BTS_STREAM, max_id).await?;
        let full_batch = rows.len() as i64 == BATCH_SIZE;
        tx.commit().await?;

        if !full_batch {
            break;
        }
    }

    Ok(inserted)
}

/// A watchdog process can start before migration `0044`. `to_regclass` keeps
/// the missing table from aborting the matcher pass.
async fn bts_site_events_table_exists(pool: &PgPool) -> anyhow::Result<bool> {
    sqlx::query_scalar("SELECT to_regclass('public.bts_site_events') IS NOT NULL")
        .fetch_one(pool)
        .await
        .context("checking the BTS site event table")
}

async fn scan_state_for_update(
    tx: &mut Transaction<'_, Postgres>,
    stream: &str,
) -> anyhow::Result<i64> {
    sqlx::query(
        "INSERT INTO alert_scan_state (stream, last_id) VALUES ($1, 0) \
         ON CONFLICT (stream) DO NOTHING",
    )
    .bind(stream)
    .execute(&mut **tx)
    .await
    .with_context(|| format!("creating scan state for {stream}"))?;

    let last_id: i64 =
        sqlx::query_scalar("SELECT last_id FROM alert_scan_state WHERE stream = $1 FOR UPDATE")
            .bind(stream)
            .fetch_one(&mut **tx)
            .await
            .with_context(|| format!("locking scan state for {stream}"))?;
    Ok(last_id)
}

async fn set_scan_state(
    tx: &mut Transaction<'_, Postgres>,
    stream: &str,
    last_id: i64,
) -> anyhow::Result<()> {
    sqlx::query("UPDATE alert_scan_state SET last_id = GREATEST(last_id, $2) WHERE stream = $1")
        .bind(stream)
        .bind(last_id)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("advancing scan state for {stream}"))?;
    Ok(())
}

fn station_candidate(row: &StationHistoryRow, config: &Config) -> Option<AlertCandidate> {
    let event_kind = station_event_kind(&row.action)?;
    let station_name = json_string(&row.after, "station_name");
    let callsign = json_string(&row.after, "callsign");
    let label = entity_label(station_name.as_deref(), callsign.as_deref(), row.station_id);
    let location = json_location(row.after.get("location"));
    let teryt_code = json_string(&row.after, "teryt_code");
    let frequencies = station_frequencies(&row.after);
    let link = station_deep_link(&config.public_base_url, row.station_id);

    let (title, summary) = match event_kind {
        EventKind::StationNew => (
            format!("Nowa stacja: {label}"),
            format!("Stacja {label} została dodana do rejestru."),
        ),
        EventKind::StationChanged => (
            format!("Zmiana stacji: {label}"),
            format!("Dane stacji {label} zostały zaktualizowane."),
        ),
        EventKind::StationExpired => (
            format!("Stacja wygasła: {label}"),
            format!("Stacja {label} wygasła w rejestrze."),
        ),
        _ => return None,
    };
    let details = station_details(callsign.as_deref(), teryt_code.as_deref(), &frequencies);
    let body = join_body(&[summary, details, link.clone()]);

    Some(AlertCandidate {
        event_kind,
        entity_type: "STATION",
        entity_id: row.station_id.to_string(),
        title,
        body,
        payload: json!({
            "station_id": row.station_id,
            "action": row.action,
            "snapshot_date": row.snapshot_date.to_string(),
            "station_name": station_name,
            "callsign": callsign,
            "teryt_code": &teryt_code,
            "frequencies_hz": &frequencies,
            "link": link,
        }),
        location,
        teryt_code,
        station_id: Some(row.station_id),
        frequencies,
        change_id: row.id,
    })
}

fn channel_candidate(row: &ChannelHistoryRow, config: &Config) -> Option<AlertCandidate> {
    let current = ChannelFields {
        freq_tx_hz: row.freq_tx_hz,
        freq_rx_hz: row.freq_rx_hz,
        status: row.status.clone(),
        erp_dbw: row.erp_dbw,
        modulation: row.modulation.clone(),
        channel_role: row.channel_role.clone(),
    };
    let previous = row.prev_id.map(|_| ChannelFields {
        freq_tx_hz: row.prev_freq_tx_hz.unwrap_or_default(),
        freq_rx_hz: row.prev_freq_rx_hz,
        status: row.prev_status.clone().unwrap_or_default(),
        erp_dbw: row.prev_erp_dbw,
        modulation: row.prev_modulation.clone().unwrap_or_default(),
        channel_role: row.prev_channel_role.clone().unwrap_or_default(),
    });
    let event_kind = channel_event_kind(
        row.prev_id.is_none(),
        &current,
        previous.as_ref(),
        row.station_expired,
    )?;

    let label = entity_label(
        row.station_name.as_deref(),
        row.callsign.as_deref(),
        row.station_id,
    );
    let location = match (row.station_lat, row.station_lon) {
        (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
        _ => None,
    };
    let frequencies: Vec<i64> = [Some(row.freq_tx_hz), row.freq_rx_hz]
        .into_iter()
        .flatten()
        .collect();
    let link = station_deep_link(&config.public_base_url, row.station_id);

    let (title, summary) = match event_kind {
        EventKind::ChannelNew => (
            format!("Nowy kanał: {label}"),
            format!(
                "W stacji {label} dodano kanał {}.",
                format_frequency(row.freq_tx_hz)
            ),
        ),
        EventKind::ChannelChanged => (
            format!("Zmiana kanału: {label}"),
            format!(
                "Kanał {} w stacji {label} został zaktualizowany.",
                format_frequency(row.freq_tx_hz)
            ),
        ),
        EventKind::ChannelExpired => (
            format!("Kanał wygasł: {label}"),
            format!(
                "Kanał {} w stacji {label} wygasł.",
                format_frequency(row.freq_tx_hz)
            ),
        ),
        _ => return None,
    };
    let body = join_body(&[summary, channel_details(row), link.clone()]);

    Some(AlertCandidate {
        event_kind,
        entity_type: "CHANNEL",
        entity_id: format!("{}:{}", row.station_id, row.channel_key),
        title,
        body,
        payload: json!({
            "station_id": row.station_id,
            "channel_key": row.channel_key,
            "snapshot_date": row.snapshot_date.to_string(),
            "freq_tx_hz": row.freq_tx_hz,
            "freq_rx_hz": row.freq_rx_hz,
            "status": row.status,
            "modulation": row.modulation,
            "channel_role": row.channel_role,
            "link": link,
        }),
        location,
        teryt_code: row.station_teryt_code.clone(),
        station_id: Some(row.station_id),
        frequencies,
        change_id: row.id,
    })
}

fn repeater_candidate(row: &RepeaterHistoryRow, config: &Config) -> Option<AlertCandidate> {
    let event_kind = repeater_event_kind(&row.change_kind)?;
    let label = row
        .callsign
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            row.name
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| row.source_id.clone());
    let status = row.status.as_str();
    let frequency = row.freq_tx_hz.or(row.current_freq_tx_hz);
    let frequencies: Vec<i64> = frequency.into_iter().collect();
    let location = match (row.current_lat, row.current_lon) {
        (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
        _ => None,
    };
    let link = repeater_deep_link(&config.public_base_url, row.repeater_id);

    let (title, summary) = match event_kind {
        EventKind::RepeaterNew => (
            format!("Nowy przemiennik: {label}"),
            format!("Przemiennik {label} pojawił się w danych live."),
        ),
        EventKind::RepeaterChanged => (
            format!("Zmiana przemiennika: {label}"),
            format!("Dane przemiennika {label} zostały zaktualizowane."),
        ),
        EventKind::RepeaterStatus => (
            format!("Zmiana statusu przemiennika: {label}"),
            format!(
                "Status przemiennika {label} zmienił się na {}.",
                status_label(status)
            ),
        ),
        _ => return None,
    };
    let body = join_body(&[
        summary,
        repeater_details(row, status, frequency),
        link.clone(),
    ]);

    Some(AlertCandidate {
        event_kind,
        entity_type: "REPEATER",
        entity_id: row.repeater_id.to_string(),
        title,
        body,
        payload: json!({
            "repeater_id": row.repeater_id,
            "source_type": row.source_type,
            "source_id": row.source_id,
            "change_kind": row.change_kind,
            "status": status,
            "freq_tx_hz": frequency,
            "freq_rx_hz": row.freq_rx_hz,
            "mode": row.mode,
            "location_name": row.location_name,
            "observed_at": row.observed_at.to_rfc3339(),
            "link": link,
        }),
        location,
        teryt_code: None,
        station_id: None,
        frequencies,
        change_id: row.id,
    })
}

fn bts_candidate(row: &BtsEventRow, config: &Config) -> Option<AlertCandidate> {
    let event_kind = EventKind::from_str(&row.event_type)?;
    if !event_kind.is_bts() {
        return None;
    }

    let (title, summary) = match event_kind {
        EventKind::BtsNew => (
            format!("Nowy BTS: {}", row.site_key),
            "Pojawił się nowy BTS w warstwie pochodnej.",
        ),
        EventKind::BtsChanged => (
            format!("Zmiana BTS: {}", row.site_key),
            "Dane BTS zostały zaktualizowane.",
        ),
        EventKind::BtsMatchChanged => (
            format!("Zmiana dopasowania BTS: {}", row.site_key),
            "Zmienił się stan dopasowania BTS.",
        ),
        EventKind::BtsExpired => (
            format!("BTS wygasł: {}", row.site_key),
            "BTS zniknął z warstwy pochodnej.",
        ),
        _ => return None,
    };

    let details = format!(
        "Operator: {}. Stan dopasowania: {}. Pewność: {}%. Metoda: {}.",
        operator_label(&row.operator_key),
        match_state_label(&row.match_state),
        row.confidence,
        match_method_label(row.match_method.as_deref().unwrap_or_default()),
    );
    let link = bts_deep_link(&config.public_base_url, &row.site_key);
    let body = join_body(&[summary.to_string(), details, link.clone()]);
    let location = match (row.lat, row.lon) {
        (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
        _ => None,
    };
    let previous_site_key = row
        .summary
        .get("previous_site_key")
        .cloned()
        .unwrap_or(Value::Null);

    Some(AlertCandidate {
        event_kind,
        entity_type: "BTS_SITE",
        entity_id: row.site_key.clone(),
        title,
        body,
        payload: json!({
            "site_key": row.site_key,
            "event_type": row.event_type,
            "event_id": row.id,
            "operator_key": row.operator_key,
            "match_state": row.match_state,
            "confidence": row.confidence,
            "match_method": row.match_method,
            "previous_site_key": previous_site_key,
            "link": link,
        }),
        location,
        teryt_code: None,
        station_id: None,
        frequencies: vec![],
        change_id: row.id,
    })
}

async fn insert_matches(
    tx: &mut Transaction<'_, Postgres>,
    watchdogs: &[WatchdogRow],
    candidate: &AlertCandidate,
) -> anyhow::Result<usize> {
    let mut inserted = 0;
    for watchdog in watchdogs {
        if !crate::matcher::matches(watchdog, candidate) {
            continue;
        }

        let dedupe_key = dedupe_key(watchdog, candidate);
        let inserted_id: Option<Uuid> = sqlx::query_scalar(INSERT_ALERT_SQL)
            .bind(watchdog.id)
            .bind(watchdog.user_id)
            .bind(candidate.event_kind.as_str())
            .bind(candidate.entity_type)
            .bind(&candidate.entity_id)
            .bind(&candidate.title)
            .bind(&candidate.body)
            .bind(candidate.payload.clone())
            .bind(&dedupe_key)
            .fetch_optional(&mut **tx)
            .await
            .context("inserting alert event")?;

        if inserted_id.is_some() {
            sqlx::query("UPDATE watchdogs SET last_fired_at = now() WHERE id = $1")
                .bind(watchdog.id)
                .execute(&mut **tx)
                .await
                .context("updating watchdog last_fired_at")?;
            inserted += 1;
        }
    }

    Ok(inserted)
}

fn dedupe_key(watchdog: &WatchdogRow, candidate: &AlertCandidate) -> String {
    let mut hasher = Sha256::new();
    hasher.update(
        format!(
            "{}:{}:{}:{}:{}",
            watchdog.id,
            candidate.event_kind.as_str(),
            candidate.entity_type,
            candidate.entity_id,
            candidate.change_id
        )
        .as_bytes(),
    );
    hex::encode(hasher.finalize())
}

fn entity_label(station_name: Option<&str>, callsign: Option<&str>, id: Uuid) -> String {
    station_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            callsign
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            let simple = id.simple().to_string();
            format!("stacja {}", &simple[..8])
        })
}

fn station_frequencies(after: &Value) -> Vec<i64> {
    after
        .get("channels")
        .and_then(Value::as_array)
        .map(|channels| {
            channels
                .iter()
                .filter_map(|channel| channel.get("freq_tx_hz")?.as_i64())
                .collect()
        })
        .unwrap_or_default()
}

fn station_details(
    callsign: Option<&str>,
    teryt_code: Option<&str>,
    frequencies: &[i64],
) -> String {
    let mut parts = Vec::new();
    if let Some(callsign) = callsign.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(format!("Znak: {callsign}."));
    }
    if let Some(teryt_code) = teryt_code.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(format!("TERYT: {teryt_code}."));
    }
    if !frequencies.is_empty() {
        let rendered: Vec<String> = frequencies
            .iter()
            .take(8)
            .map(|frequency| format_frequency(*frequency))
            .collect();
        parts.push(format!("Częstotliwości: {}.", rendered.join(", ")));
    }
    parts.join(" ")
}

fn channel_details(row: &ChannelHistoryRow) -> String {
    let mut parts = vec![format!("Status: {}.", status_label(&row.status))];
    if let Some(freq_rx_hz) = row.freq_rx_hz {
        parts.push(format!(
            "Częstotliwość RX: {}.",
            format_frequency(freq_rx_hz)
        ));
    }
    if !row.modulation.trim().is_empty() && row.modulation != "UNKNOWN" {
        parts.push(format!("Modulacja: {}.", modulation_label(&row.modulation)));
    }
    parts.join(" ")
}

fn repeater_details(row: &RepeaterHistoryRow, status: &str, frequency: Option<i64>) -> String {
    let mut parts = vec![format!("Źródło: {}.", source_label(&row.source_type))];
    if let Some(frequency) = frequency {
        parts.push(format!("Częstotliwość: {}.", format_frequency(frequency)));
    }
    parts.push(format!("Status: {}.", status_label(status)));
    if let Some(mode) = row.mode.as_deref().filter(|value| !value.is_empty()) {
        parts.push(format!("Tryb: {mode}."));
    }
    if let Some(location_name) = row
        .location_name
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        parts.push(format!("Lokalizacja: {location_name}."));
    }
    parts.join(" ")
}

fn source_label(source_type: &str) -> &'static str {
    match source_type.trim().to_ascii_uppercase().as_str() {
        "BRANDMEISTER" => "BrandMeister",
        "FM_POLAND" => "FM Poland",
        _ => "Live",
    }
}

fn join_body(parts: &[String]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use serde_json::json;
    use sha2::{Digest, Sha256};

    use super::*;

    fn test_config() -> Config {
        Config::from_lookup(|_| None).expect("default config")
    }

    #[test]
    fn dedupe_key_is_sha256_of_watchdog_and_change() {
        let watchdog = WatchdogRow {
            id: Uuid::parse_str("11111111-1111-1111-1111-111111111111").expect("watchdog id"),
            user_id: Some(Uuid::nil()),
            name: "Watchdog".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: "https://discord.com/api/webhooks/1/token".to_string(),
            center: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: false,
            digest_hour: 8,
            last_digest_at: None,
        };
        let candidate = AlertCandidate {
            event_kind: EventKind::StationNew,
            entity_type: "STATION",
            entity_id: "22222222-2222-2222-2222-222222222222".to_string(),
            title: "Nowa stacja".to_string(),
            body: "Treść".to_string(),
            payload: json!({}),
            location: None,
            teryt_code: None,
            station_id: None,
            frequencies: Vec::new(),
            change_id: 42,
        };

        assert_eq!(
            dedupe_key(&watchdog, &candidate),
            "1543a995726ae060c7f51f6d741fb9bdeba12dee5937506b71fd24c325a098d9"
        );
    }

    #[test]
    fn channel_details_localizes_status_and_modulation() {
        let row = ChannelHistoryRow {
            id: 1,
            station_id: Uuid::nil(),
            channel_key: "channel".to_string(),
            snapshot_date: date("2026-01-01"),
            freq_tx_hz: 145_500_000,
            freq_rx_hz: Some(145_100_000),
            status: "ACTIVE".to_string(),
            erp_dbw: None,
            modulation: "FM".to_string(),
            channel_role: "TX".to_string(),
            prev_id: None,
            prev_freq_tx_hz: None,
            prev_freq_rx_hz: None,
            prev_status: None,
            prev_erp_dbw: None,
            prev_modulation: None,
            prev_channel_role: None,
            station_name: None,
            callsign: None,
            station_teryt_code: None,
            station_lat: None,
            station_lon: None,
            station_expired: false,
        };

        let details = channel_details(&row);
        assert!(details.contains("Status: Aktywny."), "{details}");
        assert!(
            details.contains("Modulacja: FM (częstotliwość)."),
            "{details}"
        );
        assert!(
            details.contains("Częstotliwość RX: 145.100 MHz."),
            "{details}"
        );
    }

    #[test]
    fn watchdog_db_row_debug_redacts_target_endpoint() {
        let row = WatchdogDbRow {
            id: Uuid::nil(),
            user_id: Some(Uuid::nil()),
            name: "Watchdog".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: "https://discord.com/api/webhooks/1/secret-token".to_string(),
            center_lat: None,
            center_lon: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: false,
            digest_hour: 8,
            last_digest_at: None,
        };

        let debug = format!("{row:?}");
        assert!(!debug.contains("secret-token"));
        assert!(debug.contains("<redacted>"));
    }

    fn bts_config() -> Config {
        Config::from_lookup(|key| {
            if key == "PUBLIC_BASE_URL" {
                Some("https://rf.example".to_string())
            } else {
                None
            }
        })
        .expect("bts config")
    }

    fn bts_row(event_type: &str) -> BtsEventRow {
        BtsEventRow {
            id: 11,
            event_type: event_type.to_string(),
            site_key: "uke:0123456789abcdef".to_string(),
            operator_key: "orange".to_string(),
            match_state: "MATCHED".to_string(),
            confidence: 90,
            match_method: Some("operator_tech_distance".to_string()),
            lat: Some(52.2297),
            lon: Some(21.0122),
            summary: json!({"previous_site_key": "cell:1"}),
        }
    }

    #[test]
    fn bts_candidate_builds_polish_titles_and_bodies() {
        let config = bts_config();
        for (event_type, title, summary) in [
            (
                "BTS_NEW",
                "Nowy BTS: uke:0123456789abcdef",
                "Pojawił się nowy BTS w warstwie pochodnej.",
            ),
            (
                "BTS_CHANGED",
                "Zmiana BTS: uke:0123456789abcdef",
                "Dane BTS zostały zaktualizowane.",
            ),
            (
                "BTS_MATCH_CHANGED",
                "Zmiana dopasowania BTS: uke:0123456789abcdef",
                "Zmienił się stan dopasowania BTS.",
            ),
            (
                "BTS_EXPIRED",
                "BTS wygasł: uke:0123456789abcdef",
                "BTS zniknął z warstwy pochodnej.",
            ),
        ] {
            let candidate = bts_candidate(&bts_row(event_type), &config).expect("candidate");

            assert_eq!(
                candidate.event_kind,
                EventKind::from_str(event_type).expect("known event type")
            );
            assert_eq!(candidate.title, title);
            assert!(candidate.body.contains(summary), "{}", candidate.body);
            assert!(
                candidate.body.contains("Operator: Orange."),
                "{}",
                candidate.body
            );
            assert!(
                candidate.body.contains("Stan dopasowania: Dopasowany."),
                "{}",
                candidate.body
            );
            assert!(
                candidate.body.contains("Pewność: 90%."),
                "{}",
                candidate.body
            );
            assert!(
                candidate.body.contains("Metoda: odległość i technologia."),
                "{}",
                candidate.body
            );
            assert!(
                candidate
                    .body
                    .contains("https://rf.example/bts?site=uke%3A0123456789abcdef"),
                "{}",
                candidate.body
            );
            assert_eq!(candidate.entity_type, "BTS_SITE");
            assert_eq!(candidate.entity_id, "uke:0123456789abcdef");
            assert!(candidate.frequencies.is_empty());
            assert!(candidate.teryt_code.is_none());
            assert_eq!(candidate.location, Some(warsaw()));
            assert_eq!(candidate.change_id, 11);
        }
    }

    #[test]
    fn bts_candidate_payload_has_exactly_the_contract_keys() {
        let candidate = bts_candidate(&bts_row("BTS_CHANGED"), &bts_config()).expect("candidate");
        let payload = candidate.payload.as_object().expect("payload object");
        let mut keys: Vec<&str> = payload.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "confidence",
                "event_id",
                "event_type",
                "link",
                "match_method",
                "match_state",
                "operator_key",
                "previous_site_key",
                "site_key",
            ]
        );
        assert_eq!(candidate.payload["site_key"], json!("uke:0123456789abcdef"));
        assert_eq!(candidate.payload["event_type"], json!("BTS_CHANGED"));
        assert_eq!(candidate.payload["event_id"], json!(11));
        assert_eq!(candidate.payload["operator_key"], json!("orange"));
        assert_eq!(candidate.payload["match_state"], json!("MATCHED"));
        assert_eq!(candidate.payload["confidence"], json!(90));
        assert_eq!(
            candidate.payload["match_method"],
            json!("operator_tech_distance")
        );
        assert_eq!(candidate.payload["previous_site_key"], json!("cell:1"));
        assert_eq!(
            candidate.payload["link"],
            json!("https://rf.example/bts?site=uke%3A0123456789abcdef")
        );

        let mut row = bts_row("BTS_NEW");
        row.summary = json!({});
        let candidate = bts_candidate(&row, &bts_config()).expect("candidate");
        assert_eq!(candidate.payload["previous_site_key"], Value::Null);
    }

    #[test]
    fn bts_candidate_without_location_has_no_point() {
        let mut row = bts_row("BTS_EXPIRED");
        row.lat = None;
        row.lon = None;
        let candidate = bts_candidate(&row, &bts_config()).expect("candidate");
        assert_eq!(candidate.location, None);

        row.lat = Some(52.2297);
        row.lon = None;
        let candidate = bts_candidate(&row, &bts_config()).expect("candidate");
        assert_eq!(candidate.location, None, "both coordinates are required");
    }

    #[test]
    fn bts_candidate_rejects_unknown_event_types() {
        let config = bts_config();
        assert!(bts_candidate(&bts_row("UNKNOWN"), &config).is_none());
        assert!(bts_candidate(&bts_row("STATION_NEW"), &config).is_none());
    }

    fn warsaw() -> GeoPoint {
        GeoPoint {
            lat: 52.2297,
            lon: 21.0122,
        }
    }

    fn date(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("valid test date")
    }

    fn station_snapshot(
        name: &str,
        point: GeoPoint,
        teryt_code: Option<&str>,
        frequencies: &[i64],
    ) -> Value {
        json!({
            "station_name": name,
            "callsign": "SP5ABC",
            "teryt_code": teryt_code,
            "location": {"lat": point.lat, "lon": point.lon},
            "channels": frequencies
                .iter()
                .map(|frequency| json!({"freq_tx_hz": frequency}))
                .collect::<Vec<_>>(),
        })
    }

    async fn create_user(pool: &PgPool, username: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO users (username, password_hash) VALUES ($1, 'test-hash') RETURNING id",
        )
        .bind(username)
        .fetch_one(pool)
        .await
        .expect("user is created")
    }

    async fn create_station(
        pool: &PgPool,
        name: &str,
        point: GeoPoint,
        teryt_code: Option<&str>,
    ) -> Uuid {
        let key = Uuid::new_v4().simple().to_string().repeat(2);
        sqlx::query_scalar(
            "INSERT INTO stations \
             (business_key, source_type, station_name, station_kind, location, \
              location_precision, teryt_code, row_hash) \
             VALUES ($1, 'UKE', $2, 'FB', \
                     ST_SetSRID(ST_MakePoint($4::double precision, $3::double precision), 4326)::geography, 'EXACT', $5, $1) \
             RETURNING id",
        )
        .bind(&key)
        .bind(name)
        .bind(point.lat)
        .bind(point.lon)
        .bind(teryt_code)
        .fetch_one(pool)
        .await
        .expect("station is created")
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_watchdog(
        pool: &PgPool,
        user_id: Uuid,
        event_types: &[&str],
        center: Option<GeoPoint>,
        radius_meters: Option<i32>,
        teryt_code: Option<&str>,
        freq_min_hz: Option<i64>,
        freq_max_hz: Option<i64>,
    ) -> Uuid {
        create_watchdog_for_target(
            pool,
            user_id,
            event_types,
            center,
            radius_meters,
            teryt_code,
            freq_min_hz,
            freq_max_hz,
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_watchdog_for_target(
        pool: &PgPool,
        user_id: Uuid,
        event_types: &[&str],
        center: Option<GeoPoint>,
        radius_meters: Option<i32>,
        teryt_code: Option<&str>,
        freq_min_hz: Option<i64>,
        freq_max_hz: Option<i64>,
        station_id: Option<Uuid>,
        bts_site_key: Option<&str>,
    ) -> Uuid {
        let event_types: Vec<String> = event_types.iter().map(|value| value.to_string()).collect();
        sqlx::query_scalar(
            "INSERT INTO watchdogs \
             (user_id, name, channel_type, target_endpoint, center_point, radius_meters, \
              teryt_code, freq_min_hz, freq_max_hz, event_types, station_id, bts_site_key) \
             VALUES ($1, 'Test', 'DISCORD_WEBHOOK', \
                     'https://discord.com/api/webhooks/1/token', \
                     CASE WHEN $2::double precision IS NULL OR $3::double precision IS NULL \
                          THEN NULL \
                          ELSE ST_SetSRID(ST_MakePoint($3::double precision, $2::double precision), 4326)::geography \
                     END, \
                     $4, $5, $6, $7, $8, $9, $10) \
             RETURNING id",
        )
        .bind(user_id)
        .bind(center.map(|point| point.lat))
        .bind(center.map(|point| point.lon))
        .bind(radius_meters)
        .bind(teryt_code)
        .bind(freq_min_hz)
        .bind(freq_max_hz)
        .bind(event_types)
        .bind(station_id)
        .bind(bts_site_key)
        .fetch_one(pool)
        .await
        .expect("watchdog is created")
    }

    async fn insert_station_history(
        pool: &PgPool,
        station_id: Uuid,
        action: &str,
        snapshot_date: NaiveDate,
        after: &Value,
    ) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO station_history \
             (station_id, snapshot_date, action, after, diff) \
             VALUES ($1, $2, $3::change_action, $4, '{}'::jsonb) \
             RETURNING id",
        )
        .bind(station_id)
        .bind(snapshot_date)
        .bind(action)
        .bind(after)
        .fetch_one(pool)
        .await
        .expect("station history is inserted")
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_channel_history(
        pool: &PgPool,
        station_id: Uuid,
        snapshot_date: NaiveDate,
        channel_key: &str,
        freq_tx_hz: i64,
        freq_rx_hz: Option<i64>,
        status: &str,
    ) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO station_channel_state_history \
             (station_id, snapshot_date, channel_key, freq_tx_hz, freq_rx_hz, status) \
             VALUES ($1, $2, $3, $4, $5, $6::station_status) \
             RETURNING id",
        )
        .bind(station_id)
        .bind(snapshot_date)
        .bind(channel_key)
        .bind(freq_tx_hz)
        .bind(freq_rx_hz)
        .bind(status)
        .fetch_one(pool)
        .await
        .expect("channel history is inserted")
    }

    async fn create_repeater(
        pool: &PgPool,
        callsign: &str,
        point: GeoPoint,
        freq_tx_hz: i64,
    ) -> (Uuid, String) {
        let source_id = format!("{callsign}-{}", Uuid::new_v4().simple());
        let row_hash = Uuid::new_v4().simple().to_string().repeat(2);
        let id = sqlx::query_scalar(
            "INSERT INTO live_repeaters \
             (source_type, source_id, callsign, repeater_kind, location, freq_tx_hz, \
              status, row_hash) \
             VALUES ('BRANDMEISTER', $1, $2, 'REPEATER', \
                     ST_SetSRID(ST_MakePoint($4::double precision, $3::double precision), 4326)::geography, $5, 'ONLINE', $6) \
             RETURNING id",
        )
        .bind(&source_id)
        .bind(callsign)
        .bind(point.lat)
        .bind(point.lon)
        .bind(freq_tx_hz)
        .bind(&row_hash)
        .fetch_one(pool)
        .await
        .expect("live repeater is created");
        (id, source_id)
    }

    async fn insert_repeater_history(
        pool: &PgPool,
        repeater_id: Uuid,
        source_id: &str,
        change_kind: &str,
        status: &str,
        freq_tx_hz: Option<i64>,
    ) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO live_repeater_history \
             (repeater_id, source_type, source_id, observed_at, status, change_kind, freq_tx_hz) \
             VALUES ($1, 'BRANDMEISTER', $2, now(), $3, $4, $5) \
             RETURNING id",
        )
        .bind(repeater_id)
        .bind(source_id)
        .bind(status)
        .bind(change_kind)
        .bind(freq_tx_hz)
        .fetch_one(pool)
        .await
        .expect("repeater history is inserted")
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_bts_event(
        pool: &PgPool,
        event_type: &str,
        site_key: &str,
        match_state: &str,
        confidence: i16,
        match_method: Option<&str>,
        point: Option<GeoPoint>,
        summary: &Value,
    ) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO bts_site_events \
             (event_type, site_key, operator_key, match_state, confidence, \
              match_method, location, summary) \
             VALUES ($1, $2, 'orange', $3, $4, $5, \
                     CASE WHEN $6::double precision IS NULL OR $7::double precision IS NULL \
                          THEN NULL \
                          ELSE ST_SetSRID(ST_MakePoint($7::double precision, $6::double precision), 4326)::geography \
                     END, \
                     $8) \
             RETURNING id",
        )
        .bind(event_type)
        .bind(site_key)
        .bind(match_state)
        .bind(confidence)
        .bind(match_method)
        .bind(point.map(|point| point.lat))
        .bind(point.map(|point| point.lon))
        .bind(summary)
        .fetch_one(pool)
        .await
        .expect("bts site event is inserted")
    }

    async fn set_scan_state(pool: &PgPool, stream: &str, last_id: i64) {
        sqlx::query("UPDATE alert_scan_state SET last_id = $2 WHERE stream = $1")
            .bind(stream)
            .bind(last_id)
            .execute(pool)
            .await
            .expect("scan state is updated");
    }

    async fn alert_types(pool: &PgPool) -> Vec<String> {
        let mut types: Vec<String> =
            sqlx::query_scalar("SELECT event_type FROM alert_events ORDER BY event_type")
                .fetch_all(pool)
                .await
                .expect("alert types are listed");
        types.sort();
        types
    }

    async fn alert_count(pool: &PgPool) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM alert_events")
            .fetch_one(pool)
            .await
            .expect("alerts are counted")
    }

    async fn last_fired_at(pool: &PgPool, watchdog_id: Uuid) -> Option<DateTime<Utc>> {
        sqlx::query_scalar("SELECT last_fired_at FROM watchdogs WHERE id = $1")
            .bind(watchdog_id)
            .fetch_one(pool)
            .await
            .expect("watchdog is loaded")
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn scan_state_seed_skips_history(pool: PgPool) {
        let user = create_user(&pool, "scan-state").await;
        let station = create_station(&pool, "Alpha", warsaw(), Some("146501")).await;
        create_watchdog(
            &pool,
            user,
            &["STATION_NEW", "STATION_CHANGED"],
            None,
            None,
            None,
            Some(145_000_000),
            Some(146_000_000),
        )
        .await;

        let seeded = insert_station_history(
            &pool,
            station,
            "CREATED",
            date("2026-01-01"),
            &station_snapshot("Alpha", warsaw(), Some("146501"), &[145_500_000]),
        )
        .await;
        set_scan_state(&pool, STATION_STREAM, seeded).await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 0, "the seeded cursor must skip old history");
        assert_eq!(alert_count(&pool).await, 0);

        insert_station_history(
            &pool,
            station,
            "MODIFIED",
            date("2026-01-02"),
            &station_snapshot("Alpha", warsaw(), Some("146501"), &[145_500_000]),
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 1);
        assert_eq!(alert_types(&pool).await, vec!["STATION_CHANGED"]);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn channel_new_requires_no_earlier_row(pool: PgPool) {
        let user = create_user(&pool, "channel-new").await;
        let station = create_station(&pool, "Bravo", warsaw(), Some("146501")).await;
        create_watchdog(
            &pool,
            user,
            &["CHANNEL_NEW", "CHANNEL_CHANGED"],
            None,
            None,
            None,
            Some(145_000_000),
            Some(146_000_000),
        )
        .await;

        let first_key = "a".repeat(64);
        let second_key = "b".repeat(64);
        let first = insert_channel_history(
            &pool,
            station,
            date("2026-01-01"),
            &first_key,
            145_000_000,
            None,
            "ACTIVE",
        )
        .await;
        set_scan_state(&pool, CHANNEL_STREAM, first).await;

        insert_channel_history(
            &pool,
            station,
            date("2026-01-02"),
            &first_key,
            145_100_000,
            None,
            "ACTIVE",
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 1, "an existing channel is not new");
        assert_eq!(alert_types(&pool).await, vec!["CHANNEL_CHANGED"]);

        insert_channel_history(
            &pool,
            station,
            date("2026-01-03"),
            &second_key,
            145_500_000,
            None,
            "ACTIVE",
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 1, "a channel with no earlier row is new");
        assert_eq!(
            alert_types(&pool).await,
            vec!["CHANNEL_CHANGED", "CHANNEL_NEW"]
        );

        insert_channel_history(
            &pool,
            station,
            date("2026-01-04"),
            &second_key,
            145_500_000,
            None,
            "ACTIVE",
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 0, "identical channel rows are skipped");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn station_expiry_suppresses_channel_expiry_flood(pool: PgPool) {
        let user = create_user(&pool, "expiry").await;
        let station = create_station(&pool, "Charlie", warsaw(), Some("146501")).await;
        create_watchdog(
            &pool,
            user,
            &["STATION_EXPIRED", "CHANNEL_EXPIRED"],
            None,
            None,
            None,
            Some(145_000_000),
            Some(146_000_000),
        )
        .await;

        let expired_on = date("2026-02-01");
        insert_station_history(
            &pool,
            station,
            "EXPIRED",
            expired_on,
            &station_snapshot("Charlie", warsaw(), Some("146501"), &[145_500_000]),
        )
        .await;
        insert_channel_history(
            &pool,
            station,
            expired_on,
            &"c".repeat(64),
            145_500_000,
            None,
            "EXPIRED",
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(
            inserted, 1,
            "channel expiry caused by station expiry is muted"
        );
        assert_eq!(alert_types(&pool).await, vec!["STATION_EXPIRED"]);

        insert_channel_history(
            &pool,
            station,
            date("2026-02-02"),
            &"d".repeat(64),
            145_600_000,
            None,
            "EXPIRED",
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 1, "an independent channel expiry still alerts");
        assert_eq!(
            alert_types(&pool).await,
            vec!["CHANNEL_EXPIRED", "STATION_EXPIRED"]
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn repeater_new_uses_change_kind(pool: PgPool) {
        let user = create_user(&pool, "repeater").await;
        let (repeater, source_id) = create_repeater(&pool, "SP5ABC", warsaw(), 439_000_000).await;
        create_watchdog(
            &pool,
            user,
            &["REPEATER_NEW", "REPEATER_CHANGED", "REPEATER_STATUS"],
            None,
            None,
            None,
            Some(430_000_000),
            Some(440_000_000),
        )
        .await;

        insert_repeater_history(
            &pool,
            repeater,
            &source_id,
            "NEW",
            "ONLINE",
            Some(439_000_000),
        )
        .await;
        insert_repeater_history(
            &pool,
            repeater,
            &source_id,
            "CHANGED",
            "ONLINE",
            Some(439_100_000),
        )
        .await;
        insert_repeater_history(
            &pool,
            repeater,
            &source_id,
            "STATUS",
            "OFFLINE",
            Some(439_100_000),
        )
        .await;
        insert_repeater_history(
            &pool,
            repeater,
            &source_id,
            "OFFLINE",
            "OFFLINE",
            Some(439_100_000),
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 4);
        assert_eq!(
            alert_types(&pool).await,
            vec![
                "REPEATER_CHANGED",
                "REPEATER_NEW",
                "REPEATER_STATUS",
                "REPEATER_STATUS"
            ]
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn repeater_event_uses_history_values_not_current_live_state(pool: PgPool) {
        let user = create_user(&pool, "repeater-history").await;
        let (repeater, source_id) = create_repeater(&pool, "SP5XYZ", warsaw(), 439_500_000).await;

        // The live row has moved on since the event was recorded. The alert
        // must describe the history row, not this newer state.
        sqlx::query("UPDATE live_repeaters SET status = 'OFFLINE', freq_tx_hz = $2 WHERE id = $1")
            .bind(repeater)
            .bind(439_500_000_i64)
            .execute(&pool)
            .await
            .expect("live repeater is updated");

        create_watchdog(
            &pool,
            user,
            &["REPEATER_NEW"],
            None,
            None,
            None,
            Some(438_900_000),
            Some(439_100_000),
        )
        .await;

        insert_repeater_history(
            &pool,
            repeater,
            &source_id,
            "NEW",
            "ONLINE",
            Some(439_000_000),
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(
            inserted, 1,
            "the frequency filter must match the history event value"
        );

        let (body, payload): (String, Value) = sqlx::query_as(
            "SELECT body, payload FROM alert_events WHERE event_type = 'REPEATER_NEW'",
        )
        .fetch_one(&pool)
        .await
        .expect("alert is loaded");

        assert!(
            body.contains("439.000 MHz"),
            "body must use the history frequency: {body}"
        );
        assert!(
            !body.contains("439.500 MHz"),
            "body must not use the current live frequency: {body}"
        );
        assert!(
            body.contains("Status: Online."),
            "body must use the history status: {body}"
        );
        assert!(
            !body.contains("Status: Offline."),
            "body must not use the current live status: {body}"
        );
        assert_eq!(payload["status"], json!("ONLINE"));
        assert_eq!(payload["freq_tx_hz"], json!(439_000_000));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn matcher_inserts_one_event_per_watchdog_and_dedupes(pool: PgPool) {
        let user = create_user(&pool, "dedupe").await;
        let station = create_station(&pool, "Delta", warsaw(), Some("146501")).await;
        let first = create_watchdog(
            &pool,
            user,
            &["STATION_NEW"],
            None,
            None,
            None,
            Some(145_000_000),
            Some(146_000_000),
        )
        .await;
        let second = create_watchdog(
            &pool,
            user,
            &["STATION_NEW"],
            None,
            None,
            None,
            Some(145_000_000),
            Some(146_000_000),
        )
        .await;
        create_watchdog(
            &pool,
            user,
            &["STATION_NEW"],
            None,
            None,
            None,
            Some(430_000_000),
            Some(440_000_000),
        )
        .await;

        let change_id = insert_station_history(
            &pool,
            station,
            "CREATED",
            date("2026-03-01"),
            &station_snapshot("Delta", warsaw(), Some("146501"), &[145_500_000]),
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 2, "one alert per matching watchdog");
        assert_eq!(alert_count(&pool).await, 2);

        let per_watchdog: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT watchdog_id, count(*) FROM alert_events GROUP BY watchdog_id ORDER BY watchdog_id",
        )
        .fetch_all(&pool)
        .await
        .expect("events are grouped");
        assert_eq!(per_watchdog.len(), 2);
        assert!(
            per_watchdog
                .iter()
                .all(
                    |(watchdog_id, count)| (*watchdog_id == first || *watchdog_id == second)
                        && *count == 1
                )
        );

        let keys: Vec<(Uuid, String)> =
            sqlx::query_as("SELECT watchdog_id, dedupe_key FROM alert_events ORDER BY watchdog_id")
                .fetch_all(&pool)
                .await
                .expect("dedupe keys are read");
        for (watchdog_id, key) in keys {
            let mut hasher = Sha256::new();
            hasher.update(
                format!("{watchdog_id}:STATION_NEW:STATION:{station}:{change_id}").as_bytes(),
            );
            assert_eq!(
                key,
                hex::encode(hasher.finalize()),
                "dedupe key must be sha256(watchdog:event:entity_type:entity_id:change_id)"
            );
        }

        set_scan_state(&pool, STATION_STREAM, 0).await;
        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 0, "replaying a stream must not duplicate alerts");
        assert_eq!(alert_count(&pool).await, 2);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn matcher_sets_last_fired_at(pool: PgPool) {
        let user = create_user(&pool, "last-fired").await;
        let station = create_station(&pool, "Echo", warsaw(), Some("146501")).await;
        let watchdog = create_watchdog(
            &pool,
            user,
            &["STATION_NEW"],
            None,
            None,
            None,
            Some(145_000_000),
            Some(146_000_000),
        )
        .await;

        assert!(last_fired_at(&pool, watchdog).await.is_none());

        insert_station_history(
            &pool,
            station,
            "CREATED",
            date("2026-04-01"),
            &station_snapshot("Echo", warsaw(), Some("146501"), &[145_500_000]),
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 1);
        let fired = last_fired_at(&pool, watchdog)
            .await
            .expect("last_fired_at is set");

        set_scan_state(&pool, STATION_STREAM, 0).await;
        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 0);
        assert_eq!(
            last_fired_at(&pool, watchdog).await,
            Some(fired),
            "a deduplicated replay must not change last_fired_at"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn bts_site_event_alerts_in_the_watchdog_area(pool: PgPool) {
        let user = create_user(&pool, "bts-area").await;
        create_watchdog(
            &pool,
            user,
            &["BTS_NEW"],
            Some(warsaw()),
            Some(50_000),
            None,
            None,
            None,
        )
        .await;

        let site_key = "uke:0123456789abcdef";
        let event_id = insert_bts_event(
            &pool,
            "BTS_NEW",
            site_key,
            "MATCHED",
            90,
            Some("operator_tech_distance"),
            Some(warsaw()),
            &json!({"previous_site_key": null}),
        )
        .await;

        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(inserted, 1);

        let (event_type, entity_type, entity_id, title, body, payload): (
            String,
            String,
            String,
            String,
            String,
            Value,
        ) = sqlx::query_as(
            "SELECT event_type, entity_type, entity_id, title, body, payload \
             FROM alert_events WHERE event_type = 'BTS_NEW'",
        )
        .fetch_one(&pool)
        .await
        .expect("alert is loaded");

        assert_eq!(event_type, "BTS_NEW");
        assert_eq!(entity_type, "BTS_SITE");
        assert_eq!(entity_id, site_key);
        assert_eq!(title, format!("Nowy BTS: {site_key}"));
        assert!(
            body.contains("Pojawił się nowy BTS w warstwie pochodnej."),
            "{body}"
        );
        assert!(body.contains("Operator: Orange."), "{body}");
        assert!(body.contains("Stan dopasowania: Dopasowany."), "{body}");
        assert!(body.contains("Pewność: 90%."), "{body}");
        assert!(body.contains("Metoda: odległość i technologia."), "{body}");
        assert!(
            body.contains("https://rf.example/bts?site=uke%3A0123456789abcdef"),
            "{body}"
        );
        assert_eq!(payload["site_key"], json!(site_key));
        assert_eq!(payload["event_id"], json!(event_id));
        assert_eq!(payload["previous_site_key"], Value::Null);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn bts_site_event_without_location_skips_area_watchdogs(pool: PgPool) {
        let user = create_user(&pool, "bts-null-location").await;
        create_watchdog(
            &pool,
            user,
            &["BTS_NEW"],
            Some(warsaw()),
            Some(50_000),
            None,
            None,
            None,
        )
        .await;

        insert_bts_event(
            &pool,
            "BTS_NEW",
            "uke:0123456789abcdef",
            "MATCHED",
            90,
            Some("operator_tech_distance"),
            None,
            &json!({}),
        )
        .await;

        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(
            inserted, 0,
            "an area watchdog must reject a null-location event"
        );
        assert_eq!(alert_count(&pool).await, 0);

        // `watchdogs_target_chk` normally requires a center, TERYT code or
        // frequency. Drop it in this isolated test database so the matcher's
        // "no area filter" path can be exercised directly.
        sqlx::query("ALTER TABLE watchdogs DROP CONSTRAINT watchdogs_target_chk")
            .execute(&pool)
            .await
            .expect("watchdog target constraint is dropped");
        create_watchdog(&pool, user, &["BTS_NEW"], None, None, None, None, None).await;

        set_scan_state(&pool, BTS_STREAM, 0).await;
        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(
            inserted, 1,
            "a watchdog without an area filter receives a null-location event"
        );
        assert_eq!(alert_count(&pool).await, 1);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn bts_site_event_skips_frequency_and_teryt_watchdogs(pool: PgPool) {
        let user = create_user(&pool, "bts-filters").await;
        create_watchdog(
            &pool,
            user,
            &["BTS_NEW"],
            None,
            None,
            None,
            Some(1_000_000),
            Some(2_000_000),
        )
        .await;
        create_watchdog(
            &pool,
            user,
            &["BTS_NEW"],
            None,
            None,
            Some("1465"),
            None,
            None,
        )
        .await;

        insert_bts_event(
            &pool,
            "BTS_NEW",
            "uke:0123456789abcdef",
            "MATCHED",
            90,
            Some("operator_tech_distance"),
            Some(warsaw()),
            &json!({}),
        )
        .await;

        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(
            inserted, 0,
            "BTS alerts fail closed for frequency and TERYT filters"
        );
        assert_eq!(alert_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn bts_site_event_replay_dedupes(pool: PgPool) {
        let user = create_user(&pool, "bts-replay").await;
        create_watchdog(
            &pool,
            user,
            &["BTS_NEW"],
            Some(warsaw()),
            Some(50_000),
            None,
            None,
            None,
        )
        .await;
        insert_bts_event(
            &pool,
            "BTS_NEW",
            "uke:0123456789abcdef",
            "MATCHED",
            90,
            Some("operator_tech_distance"),
            Some(warsaw()),
            &json!({}),
        )
        .await;

        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(inserted, 1);
        let dedupe_key: String = sqlx::query_scalar("SELECT dedupe_key FROM alert_events")
            .fetch_one(&pool)
            .await
            .expect("dedupe key is loaded");

        set_scan_state(&pool, BTS_STREAM, 0).await;
        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(
            inserted, 0,
            "replaying the BTS stream must not duplicate alerts"
        );
        assert_eq!(alert_count(&pool).await, 1);
        let replayed_key: String = sqlx::query_scalar("SELECT dedupe_key FROM alert_events")
            .fetch_one(&pool)
            .await
            .expect("dedupe key is loaded");
        assert_eq!(replayed_key, dedupe_key);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn bts_stream_is_skipped_when_the_event_table_is_missing(pool: PgPool) {
        insert_bts_event(
            &pool,
            "BTS_NEW",
            "uke:0123456789abcdef",
            "MATCHED",
            90,
            Some("operator_tech_distance"),
            Some(warsaw()),
            &json!({}),
        )
        .await;

        sqlx::query("DROP TABLE bts_site_events")
            .execute(&pool)
            .await
            .expect("bts site event table is dropped");

        let inserted = process_bts_events(&pool, &bts_config())
            .await
            .expect("the BTS stream is skipped");
        assert_eq!(inserted, 0);

        let inserted = run_matcher(&pool, &bts_config())
            .await
            .expect("the matcher does not error without the event table");
        assert_eq!(inserted, 0);
        assert_eq!(alert_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn bts_alert_uses_the_bts_site_entity_type(pool: PgPool) {
        let user = create_user(&pool, "bts-entity").await;
        create_watchdog(
            &pool,
            user,
            &["BTS_NEW"],
            Some(warsaw()),
            Some(50_000),
            None,
            None,
            None,
        )
        .await;
        insert_bts_event(
            &pool,
            "BTS_NEW",
            "uke:0123456789abcdef",
            "MATCHED",
            90,
            Some("operator_tech_distance"),
            Some(warsaw()),
            &json!({}),
        )
        .await;

        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(inserted, 1);
        let entity_type: String = sqlx::query_scalar("SELECT entity_type FROM alert_events")
            .fetch_one(&pool)
            .await
            .expect("alert entity type is loaded");
        assert_eq!(entity_type, "BTS_SITE");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn station_target_matches_only_that_station_and_its_channels(pool: PgPool) {
        let user = create_user(&pool, "station-target").await;
        let target_station = create_station(&pool, "Target", warsaw(), Some("146501")).await;
        let other_station = create_station(&pool, "Other", warsaw(), Some("146501")).await;
        let watchdog = create_watchdog_for_target(
            &pool,
            user,
            &["STATION_NEW", "CHANNEL_NEW", "BTS_NEW"],
            None,
            None,
            None,
            None,
            None,
            Some(target_station),
            None,
        )
        .await;

        insert_station_history(
            &pool,
            target_station,
            "CREATED",
            date("2026-05-01"),
            &station_snapshot("Target", warsaw(), Some("146501"), &[145_500_000]),
        )
        .await;
        insert_station_history(
            &pool,
            other_station,
            "CREATED",
            date("2026-05-01"),
            &station_snapshot("Other", warsaw(), Some("146501"), &[145_500_000]),
        )
        .await;

        let target_channel_key = "a".repeat(64);
        insert_channel_history(
            &pool,
            target_station,
            date("2026-05-01"),
            &target_channel_key,
            145_500_000,
            None,
            "ACTIVE",
        )
        .await;
        insert_channel_history(
            &pool,
            other_station,
            date("2026-05-01"),
            &"b".repeat(64),
            145_500_000,
            None,
            "ACTIVE",
        )
        .await;
        insert_bts_event(
            &pool,
            "BTS_NEW",
            "uke:0123456789abcdef",
            "MATCHED",
            90,
            Some("operator_tech_distance"),
            Some(warsaw()),
            &json!({}),
        )
        .await;

        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(
            inserted, 2,
            "only the target station and its channel must alert"
        );
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT event_type, entity_id FROM alert_events ORDER BY event_type")
                .fetch_all(&pool)
                .await
                .expect("station target alerts are listed");
        assert_eq!(
            rows,
            vec![
                (
                    "CHANNEL_NEW".to_string(),
                    format!("{target_station}:{target_channel_key}")
                ),
                ("STATION_NEW".to_string(), target_station.to_string()),
            ]
        );
        let fired = last_fired_at(&pool, watchdog)
            .await
            .expect("station watchdog last_fired_at is set");
        let dedupe_keys: Vec<String> =
            sqlx::query_scalar("SELECT dedupe_key FROM alert_events ORDER BY dedupe_key")
                .fetch_all(&pool)
                .await
                .expect("dedupe keys are read");

        set_scan_state(&pool, STATION_STREAM, 0).await;
        set_scan_state(&pool, CHANNEL_STREAM, 0).await;
        set_scan_state(&pool, BTS_STREAM, 0).await;
        let inserted = run_matcher(&pool, &test_config()).await.expect("matcher");
        assert_eq!(inserted, 0, "replaying targeted streams must dedupe");
        assert_eq!(alert_count(&pool).await, 2);
        assert_eq!(last_fired_at(&pool, watchdog).await, Some(fired));
        let replayed_keys: Vec<String> =
            sqlx::query_scalar("SELECT dedupe_key FROM alert_events ORDER BY dedupe_key")
                .fetch_all(&pool)
                .await
                .expect("dedupe keys are read");
        assert_eq!(replayed_keys, dedupe_keys);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn bts_target_matches_only_that_bts_site(pool: PgPool) {
        let user = create_user(&pool, "bts-target").await;
        let station = create_station(&pool, "Unrelated", warsaw(), Some("146501")).await;
        let site_key = "uke:0123456789abcdef";
        let watchdog = create_watchdog_for_target(
            &pool,
            user,
            &["BTS_NEW", "STATION_NEW"],
            None,
            None,
            None,
            None,
            None,
            None,
            Some(site_key),
        )
        .await;

        insert_station_history(
            &pool,
            station,
            "CREATED",
            date("2026-05-02"),
            &station_snapshot("Unrelated", warsaw(), Some("146501"), &[145_500_000]),
        )
        .await;
        insert_bts_event(
            &pool,
            "BTS_NEW",
            site_key,
            "MATCHED",
            90,
            Some("operator_tech_distance"),
            Some(warsaw()),
            &json!({}),
        )
        .await;
        insert_bts_event(
            &pool,
            "BTS_NEW",
            "cell:42",
            "MATCHED",
            85,
            Some("operator_tech_distance"),
            Some(warsaw()),
            &json!({}),
        )
        .await;

        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(inserted, 1, "only the exact targeted BTS site must alert");
        let (event_type, entity_type, entity_id): (String, String, String) =
            sqlx::query_as("SELECT event_type, entity_type, entity_id FROM alert_events")
                .fetch_one(&pool)
                .await
                .expect("BTS target alert is loaded");
        assert_eq!(event_type, "BTS_NEW");
        assert_eq!(entity_type, "BTS_SITE");
        assert_eq!(entity_id, site_key);
        let fired = last_fired_at(&pool, watchdog)
            .await
            .expect("BTS watchdog last_fired_at is set");
        let dedupe_key: String = sqlx::query_scalar("SELECT dedupe_key FROM alert_events")
            .fetch_one(&pool)
            .await
            .expect("dedupe key is read");

        set_scan_state(&pool, STATION_STREAM, 0).await;
        set_scan_state(&pool, BTS_STREAM, 0).await;
        let inserted = run_matcher(&pool, &bts_config()).await.expect("matcher");
        assert_eq!(inserted, 0, "replaying BTS history must dedupe");
        assert_eq!(alert_count(&pool).await, 1);
        assert_eq!(last_fired_at(&pool, watchdog).await, Some(fired));
        let replayed_key: String = sqlx::query_scalar("SELECT dedupe_key FROM alert_events")
            .fetch_one(&pool)
            .await
            .expect("dedupe key is read");
        assert_eq!(replayed_key, dedupe_key);
    }
}
