//! Idempotent database writer for parsed source data.
//!
//! Every write method runs in one transaction. Stations and network sites are
//! keyed by their business key and carry their lifecycle state; station changes
//! are recorded in `station_history`, and missing stations become `EXPIRED`
//! rather than being deleted. Runs are recorded in `ingest_runs`.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use core_models::enums::StationStatus;
use core_models::keys;
use core_models::models::{ChannelDraft, NetworkSiteDraft, RegistryEntryDraft, StationDraft};
use core_models::text::normalize_text;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::dane::Snapshot;
use crate::drafts::{ParsedStation, PkpGsmRRow, PkpLineRow, ReferenceChannelRow, RunCounts};
use crate::error::Result;
use crate::progress::{DEFAULT_BATCH_SIZE, MAX_BATCH_SIZE, ProgressDelta, ProgressReporter};

type Tx<'a> = Transaction<'a, Postgres>;

/// Splits `items` into slices of at most `size` elements.
///
/// The batch size is already clamped by [`DbWriter::with_batch_size`], but a
/// zero size is treated as one so this helper is safe on its own.
fn chunks<T>(items: &[T], size: usize) -> impl Iterator<Item = &[T]> {
    items.chunks(size.max(1))
}

/// Loads the unique city centroids and their pinned metadata once per run.
pub async fn load_city_geocoder(pool: &PgPool) -> Result<core_models::geocode::CityGeocoder> {
    use core_models::geocode::{CityCentroidMeta, CityGeocoder, GEONAMES_SOURCE_URL};

    let rows: Vec<(String, f64, f64)> =
        sqlx::query_as("SELECT normalized_name, lat, lon FROM city_centroid_unique")
            .fetch_all(pool)
            .await?;

    if rows.is_empty() {
        return Ok(CityGeocoder::empty());
    }

    let metadata: Option<(String, String)> = sqlx::query_as(
        "SELECT source_version, attribution FROM city_centroids ORDER BY id LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;

    let meta = match metadata {
        Some((source_version, attribution)) => CityCentroidMeta {
            source_version,
            source_url: GEONAMES_SOURCE_URL.to_string(),
            attribution,
        },
        None => CityCentroidMeta::pinned(),
    };

    Ok(CityGeocoder::from_unique_rows(rows, meta))
}

/// Writes parsed source data into the foundation schema.
///
/// Operator ids are cached within each write call so one run does not repeat
/// the same operator upsert for every station, while a rolled-back transaction
/// cannot leave stale ids behind.
#[derive(Debug, Clone)]
pub struct DbWriter {
    pool: PgPool,
    batch_size: usize,
    progress: Option<ProgressReporter>,
}

impl DbWriter {
    /// Creates a writer over `pool`.
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            batch_size: DEFAULT_BATCH_SIZE,
            progress: None,
        }
    }

    /// Sets the write batch size, clamped to `1..=MAX_BATCH_SIZE`.
    pub fn with_batch_size(mut self, batch_size: usize) -> Self {
        self.batch_size = batch_size.clamp(1, MAX_BATCH_SIZE);
        self
    }

    /// Attaches a progress reporter for this writer's run.
    pub fn with_progress(mut self, progress: ProgressReporter) -> Self {
        self.progress = Some(progress);
        self
    }

    /// Returns the configured write batch size.
    pub fn batch_size(&self) -> usize {
        self.batch_size
    }

    /// Borrows the attached progress reporter, if any.
    pub fn progress(&self) -> Option<&ProgressReporter> {
        self.progress.as_ref()
    }

    /// Borrows the underlying pool for read-only reference loads.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Starts an ingest run and returns its id.
    pub async fn start_run(&self, snapshot: &Snapshot) -> Result<i64> {
        let id = sqlx::query_scalar::<_, i64>(
            "INSERT INTO ingest_runs \
                 (source_type, dataset_id, snapshot_date, resource_url, status, phase, \
                  last_progress_at) \
             VALUES ($1, $2, $3, $4, 'RUNNING', 'DOWNLOAD', now()) RETURNING id",
        )
        .bind(snapshot.source.as_str())
        .bind(&snapshot.dataset_id)
        .bind(snapshot.snapshot_date)
        .bind(&snapshot.resource_url)
        .fetch_one(&self.pool)
        .await?;
        Ok(id)
    }

    /// Records the SHA-256 of the downloaded file.
    pub async fn set_file_sha256(&self, run_id: i64, sha256: &str) -> Result<()> {
        sqlx::query("UPDATE ingest_runs SET file_sha256 = $2 WHERE id = $1")
            .bind(run_id)
            .bind(sha256)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Marks a run successful and records its final row counters.
    ///
    /// `rows_total` keeps the prepared total reported during the run, falling
    /// back to `rows_read` when no progress total was recorded. Both totals use
    /// the pre-update value, so `rows_processed` and `rows_total` end equal.
    pub async fn finish_run(&self, run_id: i64, counts: RunCounts) -> Result<()> {
        sqlx::query(
            "UPDATE ingest_runs SET status = 'SUCCEEDED', phase = 'DONE', \
                 rows_read = $2, \
                 rows_total = COALESCE(rows_total, $2), \
                 rows_processed = COALESCE(rows_total, $2), \
                 rows_inserted = $3, rows_updated = $4, rows_expired = $5, \
                 last_progress_at = now(), finished_at = now() \
             WHERE id = $1",
        )
        .bind(run_id)
        .bind(counts.rows_read as i64)
        .bind(counts.inserted as i64)
        .bind(counts.updated as i64)
        .bind(counts.expired as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Marks a run failed with `error`.
    ///
    /// The last recorded phase is kept so an operator can see where the run
    /// stopped.
    pub async fn fail_run(&self, run_id: i64, error: &str) -> Result<()> {
        sqlx::query(
            "UPDATE ingest_runs SET status = 'FAILED', error = $2, \
                 last_progress_at = now(), finished_at = now() \
             WHERE id = $1",
        )
        .bind(run_id)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Finds a successful run for exactly this snapshot.
    pub async fn find_successful_run(&self, snapshot: &Snapshot) -> Result<Option<i64>> {
        let id = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM ingest_runs \
             WHERE source_type = $1 AND dataset_id = $2 AND snapshot_date = $3 \
               AND resource_url = $4 AND status = 'SUCCEEDED' \
             ORDER BY id DESC LIMIT 1",
        )
        .bind(snapshot.source.as_str())
        .bind(&snapshot.dataset_id)
        .bind(snapshot.snapshot_date)
        .bind(&snapshot.resource_url)
        .fetch_optional(&self.pool)
        .await?;
        Ok(id)
    }

    /// Writes station drafts, their channels, and their source records.
    ///
    /// `expire` must only be true for the newest snapshot of a source when the
    /// run is not limited: it marks non-terminal stations missing from this
    /// snapshot as `EXPIRED` and records `EXPIRED` history.
    pub async fn write_stations(
        &self,
        snapshot: &Snapshot,
        run_id: i64,
        stations: Vec<ParsedStation>,
        expire: bool,
    ) -> Result<RunCounts> {
        let mut counts = RunCounts {
            rows_read: stations.len(),
            ..RunCounts::default()
        };
        let mut tx = self.pool.begin().await?;
        set_snapshot_date(&mut tx, snapshot).await?;
        reset_seen_stations(&mut tx).await?;
        let mut operators = HashMap::new();

        for parsed in &stations {
            let business_key = keys::business_key(&parsed.station);
            mark_seen_station(&mut tx, &business_key).await?;

            let existing: Option<(Uuid, String, String)> = sqlx::query_as(
                "SELECT id, row_hash, status::text FROM stations WHERE business_key = $1",
            )
            .bind(&business_key)
            .fetch_optional(&mut *tx)
            .await?;

            let mut effective_storage = None;
            if existing
                .as_ref()
                .is_some_and(|(_, _, status)| status == "CONFIRMED_DEAD")
            {
                let mut effective = parsed.clone();
                effective.station.status = StationStatus::ConfirmedDead;
                for channel in &mut effective.station.channels {
                    channel.status = StationStatus::ConfirmedDead;
                }
                effective_storage = Some(effective);
            }
            let effective = effective_storage.as_ref().unwrap_or(parsed);
            let row_hash = keys::station_row_hash(&effective.station);
            let operator_id = upsert_operator(
                &mut operators,
                &mut tx,
                effective.station.operator_name.as_deref(),
            )
            .await?;

            let Some((station_id, existing_hash, existing_status)) = existing else {
                let station_id = insert_station(
                    &mut tx,
                    snapshot,
                    effective,
                    &business_key,
                    &row_hash,
                    operator_id,
                )
                .await?;
                write_channels(
                    &mut tx,
                    snapshot,
                    station_id,
                    &effective.station.channels,
                    expire,
                )
                .await?;
                write_sources(&mut tx, station_id, &effective.sources).await?;
                // Read the persisted row so history carries the values the
                // state-history triggers would record (snapshot defaults for
                // first/last seen, not the draft's parse-time values).
                let after = load_station_state(&mut tx, station_id).await?;
                insert_history(
                    &mut tx,
                    station_id,
                    snapshot.snapshot_date,
                    "CREATED",
                    None,
                    &after,
                    &json!({}),
                    run_id,
                )
                .await?;
                counts.inserted += 1;
                continue;
            };

            let same_row = existing_hash == row_hash;
            let reactivating = same_row
                && existing_status == "EXPIRED"
                && effective.station.status == StationStatus::Active;
            let before = if same_row && !reactivating {
                None
            } else {
                Some(load_station_state(&mut tx, station_id).await?)
            };

            if same_row {
                update_station_seen(&mut tx, snapshot, station_id, &effective.station).await?;
            } else {
                update_station(
                    &mut tx,
                    snapshot,
                    station_id,
                    effective,
                    operator_id,
                    &row_hash,
                )
                .await?;
            }
            write_channels(
                &mut tx,
                snapshot,
                station_id,
                &effective.station.channels,
                expire,
            )
            .await?;
            write_sources(&mut tx, station_id, &effective.sources).await?;

            if let Some(before) = before {
                // `update_station` preserves `first_seen_snapshot`, and
                // `update_station_seen` leaves provenance untouched, so the
                // persisted row is the only correct source for this payload.
                let after = load_station_state(&mut tx, station_id).await?;
                let diff = station_diff(&before, &after);
                let action = if same_row { "REACTIVATED" } else { "MODIFIED" };
                insert_history(
                    &mut tx,
                    station_id,
                    snapshot.snapshot_date,
                    action,
                    Some(&before),
                    &after,
                    &diff,
                    run_id,
                )
                .await?;
                counts.updated += 1;
            }
        }

        if expire {
            counts.expired += expire_stations(&mut tx, snapshot, run_id).await?;
        }

        tx.commit().await?;
        Ok(counts)
    }

    /// Writes network sites, keyed by business key.
    ///
    /// When `expire` is true, active sites from the same source that are absent
    /// from this snapshot become `EXPIRED`. Network sites have no change-log
    /// table; their per-snapshot state is recorded by the state-history trigger.
    pub async fn write_network_sites(
        &self,
        snapshot: &Snapshot,
        _run_id: i64,
        sites: Vec<NetworkSiteDraft>,
        expire: bool,
    ) -> Result<RunCounts> {
        let mut counts = RunCounts {
            rows_read: sites.len(),
            ..RunCounts::default()
        };
        let mut tx = self.pool.begin().await?;
        set_snapshot_date(&mut tx, snapshot).await?;
        reset_seen_sites(&mut tx).await?;

        for batch in chunks(&sites, self.batch_size()) {
            // `ON CONFLICT` cannot touch one row twice in a single statement, so
            // collapse duplicate business keys within the batch first. The last
            // row wins, matching the previous sequential writer.
            let mut deduped: HashMap<String, &NetworkSiteDraft> = HashMap::new();
            for site in batch {
                deduped.insert(keys::network_site_business_key(site), site);
            }
            let processed = deduped.len();
            let keys: Vec<String> = deduped.keys().cloned().collect();
            mark_seen_sites(&mut tx, &keys).await?;

            let existing = load_network_site_states(&mut tx, &keys).await?;
            let names: Vec<String> = deduped
                .values()
                .filter_map(|site| site.operator_name.clone())
                .collect();
            let operators = load_or_create_operators(&mut tx, &names).await?;

            let mut new_rows = Vec::new();
            let mut changed_rows = Vec::new();
            let mut same_rows = Vec::new();
            for (business_key, site) in deduped {
                let existing = existing.get(&business_key);
                let mut effective = site.clone();
                if existing.is_some_and(|(_, _, status)| status == "CONFIRMED_DEAD") {
                    effective.status = StationStatus::ConfirmedDead;
                }
                let row_hash = keys::network_site_row_hash(&effective);
                let operator_id = operator_id(&operators, effective.operator_name.as_deref());
                let row =
                    NetworkSiteBatchRow::new(&business_key, &effective, operator_id, &row_hash);
                match existing {
                    None => new_rows.push(row),
                    Some((_, existing_hash, _)) if existing_hash == &row_hash => {
                        same_rows.push(row);
                    }
                    Some(_) => changed_rows.push(row),
                }
            }

            if !new_rows.is_empty() {
                insert_network_sites_batch(&mut tx, snapshot, &new_rows).await?;
            }
            if !changed_rows.is_empty() {
                update_network_sites_batch(&mut tx, snapshot, &changed_rows).await?;
            }
            if !same_rows.is_empty() {
                update_network_sites_seen_batch(&mut tx, snapshot, &same_rows).await?;
            }

            let inserted = new_rows.len();
            let updated = changed_rows.len();
            counts.inserted += inserted;
            counts.updated += updated;
            if let Some(progress) = self.progress() {
                progress
                    .record(ProgressDelta {
                        processed,
                        inserted,
                        updated,
                        expired: 0,
                    })
                    .await;
            }
        }

        if expire {
            let expired: Vec<Uuid> = sqlx::query_scalar(
                "UPDATE network_sites SET status = 'EXPIRED' \
                 WHERE source_type = $1 AND status = 'ACTIVE' \
                   AND (last_seen_snapshot IS NULL OR last_seen_snapshot <= $2) \
                   AND NOT EXISTS (SELECT 1 FROM ingest_seen_network_sites seen \
                                   WHERE seen.business_key = network_sites.business_key) \
                 RETURNING id",
            )
            .bind(snapshot.source.as_str())
            .bind(snapshot.snapshot_date)
            .fetch_all(&mut *tx)
            .await?;
            counts.expired += expired.len();
            if let Some(progress) = self.progress() {
                progress
                    .record(ProgressDelta {
                        expired: expired.len(),
                        ..ProgressDelta::default()
                    })
                    .await;
            }
        }

        if let Some(progress) = self.progress() {
            progress.flush().await;
        }
        tx.commit().await?;
        Ok(counts)
    }

    /// Upserts registry entries by business key.
    ///
    /// Registry rows carry no seen snapshot, so there is no removal tracking;
    /// entries whose validity ended before the snapshot are marked `EXPIRED`.
    pub async fn write_registry(
        &self,
        snapshot: &Snapshot,
        _run_id: i64,
        entries: Vec<RegistryEntryDraft>,
    ) -> Result<RunCounts> {
        let mut counts = RunCounts {
            rows_read: entries.len(),
            ..RunCounts::default()
        };
        let mut tx = self.pool.begin().await?;

        for entry in &entries {
            let business_key = keys::registry_entry_business_key(entry);
            let existing_status: Option<String> = sqlx::query_scalar(
                "SELECT status::text FROM registry_entries WHERE business_key = $1",
            )
            .bind(&business_key)
            .fetch_optional(&mut *tx)
            .await?;

            let effective_storage = existing_status
                .as_deref()
                .filter(|status| *status == "CONFIRMED_DEAD")
                .map(|_| {
                    let mut effective = entry.clone();
                    effective.status = StationStatus::ConfirmedDead;
                    effective
                });
            let effective = effective_storage.as_ref().unwrap_or(entry);
            let row_hash = keys::registry_entry_row_hash(effective);
            let status = if effective_storage.is_some() {
                StationStatus::ConfirmedDead
            } else {
                effective_registry_status(entry, snapshot.snapshot_date)
            };
            upsert_registry_entry(&mut tx, effective, &business_key, &row_hash, status).await?;
            if existing_status.is_some() {
                counts.updated += 1;
            } else {
                counts.inserted += 1;
            }
        }

        tx.commit().await?;
        Ok(counts)
    }

    /// Upserts PKP railway lines by line number.
    pub async fn write_pkp_lines(
        &self,
        _snapshot: &Snapshot,
        _run_id: i64,
        lines: Vec<PkpLineRow>,
    ) -> Result<RunCounts> {
        let mut counts = RunCounts {
            rows_read: lines.len(),
            ..RunCounts::default()
        };
        let mut tx = self.pool.begin().await?;

        for line in &lines {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pkp_lines WHERE line_number = $1)")
                    .bind(&line.line_number)
                    .fetch_one(&mut *tx)
                    .await?;
            upsert_pkp_line(&mut tx, line).await?;
            if exists {
                counts.updated += 1;
            } else {
                counts.inserted += 1;
            }
        }

        tx.commit().await?;
        Ok(counts)
    }

    /// Upserts PKP GSM-R segments by line, region, and kilometre window.
    pub async fn write_pkp_gsm_r(
        &self,
        _snapshot: &Snapshot,
        _run_id: i64,
        segments: Vec<PkpGsmRRow>,
    ) -> Result<RunCounts> {
        let mut counts = RunCounts {
            rows_read: segments.len(),
            ..RunCounts::default()
        };
        let mut tx = self.pool.begin().await?;

        for segment in &segments {
            let existing: Option<i32> = sqlx::query_scalar(
                "SELECT id FROM pkp_gsm_r_segments \
                 WHERE line_number = $1 AND region IS NOT DISTINCT FROM $2::varchar \
                   AND start_km IS NOT DISTINCT FROM $3::numeric \
                   AND end_km IS NOT DISTINCT FROM $4::numeric",
            )
            .bind(&segment.line_number)
            .bind(&segment.region)
            .bind(segment.start_km)
            .bind(segment.end_km)
            .fetch_optional(&mut *tx)
            .await?;

            if let Some(id) = existing {
                sqlx::query(
                    "UPDATE pkp_gsm_r_segments SET gsm_r_baseline = $2, notes = $3, \
                     source = $4, source_url = $5 WHERE id = $1",
                )
                .bind(id)
                .bind(&segment.gsm_r_baseline)
                .bind(&segment.notes)
                .bind(&segment.source)
                .bind(&segment.source_url)
                .execute(&mut *tx)
                .await?;
                counts.updated += 1;
            } else {
                sqlx::query(
                    "INSERT INTO pkp_gsm_r_segments \
                     (line_number, region, gsm_r_baseline, start_km, end_km, notes, source, source_url) \
                     VALUES ($1, $2, $3, $4::numeric, $5::numeric, $6, $7, $8)",
                )
                .bind(&segment.line_number)
                .bind(&segment.region)
                .bind(&segment.gsm_r_baseline)
                .bind(segment.start_km)
                .bind(segment.end_km)
                .bind(&segment.notes)
                .bind(&segment.source)
                .bind(&segment.source_url)
                .execute(&mut *tx)
                .await?;
                counts.inserted += 1;
            }
        }

        tx.commit().await?;
        Ok(counts)
    }

    /// Upserts curated reference channels by group, name, and frequency.
    pub async fn write_reference_channels(
        &self,
        _snapshot: &Snapshot,
        _run_id: i64,
        channels: Vec<ReferenceChannelRow>,
    ) -> Result<RunCounts> {
        let mut counts = RunCounts {
            rows_read: channels.len(),
            ..RunCounts::default()
        };
        let mut tx = self.pool.begin().await?;

        for channel in &channels {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM reference_channels \
                 WHERE channel_group = $1 AND channel_name = $2 AND freq_hz = $3)",
            )
            .bind(&channel.channel_group)
            .bind(&channel.channel_name)
            .bind(channel.freq_hz)
            .fetch_one(&mut *tx)
            .await?;
            upsert_reference_channel(&mut tx, channel).await?;
            if exists {
                counts.updated += 1;
            } else {
                counts.inserted += 1;
            }
        }

        tx.commit().await?;
        Ok(counts)
    }
}

/// Publishes the snapshot date to the state-history triggers in this transaction.
///
/// The setting is transaction-local, so it disappears when the transaction
/// commits or rolls back and never leaks into a pooled connection.
async fn set_snapshot_date(tx: &mut Tx<'_>, snapshot: &Snapshot) -> Result<()> {
    sqlx::query("SELECT set_config('app.snapshot_date', $1, true)")
        .bind(snapshot.snapshot_date.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Resolves an operator name to its id, caching the result for one write call.
async fn upsert_operator(
    cache: &mut HashMap<String, i32>,
    tx: &mut Tx<'_>,
    name: Option<&str>,
) -> Result<Option<i32>> {
    let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(None);
    };
    if let Some(id) = cache.get(name) {
        return Ok(Some(*id));
    }

    let normalized = normalize_text(name);
    let id = sqlx::query_scalar::<_, i32>(
        "INSERT INTO operators (name, normalized_name, category) VALUES ($1, $2, 'other') \
         ON CONFLICT (name) DO UPDATE SET normalized_name = EXCLUDED.normalized_name \
         RETURNING id",
    )
    .bind(name)
    .bind(normalized)
    .fetch_one(&mut **tx)
    .await?;
    cache.insert(name.to_string(), id);
    Ok(Some(id))
}

/// Inserts or refreshes every named operator in one statement.
///
/// `ON CONFLICT DO UPDATE` cannot affect the same row twice in one INSERT, so
/// names are trimmed and deduplicated in Rust before the `UNNEST` insert.
async fn load_or_create_operators(
    tx: &mut Tx<'_>,
    names: &[String],
) -> Result<HashMap<String, i32>> {
    let mut seen = HashSet::new();
    let mut names_without_blanks = Vec::new();
    for name in names {
        let name = name.trim();
        if name.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        names_without_blanks.push(name.to_string());
    }
    if names_without_blanks.is_empty() {
        return Ok(HashMap::new());
    }

    let normalized: Vec<String> = names_without_blanks
        .iter()
        .map(|name| normalize_text(name))
        .collect();
    let rows: Vec<(i32, String)> = sqlx::query_as(
        "INSERT INTO operators (name, normalized_name, category) \
         SELECT candidate.name, candidate.normalized_name, 'other' \
         FROM UNNEST($1::text[], $2::text[]) \
              AS candidate(name, normalized_name) \
         ON CONFLICT (name) DO UPDATE SET normalized_name = EXCLUDED.normalized_name \
         RETURNING id, name",
    )
    .bind(&names_without_blanks)
    .bind(&normalized)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().map(|(id, name)| (name, id)).collect())
}

/// Looks up a trimmed operator name in a batch's operator map.
fn operator_id(operators: &HashMap<String, i32>, name: Option<&str>) -> Option<i32> {
    let name = name.map(str::trim).filter(|name| !name.is_empty())?;
    operators.get(name).copied()
}

async fn reset_seen_stations(tx: &mut Tx<'_>) -> Result<()> {
    sqlx::query(
        "CREATE TEMP TABLE IF NOT EXISTS ingest_seen_stations \
         (business_key char(64) PRIMARY KEY)",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query("TRUNCATE ingest_seen_stations")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

// Used by the station writer in the next phase; kept here with the other seen
// helpers so both writers share one batched implementation.
#[allow(dead_code)]
async fn mark_seen_stations(tx: &mut Tx<'_>, keys: &[String]) -> Result<()> {
    sqlx::query(
        "INSERT INTO ingest_seen_stations (business_key) \
         SELECT unnest($1::text[]) ON CONFLICT DO NOTHING",
    )
    .bind(keys)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn mark_seen_station(tx: &mut Tx<'_>, business_key: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO ingest_seen_stations (business_key) VALUES ($1) ON CONFLICT DO NOTHING",
    )
    .bind(business_key)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn reset_seen_sites(tx: &mut Tx<'_>) -> Result<()> {
    sqlx::query(
        "CREATE TEMP TABLE IF NOT EXISTS ingest_seen_network_sites \
         (business_key char(64) PRIMARY KEY)",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query("TRUNCATE ingest_seen_network_sites")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn mark_seen_sites(tx: &mut Tx<'_>, keys: &[String]) -> Result<()> {
    sqlx::query(
        "INSERT INTO ingest_seen_network_sites (business_key) \
         SELECT unnest($1::text[]) ON CONFLICT DO NOTHING",
    )
    .bind(keys)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Loads the persisted identity and status of the sites in one batch.
async fn load_network_site_states(
    tx: &mut Tx<'_>,
    keys: &[String],
) -> Result<HashMap<String, (Uuid, String, String)>> {
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT id, business_key::text, row_hash, status::text \
         FROM network_sites WHERE business_key = ANY($1::char(64)[])",
    )
    .bind(keys)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, business_key, row_hash, status)| (business_key, (id, row_hash, status)))
        .collect())
}

#[allow(clippy::too_many_arguments)]
async fn insert_station(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    parsed: &ParsedStation,
    business_key: &str,
    row_hash: &str,
    operator_id: Option<i32>,
) -> Result<Uuid> {
    let station = &parsed.station;
    let id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, permit_number, permit_status, \
             operator_id, station_name, station_kind, network_type, location, \
             location_name, location_precision, teryt_code, coverage_radius_km, \
             point_b_location, link_group_key, link_length_km, link_bearing_deg, \
             callsign, status, valid_from, valid_to, first_seen_snapshot, \
             last_seen_snapshot, last_confirmed_at, data_quality, occurrence_count, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, $2, $3, $4, $5, $6, $7, $8, $9, \
             ST_SetSRID(ST_MakePoint($11, $10), 4326)::geography, \
             $12, $13::location_precision, $14, $15::numeric, \
             ST_SetSRID(ST_MakePoint($17, $16), 4326)::geography, \
             $18, $19::numeric, $20::numeric, $21, $22::station_status, \
             $23, $24, $25, $26, now(), $27::data_quality, $28, \
             $29, $30, $31, $32, $33, $34\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(station.source_type.as_str())
    .bind(&station.source_record_id)
    .bind(&station.permit_number)
    .bind(&station.permit_status)
    .bind(operator_id)
    .bind(&station.station_name)
    .bind(station.station_kind.as_str())
    .bind(&station.network_type)
    .bind(station.location.map(|location| location.lat()))
    .bind(station.location.map(|location| location.lon()))
    .bind(&station.location_name)
    .bind(station.location_precision.as_str())
    .bind(&station.teryt_code)
    .bind(station.coverage_radius_km)
    .bind(station.point_b_location.map(|location| location.lat()))
    .bind(station.point_b_location.map(|location| location.lon()))
    .bind(&station.link_group_key)
    .bind(station.link_length_km)
    .bind(station.link_bearing_deg)
    .bind(&station.callsign)
    .bind(station.status.as_str())
    .bind(station.valid_from)
    .bind(station.valid_to)
    .bind(snapshot.snapshot_date)
    .bind(snapshot.snapshot_date)
    .bind(station.data_quality.as_str())
    .bind(station.occurrence_count as i32)
    .bind(&station.source_dataset)
    .bind(&station.source_file)
    .bind(&station.source_url)
    .bind(&station.source_license)
    .bind(station.retrieved_at)
    .bind(row_hash)
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}

async fn update_station_seen(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    station_id: Uuid,
    station: &StationDraft,
) -> Result<()> {
    sqlx::query(
        "UPDATE stations SET last_seen_snapshot = $2, last_confirmed_at = now(), \
         occurrence_count = $3, retrieved_at = $4, \
         status = CASE WHEN status = 'EXPIRED' THEN $5::station_status ELSE status END \
         WHERE id = $1",
    )
    .bind(station_id)
    .bind(snapshot.snapshot_date)
    .bind(station.occurrence_count as i32)
    .bind(station.retrieved_at)
    .bind(station.status.as_str())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn update_station(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    station_id: Uuid,
    parsed: &ParsedStation,
    operator_id: Option<i32>,
    row_hash: &str,
) -> Result<()> {
    let station = &parsed.station;
    sqlx::query(
        "UPDATE stations SET \
             source_record_id = $2, permit_number = $3, permit_status = $4, \
             operator_id = $5, station_name = $6, station_kind = $7, network_type = $8, \
             location = ST_SetSRID(ST_MakePoint($10, $9), 4326)::geography, \
             location_name = $11, location_precision = $12::location_precision, \
             teryt_code = $13, coverage_radius_km = $14::numeric, \
             point_b_location = ST_SetSRID(ST_MakePoint($16, $15), 4326)::geography, \
             link_group_key = $17, link_length_km = $18::numeric, \
             link_bearing_deg = $19::numeric, callsign = $20, \
             status = $21::station_status, valid_from = $22, valid_to = $23, \
             first_seen_snapshot = COALESCE(first_seen_snapshot, $24), \
             last_seen_snapshot = $25, last_confirmed_at = now(), \
             data_quality = $26::data_quality, occurrence_count = $27, \
             source_dataset = $28, source_file = $29, source_url = $30, \
             source_license = $31, retrieved_at = $32, row_hash = $33 \
         WHERE id = $1",
    )
    .bind(station_id)
    .bind(&station.source_record_id)
    .bind(&station.permit_number)
    .bind(&station.permit_status)
    .bind(operator_id)
    .bind(&station.station_name)
    .bind(station.station_kind.as_str())
    .bind(&station.network_type)
    .bind(station.location.map(|location| location.lat()))
    .bind(station.location.map(|location| location.lon()))
    .bind(&station.location_name)
    .bind(station.location_precision.as_str())
    .bind(&station.teryt_code)
    .bind(station.coverage_radius_km)
    .bind(station.point_b_location.map(|location| location.lat()))
    .bind(station.point_b_location.map(|location| location.lon()))
    .bind(&station.link_group_key)
    .bind(station.link_length_km)
    .bind(station.link_bearing_deg)
    .bind(&station.callsign)
    .bind(station.status.as_str())
    .bind(station.valid_from)
    .bind(station.valid_to)
    .bind(snapshot.snapshot_date)
    .bind(snapshot.snapshot_date)
    .bind(station.data_quality.as_str())
    .bind(station.occurrence_count as i32)
    .bind(&station.source_dataset)
    .bind(&station.source_file)
    .bind(&station.source_url)
    .bind(&station.source_license)
    .bind(station.retrieved_at)
    .bind(row_hash)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn write_channels(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    station_id: Uuid,
    channels: &[ChannelDraft],
    expire: bool,
) -> Result<()> {
    let mut seen = Vec::with_capacity(channels.len());
    for channel in channels {
        let channel_key = keys::channel_key(channel);
        let row_hash = keys::channel_row_hash(channel);
        sqlx::query(
            "INSERT INTO station_channels (\
                 station_id, channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, \
                 emission_code, modulation, is_digital, modulation_source, erp_dbw, \
                 erp_watts, eirp_dbm, antenna_height_agl, azimuth_deg, elevation_deg, \
                 antenna_gain_db, polarization, channel_role, status, valid_from, \
                 valid_to, last_seen_snapshot, row_hash\
             ) VALUES (\
                 $1, $2, $3, $4, $5, $6, $7, $8, $9, $10::numeric, $11::numeric, \
                 $12::numeric, $13::numeric, $14::numeric, $15::numeric, $16::numeric, \
                 $17, $18, $19::station_status, $20, $21, $22, $23\
             ) ON CONFLICT (station_id, channel_key) DO UPDATE SET \
                 freq_tx_hz = EXCLUDED.freq_tx_hz, freq_rx_hz = EXCLUDED.freq_rx_hz, \
                 bandwidth_hz = EXCLUDED.bandwidth_hz, \
                 emission_code = EXCLUDED.emission_code, \
                 modulation = EXCLUDED.modulation, is_digital = EXCLUDED.is_digital, \
                 modulation_source = EXCLUDED.modulation_source, \
                 erp_dbw = EXCLUDED.erp_dbw, erp_watts = EXCLUDED.erp_watts, \
                 eirp_dbm = EXCLUDED.eirp_dbm, \
                 antenna_height_agl = EXCLUDED.antenna_height_agl, \
                 azimuth_deg = EXCLUDED.azimuth_deg, \
                 elevation_deg = EXCLUDED.elevation_deg, \
                 antenna_gain_db = EXCLUDED.antenna_gain_db, \
                 polarization = EXCLUDED.polarization, \
                 channel_role = EXCLUDED.channel_role, status = EXCLUDED.status, \
                 valid_from = EXCLUDED.valid_from, valid_to = EXCLUDED.valid_to, \
                 last_seen_snapshot = EXCLUDED.last_seen_snapshot, \
                 row_hash = EXCLUDED.row_hash",
        )
        .bind(station_id)
        .bind(&channel_key)
        .bind(channel.freq_tx_hz)
        .bind(channel.freq_rx_hz)
        .bind(channel.bandwidth_hz)
        .bind(&channel.emission_code)
        .bind(channel.modulation.as_str())
        .bind(channel.is_digital)
        .bind(channel.modulation_source.as_str())
        .bind(channel.erp_dbw)
        .bind(channel.erp_watts)
        .bind(channel.eirp_dbm)
        .bind(channel.antenna_height_agl)
        .bind(channel.azimuth_deg)
        .bind(channel.elevation_deg)
        .bind(channel.antenna_gain_db)
        .bind(channel.polarization.map(|value| value.as_str()))
        .bind(channel.channel_role.as_str())
        .bind(channel.status.as_str())
        .bind(channel.valid_from)
        .bind(channel.valid_to)
        .bind(snapshot.snapshot_date)
        .bind(row_hash)
        .execute(&mut **tx)
        .await?;
        seen.push(channel_key);
    }

    if expire {
        // The ingestor never physically deletes a channel. Channels absent from
        // a complete snapshot are marked `EXPIRED`, so persisted state keeps
        // the row and history records a status change instead of a removal.
        sqlx::query(
            "UPDATE station_channels SET status = 'EXPIRED' \
             WHERE station_id = $1 AND status = 'ACTIVE' \
               AND channel_key::text <> ALL($2::text[])",
        )
        .bind(station_id)
        .bind(&seen)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn write_sources(
    tx: &mut Tx<'_>,
    station_id: Uuid,
    sources: &[core_models::models::SourceDraft],
) -> Result<()> {
    for source in sources {
        let row_hash = keys::source_row_hash(source);
        sqlx::query(
            "INSERT INTO station_sources (\
                 station_id, source_type, source_record_id, source_dataset, source_file, \
                 source_url, source_license, retrieved_at, raw, row_hash, occurrence_count\
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
             ON CONFLICT DO NOTHING",
        )
        .bind(station_id)
        .bind(source.source_type.as_str())
        .bind(&source.source_record_id)
        .bind(&source.source_dataset)
        .bind(&source.source_file)
        .bind(&source.source_url)
        .bind(&source.source_license)
        .bind(source.retrieved_at)
        .bind(&source.raw)
        .bind(&row_hash)
        .bind(source.occurrence_count as i32)
        .execute(&mut **tx)
        .await?;

        sqlx::query(
            "UPDATE station_sources SET occurrence_count = $1, raw = $2, retrieved_at = $3 \
             WHERE station_id = $4 AND source_type = $5 \
               AND COALESCE(source_record_id, '') = $6 AND row_hash = $7",
        )
        .bind(source.occurrence_count as i32)
        .bind(&source.raw)
        .bind(source.retrieved_at)
        .bind(station_id)
        .bind(source.source_type.as_str())
        .bind(source.source_record_id.as_deref().unwrap_or(""))
        .bind(&row_hash)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn insert_history(
    tx: &mut Tx<'_>,
    station_id: Uuid,
    snapshot_date: NaiveDate,
    action: &str,
    before: Option<&Value>,
    after: &Value,
    diff: &Value,
    run_id: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO station_history \
         (station_id, snapshot_date, action, before, after, diff, ingest_run_id) \
         VALUES ($1, $2, $3::change_action, $4, $5, $6, $7)",
    )
    .bind(station_id)
    .bind(snapshot_date)
    .bind(action)
    .bind(before)
    .bind(after)
    .bind(diff)
    .bind(run_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn expire_stations(tx: &mut Tx<'_>, snapshot: &Snapshot, run_id: i64) -> Result<usize> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM stations \
         WHERE source_type = $1 AND status NOT IN ('EXPIRED', 'CONFIRMED_DEAD') \
           AND (last_seen_snapshot IS NULL OR last_seen_snapshot <= $2) \
           AND NOT EXISTS (SELECT 1 FROM ingest_seen_stations seen \
                           WHERE seen.business_key = stations.business_key)",
    )
    .bind(snapshot.source.as_str())
    .bind(snapshot.snapshot_date)
    .fetch_all(&mut **tx)
    .await?;

    let mut expired = 0;
    for station_id in ids {
        let before = load_station_state(tx, station_id).await?;
        sqlx::query("UPDATE stations SET status = 'EXPIRED' WHERE id = $1")
            .bind(station_id)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            "UPDATE station_channels SET status = 'EXPIRED' \
             WHERE station_id = $1 AND status = 'ACTIVE'",
        )
        .bind(station_id)
        .execute(&mut **tx)
        .await?;

        // Reload after both updates so the history reflects the expired
        // channel statuses as well as the station status.
        let after = load_station_state(tx, station_id).await?;
        let diff = station_diff(&before, &after);
        insert_history(
            tx,
            station_id,
            snapshot.snapshot_date,
            "EXPIRED",
            Some(&before),
            &after,
            &diff,
            run_id,
        )
        .await?;
        expired += 1;
    }
    Ok(expired)
}

#[derive(Debug, serde::Serialize)]
struct GeoPoint {
    lat: f64,
    lon: f64,
}

#[derive(Debug, serde::Serialize)]
struct ChannelState {
    channel_key: String,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    bandwidth_hz: Option<i32>,
    emission_code: Option<String>,
    modulation: String,
    is_digital: Option<bool>,
    modulation_source: String,
    erp_dbw: Option<f64>,
    erp_watts: Option<f64>,
    eirp_dbm: Option<f64>,
    antenna_height_agl: Option<f64>,
    azimuth_deg: Option<f64>,
    elevation_deg: Option<f64>,
    antenna_gain_db: Option<f64>,
    polarization: Option<String>,
    channel_role: String,
    status: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    last_seen_snapshot: Option<NaiveDate>,
}

#[derive(Debug, serde::Serialize)]
struct StationState {
    business_key: String,
    source_type: String,
    source_record_id: Option<String>,
    permit_number: Option<String>,
    permit_status: Option<String>,
    operator_name: Option<String>,
    station_name: Option<String>,
    station_kind: String,
    network_type: Option<String>,
    location: Option<GeoPoint>,
    location_name: Option<String>,
    location_precision: String,
    teryt_code: Option<String>,
    coverage_radius_km: Option<f64>,
    point_b_location: Option<GeoPoint>,
    link_group_key: Option<String>,
    link_length_km: Option<f64>,
    link_bearing_deg: Option<f64>,
    callsign: Option<String>,
    status: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    first_seen_snapshot: Option<NaiveDate>,
    last_seen_snapshot: Option<NaiveDate>,
    last_confirmed_at: Option<DateTime<Utc>>,
    data_quality: String,
    occurrence_count: i32,
    source_dataset: Option<String>,
    source_file: Option<String>,
    source_url: Option<String>,
    source_license: Option<String>,
    retrieved_at: Option<DateTime<Utc>>,
    channels: Vec<ChannelState>,
}

/// Loads one station's persisted state for `station_history` payloads.
///
/// The write loop reloads after each station's own writes instead of batching
/// the whole run because the payload must reflect the persisted first/last-seen
/// snapshots, operator and source provenance, and every channel's last-seen
/// value. A batch would have to correlate station and channel rows while
/// preserving each station's before/after ordering, and could change history
/// payloads.
///
/// Cost: one query per call; a modified station performs three queries (one
/// existing-row lookup plus before and after reloads). Batching is deferred
/// until profiling shows the reload dominates ingest time.
async fn load_station_state(tx: &mut Tx<'_>, station_id: Uuid) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT s.business_key::text AS business_key, \
                s.source_type, s.source_record_id, s.permit_number, s.permit_status, \
                o.name AS operator_name, s.station_name, s.station_kind, s.network_type, \
                ST_Y(s.location::geometry)::float8 AS lat, \
                ST_X(s.location::geometry)::float8 AS lon, \
                s.location_name, s.location_precision::text AS location_precision, \
                s.teryt_code, s.coverage_radius_km::float8 AS coverage_radius_km, \
                ST_Y(s.point_b_location::geometry)::float8 AS point_b_lat, \
                ST_X(s.point_b_location::geometry)::float8 AS point_b_lon, \
                s.link_group_key::text AS link_group_key, \
                s.link_length_km::float8 AS link_length_km, \
                s.link_bearing_deg::float8 AS link_bearing_deg, s.callsign, \
                s.status::text AS status, s.valid_from, s.valid_to, \
                s.first_seen_snapshot, s.last_seen_snapshot, s.last_confirmed_at, \
                s.data_quality::text AS data_quality, s.occurrence_count, \
                s.source_dataset, s.source_file, s.source_url, s.source_license, \
                s.retrieved_at, \
                c.channel_key::text AS channel_key, c.freq_tx_hz, c.freq_rx_hz, \
                c.bandwidth_hz, c.emission_code, c.modulation, c.is_digital, \
                c.modulation_source, c.erp_dbw::float8 AS erp_dbw, \
                c.erp_watts::float8 AS erp_watts, c.eirp_dbm::float8 AS eirp_dbm, \
                c.antenna_height_agl::float8 AS antenna_height_agl, \
                c.azimuth_deg::float8 AS azimuth_deg, \
                c.elevation_deg::float8 AS elevation_deg, \
                c.antenna_gain_db::float8 AS antenna_gain_db, c.polarization, \
                c.channel_role, c.status::text AS channel_status, \
                c.valid_from AS channel_valid_from, c.valid_to AS channel_valid_to, \
                c.last_seen_snapshot AS channel_last_seen_snapshot \
         FROM stations s \
         LEFT JOIN operators o ON o.id = s.operator_id \
         LEFT JOIN station_channels c ON c.station_id = s.id \
         WHERE s.id = $1 \
         ORDER BY c.channel_key",
    )
    .bind(station_id)
    .fetch_all(&mut **tx)
    .await?;

    // `fetch_one` used to report a missing station as `RowNotFound`; keep that
    // error shape now that an empty result is also the no-channel case.
    let Some(row) = rows.first() else {
        return Err(sqlx::Error::RowNotFound.into());
    };

    let lat: Option<f64> = row.try_get("lat")?;
    let lon: Option<f64> = row.try_get("lon")?;
    let point_b_lat: Option<f64> = row.try_get("point_b_lat")?;
    let point_b_lon: Option<f64> = row.try_get("point_b_lon")?;

    let mut channels = Vec::with_capacity(rows.len());
    for channel in &rows {
        let Some(channel_key) = channel.try_get::<Option<String>, _>("channel_key")? else {
            continue;
        };
        channels.push(ChannelState {
            channel_key,
            freq_tx_hz: channel.try_get("freq_tx_hz")?,
            freq_rx_hz: channel.try_get("freq_rx_hz")?,
            bandwidth_hz: channel.try_get("bandwidth_hz")?,
            emission_code: channel.try_get("emission_code")?,
            modulation: channel.try_get("modulation")?,
            is_digital: channel.try_get("is_digital")?,
            modulation_source: channel.try_get("modulation_source")?,
            erp_dbw: channel.try_get("erp_dbw")?,
            erp_watts: channel.try_get("erp_watts")?,
            eirp_dbm: channel.try_get("eirp_dbm")?,
            antenna_height_agl: channel.try_get("antenna_height_agl")?,
            azimuth_deg: channel.try_get("azimuth_deg")?,
            elevation_deg: channel.try_get("elevation_deg")?,
            antenna_gain_db: channel.try_get("antenna_gain_db")?,
            polarization: channel.try_get("polarization")?,
            channel_role: channel.try_get("channel_role")?,
            status: channel.try_get("channel_status")?,
            valid_from: channel.try_get("channel_valid_from")?,
            valid_to: channel.try_get("channel_valid_to")?,
            last_seen_snapshot: channel.try_get("channel_last_seen_snapshot")?,
        });
    }

    let state = StationState {
        business_key: row.try_get("business_key")?,
        source_type: row.try_get("source_type")?,
        source_record_id: row.try_get("source_record_id")?,
        permit_number: row.try_get("permit_number")?,
        permit_status: row.try_get("permit_status")?,
        operator_name: row.try_get("operator_name")?,
        station_name: row.try_get("station_name")?,
        station_kind: row.try_get("station_kind")?,
        network_type: row.try_get("network_type")?,
        location: lat.zip(lon).map(|(lat, lon)| GeoPoint { lat, lon }),
        location_name: row.try_get("location_name")?,
        location_precision: row.try_get("location_precision")?,
        teryt_code: row.try_get("teryt_code")?,
        coverage_radius_km: row.try_get("coverage_radius_km")?,
        point_b_location: point_b_lat
            .zip(point_b_lon)
            .map(|(lat, lon)| GeoPoint { lat, lon }),
        link_group_key: row.try_get("link_group_key")?,
        link_length_km: row.try_get("link_length_km")?,
        link_bearing_deg: row.try_get("link_bearing_deg")?,
        callsign: row.try_get("callsign")?,
        status: row.try_get("status")?,
        valid_from: row.try_get("valid_from")?,
        valid_to: row.try_get("valid_to")?,
        first_seen_snapshot: row.try_get("first_seen_snapshot")?,
        last_seen_snapshot: row.try_get("last_seen_snapshot")?,
        last_confirmed_at: row.try_get("last_confirmed_at")?,
        data_quality: row.try_get("data_quality")?,
        occurrence_count: row.try_get("occurrence_count")?,
        source_dataset: row.try_get("source_dataset")?,
        source_file: row.try_get("source_file")?,
        source_url: row.try_get("source_url")?,
        source_license: row.try_get("source_license")?,
        retrieved_at: row.try_get("retrieved_at")?,
        channels,
    };

    Ok(serde_json::to_value(state).expect("station state is serializable"))
}

fn station_diff(before: &Value, after: &Value) -> Value {
    let mut diff = serde_json::Map::new();
    let (Some(before_object), Some(after_object)) = (before.as_object(), after.as_object()) else {
        return Value::Object(diff);
    };

    for (key, value) in after_object {
        if key == "channels" {
            continue;
        }
        if before_object.get(key) != Some(value) {
            diff.insert(key.clone(), value.clone());
        }
    }

    let before_channels = channel_map(before_object.get("channels"));
    let after_channels = channel_map(after_object.get("channels"));

    let mut added: Vec<String> = after_channels
        .keys()
        .filter(|key| !before_channels.contains_key(*key))
        .cloned()
        .collect();
    added.sort();
    // `removed` is a defensive path for a persisted channel that vanishes
    // between the reloads. The writer itself never deletes rows; an omitted
    // channel is `EXPIRED` when `expire` is set and appears under `changed`.
    let mut removed: Vec<String> = before_channels
        .keys()
        .filter(|key| !after_channels.contains_key(*key))
        .cloned()
        .collect();
    removed.sort();
    let mut changed: Vec<String> = after_channels
        .iter()
        .filter(|(key, value)| {
            before_channels
                .get(*key)
                .is_some_and(|before| before != *value)
        })
        .map(|(key, _)| key.clone())
        .collect();
    changed.sort();

    if !added.is_empty() || !removed.is_empty() || !changed.is_empty() {
        diff.insert(
            "channels".to_string(),
            json!({
                "added": added,
                "removed": removed,
                "changed": changed,
            }),
        );
    }

    Value::Object(diff)
}

fn channel_map(value: Option<&Value>) -> HashMap<String, Value> {
    value
        .and_then(Value::as_array)
        .map(|channels| {
            channels
                .iter()
                .filter_map(|channel| {
                    let key = channel.get("channel_key")?.as_str()?.to_string();
                    Some((key, channel.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn effective_registry_status(
    entry: &RegistryEntryDraft,
    snapshot_date: NaiveDate,
) -> StationStatus {
    if entry
        .valid_to
        .is_some_and(|valid_to| valid_to < snapshot_date)
    {
        StationStatus::Expired
    } else {
        entry.status
    }
}

/// One network-site row prepared for a batch upsert.
#[derive(Debug, Serialize)]
struct NetworkSiteBatchRow {
    business_key: String,
    source_type: String,
    source_record_id: Option<String>,
    permit_number: Option<String>,
    operator_id: Option<i32>,
    network_type: String,
    band_min_hz: Option<i64>,
    band_max_hz: Option<i64>,
    center_hz: Option<i64>,
    site_ref: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    teryt_code: Option<String>,
    status: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    source_dataset: Option<String>,
    source_file: Option<String>,
    source_url: Option<String>,
    source_license: Option<String>,
    retrieved_at: Option<String>,
    row_hash: String,
}

impl NetworkSiteBatchRow {
    fn new(
        business_key: &str,
        site: &NetworkSiteDraft,
        operator_id: Option<i32>,
        row_hash: &str,
    ) -> Self {
        Self {
            business_key: business_key.to_string(),
            source_type: site.source_type.as_str().to_string(),
            source_record_id: site.source_record_id.clone(),
            permit_number: site.permit_number.clone(),
            operator_id,
            network_type: site.network_type.as_str().to_string(),
            band_min_hz: site.band_min_hz,
            band_max_hz: site.band_max_hz,
            center_hz: site.center_hz,
            site_ref: site.site_ref.clone(),
            lat: site.location.map(|location| location.lat()),
            lon: site.location.map(|location| location.lon()),
            location_name: site.location_name.clone(),
            teryt_code: site.teryt_code.clone(),
            status: site.status.as_str().to_string(),
            valid_from: site.valid_from,
            valid_to: site.valid_to,
            source_dataset: site.source_dataset.clone(),
            source_file: site.source_file.clone(),
            source_url: site.source_url.clone(),
            source_license: site.source_license.clone(),
            // Postgres keeps microsecond timestamps; truncate here so the
            // JSON round trip matches what a direct bind would store.
            retrieved_at: site
                .retrieved_at
                .map(|value| value.to_rfc3339_opts(SecondsFormat::Micros, true)),
            row_hash: row_hash.to_string(),
        }
    }
}

async fn insert_network_sites_batch(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    rows: &[NetworkSiteBatchRow],
) -> Result<()> {
    let payload = serde_json::to_value(rows).expect("network site batch rows are serializable");
    sqlx::query(
        "INSERT INTO network_sites (\
             business_key, source_type, source_record_id, permit_number, operator_id, \
             network_type, band_min_hz, band_max_hz, center_hz, site_ref, location, \
             location_name, teryt_code, status, valid_from, valid_to, \
             last_seen_snapshot, source_dataset, source_file, source_url, \
             source_license, retrieved_at, row_hash\
         ) \
         SELECT r.business_key, r.source_type, r.source_record_id, r.permit_number, \
                r.operator_id, r.network_type, r.band_min_hz, r.band_max_hz, r.center_hz, \
                r.site_ref, \
                CASE WHEN r.lat IS NULL OR r.lon IS NULL THEN NULL \
                     ELSE ST_SetSRID(ST_MakePoint(r.lon, r.lat), 4326)::geography END, \
                r.location_name, r.teryt_code, r.status::station_status, r.valid_from, \
                r.valid_to, $2::date, r.source_dataset, r.source_file, r.source_url, \
                r.source_license, r.retrieved_at, r.row_hash \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             business_key text, source_type text, source_record_id text, \
             permit_number text, operator_id int, network_type text, band_min_hz bigint, \
             band_max_hz bigint, center_hz bigint, site_ref text, lat float8, lon float8, \
             location_name text, teryt_code text, status text, valid_from date, \
             valid_to date, source_dataset text, source_file text, source_url text, \
             source_license text, retrieved_at timestamptz, row_hash text\
         )",
    )
    .bind(payload)
    .bind(snapshot.snapshot_date)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn update_network_sites_batch(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    rows: &[NetworkSiteBatchRow],
) -> Result<()> {
    let payload = serde_json::to_value(rows).expect("network site batch rows are serializable");
    sqlx::query(
        "UPDATE network_sites AS s SET \
             source_record_id = r.source_record_id, permit_number = r.permit_number, \
             operator_id = r.operator_id, network_type = r.network_type, \
             band_min_hz = r.band_min_hz, band_max_hz = r.band_max_hz, \
             center_hz = r.center_hz, site_ref = r.site_ref, \
             location = CASE WHEN r.lat IS NULL OR r.lon IS NULL THEN NULL \
                             ELSE ST_SetSRID(ST_MakePoint(r.lon, r.lat), 4326)::geography END, \
             location_name = r.location_name, teryt_code = r.teryt_code, \
             status = r.status::station_status, valid_from = r.valid_from, \
             valid_to = r.valid_to, last_seen_snapshot = $2::date, \
             source_dataset = r.source_dataset, source_file = r.source_file, \
             source_url = r.source_url, source_license = r.source_license, \
             retrieved_at = r.retrieved_at, row_hash = r.row_hash \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             business_key text, source_record_id text, permit_number text, \
             operator_id int, network_type text, band_min_hz bigint, band_max_hz bigint, \
             center_hz bigint, site_ref text, lat float8, lon float8, location_name text, \
             teryt_code text, status text, valid_from date, valid_to date, \
             source_dataset text, source_file text, source_url text, \
             source_license text, retrieved_at timestamptz, row_hash text\
         ) \
         WHERE s.business_key = r.business_key",
    )
    .bind(payload)
    .bind(snapshot.snapshot_date)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Refreshes the seen timestamp and provenance of unchanged rows in one batch.
async fn update_network_sites_seen_batch(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    rows: &[NetworkSiteBatchRow],
) -> Result<()> {
    let payload = serde_json::to_value(rows).expect("network site batch rows are serializable");
    sqlx::query(
        "UPDATE network_sites AS s SET \
             last_seen_snapshot = $2::date, retrieved_at = r.retrieved_at, \
             status = r.status::station_status, source_dataset = r.source_dataset, \
             source_file = r.source_file, source_url = r.source_url, \
             source_license = r.source_license \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             business_key text, status text, retrieved_at timestamptz, \
             source_dataset text, source_file text, source_url text, \
             source_license text\
         ) \
         WHERE s.business_key = r.business_key",
    )
    .bind(payload)
    .bind(snapshot.snapshot_date)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn upsert_registry_entry(
    tx: &mut Tx<'_>,
    entry: &RegistryEntryDraft,
    business_key: &str,
    row_hash: &str,
    status: StationStatus,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO registry_entries (\
             business_key, registry_type, permit_number, name, callsign, mmsi, atis, \
             aircraft_type, frequency_min_hz, frequency_max_hz, location_name, status, \
             valid_to, source_type, source_dataset, source_file, source_url, \
             source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::station_status, \
             $13, $14, $15, $16, $17, $18, $19, $20\
         ) ON CONFLICT (business_key) DO UPDATE SET \
             registry_type = EXCLUDED.registry_type, \
             permit_number = EXCLUDED.permit_number, name = EXCLUDED.name, \
             callsign = EXCLUDED.callsign, mmsi = EXCLUDED.mmsi, atis = EXCLUDED.atis, \
             aircraft_type = EXCLUDED.aircraft_type, \
             frequency_min_hz = EXCLUDED.frequency_min_hz, \
             frequency_max_hz = EXCLUDED.frequency_max_hz, \
             location_name = EXCLUDED.location_name, status = EXCLUDED.status, \
             valid_to = EXCLUDED.valid_to, source_type = EXCLUDED.source_type, \
             source_dataset = EXCLUDED.source_dataset, \
             source_file = EXCLUDED.source_file, source_url = EXCLUDED.source_url, \
             source_license = EXCLUDED.source_license, \
             retrieved_at = EXCLUDED.retrieved_at, row_hash = EXCLUDED.row_hash",
    )
    .bind(business_key)
    .bind(entry.registry_type.as_str())
    .bind(&entry.permit_number)
    .bind(&entry.name)
    .bind(&entry.callsign)
    .bind(&entry.mmsi)
    .bind(&entry.atis)
    .bind(&entry.aircraft_type)
    .bind(entry.frequency_min_hz)
    .bind(entry.frequency_max_hz)
    .bind(&entry.location_name)
    .bind(status.as_str())
    .bind(entry.valid_to)
    .bind(entry.source_type.as_str())
    .bind(&entry.source_dataset)
    .bind(&entry.source_file)
    .bind(&entry.source_url)
    .bind(&entry.source_license)
    .bind(entry.retrieved_at)
    .bind(row_hash)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn upsert_pkp_line(tx: &mut Tx<'_>, line: &PkpLineRow) -> Result<()> {
    sqlx::query(
        "INSERT INTO pkp_lines (\
             line_number, name, start_point, start_km, end_point, end_km, notes, \
             source, source_url, valid_from, valid_to\
         ) VALUES (\
             $1, $2, $3, $4::numeric, $5, $6::numeric, $7, $8, $9, $10, $11\
         ) ON CONFLICT (line_number) DO UPDATE SET \
             name = EXCLUDED.name, start_point = EXCLUDED.start_point, \
             start_km = EXCLUDED.start_km, end_point = EXCLUDED.end_point, \
             end_km = EXCLUDED.end_km, notes = EXCLUDED.notes, \
             source = EXCLUDED.source, source_url = EXCLUDED.source_url, \
             valid_from = EXCLUDED.valid_from, valid_to = EXCLUDED.valid_to",
    )
    .bind(&line.line_number)
    .bind(&line.name)
    .bind(&line.start_point)
    .bind(line.start_km)
    .bind(&line.end_point)
    .bind(line.end_km)
    .bind(&line.notes)
    .bind(&line.source)
    .bind(&line.source_url)
    .bind(line.valid_from)
    .bind(line.valid_to)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn upsert_reference_channel(tx: &mut Tx<'_>, channel: &ReferenceChannelRow) -> Result<()> {
    let confidence = match channel.confidence.trim() {
        "" => "MEDIUM",
        value => value,
    };
    sqlx::query(
        "INSERT INTO reference_channels (\
             channel_group, channel_name, freq_hz, bandwidth_hz, mode, description, \
             geometry, line_ids, source, source_url, license, confidence, reviewed_at, \
             valid_from, valid_to\
         ) VALUES (\
             $1, $2, $3, $4, $5, $6, ST_GeomFromText($7::text, 4326), $8, $9, $10, \
             $11, $12, now(), $13, $14\
         ) ON CONFLICT (channel_group, channel_name, freq_hz) DO UPDATE SET \
             bandwidth_hz = EXCLUDED.bandwidth_hz, mode = EXCLUDED.mode, \
             description = EXCLUDED.description, geometry = EXCLUDED.geometry, \
             line_ids = EXCLUDED.line_ids, \
             source = EXCLUDED.source, source_url = EXCLUDED.source_url, \
             license = EXCLUDED.license, confidence = EXCLUDED.confidence, \
             reviewed_at = now(), valid_from = EXCLUDED.valid_from, \
             valid_to = EXCLUDED.valid_to",
    )
    .bind(&channel.channel_group)
    .bind(&channel.channel_name)
    .bind(channel.freq_hz)
    .bind(channel.bandwidth_hz)
    .bind(&channel.mode)
    .bind(&channel.description)
    .bind(&channel.geometry)
    .bind(&channel.line_ids)
    .bind(&channel.source)
    .bind(&channel.source_url)
    .bind(&channel.license)
    .bind(confidence)
    .bind(channel.valid_from)
    .bind(channel.valid_to)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn station_diff_reports_removed_channels() {
        let before = json!({
            "station_name": "Alpha",
            "channels": [
                {"channel_key": "channel-kept", "status": "ACTIVE"},
                {"channel_key": "channel-removed", "status": "ACTIVE"}
            ]
        });
        let after = json!({
            "station_name": "Alpha",
            "channels": [
                {"channel_key": "channel-kept", "status": "ACTIVE"}
            ]
        });

        let diff = station_diff(&before, &after);

        assert_eq!(
            diff["channels"]["removed"],
            json!(["channel-removed"]),
            "a channel absent from the after state must be reported as removed"
        );
        assert_eq!(
            diff["channels"]["added"],
            json!([]),
            "a removed channel must not be reported as added"
        );
        assert_eq!(
            diff["channels"]["changed"],
            json!([]),
            "a removed channel must not be reported as changed"
        );
        assert!(
            diff.get("station_name").is_none(),
            "unchanged station fields stay out of the diff"
        );
    }
}
