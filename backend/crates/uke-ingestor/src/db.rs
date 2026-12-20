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
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::bip::{PLK_LICENSE, UKE_BIP_LICENSE};
use crate::dane::{DANE_LICENSE, Snapshot};
use crate::drafts::{ParsedStation, PkpGsmRRow, PkpLineRow, ReferenceChannelRow, RunCounts};
use crate::error::Result;
use crate::progress::{
    CHANNEL_BATCH_MAX, DEFAULT_BATCH_SIZE, HISTORY_BATCH_MAX, MAX_BATCH_SIZE, ProgressDelta,
    ProgressReporter, SOURCE_BATCH_MAX, STATION_BATCH_MAX,
};
use crate::sources::Source;

type Tx<'a> = Transaction<'a, Postgres>;

/// Splits `items` into slices of at most `size` elements.
///
/// The batch size is already clamped by [`DbWriter::with_batch_size`], but a
/// zero size is treated as one so this helper is safe on its own.
fn chunks<T>(items: &[T], size: usize) -> impl Iterator<Item = &[T]> {
    items.chunks(size.max(1))
}

fn license_for_source(source: Source) -> &'static str {
    match source {
        Source::Airport | Source::Registry => UKE_BIP_LICENSE,
        Source::Pkp => PLK_LICENSE,
        _ => DANE_LICENSE,
    }
}

fn inferred_filename(source: Source, dataset_id: &str, resource_url: &str) -> String {
    let path = resource_url
        .split(['?', '#'])
        .next()
        .unwrap_or(resource_url);
    let last = path.rsplit('/').next().unwrap_or_default();
    if !last.is_empty() && last != "file" && last.contains('.') {
        return last.to_string();
    }
    if let Some((_, rest)) = path.split_once("/resources/") {
        let id = rest.split('/').next().unwrap_or_default();
        if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) {
            return format!("{dataset_id}-{id}.{}", source.format());
        }
    }
    format!("{dataset_id}.{}", source.format())
}

fn extension_of(filename: &str) -> Option<&str> {
    let (_, extension) = filename.rsplit_once('.')?;
    (!extension.is_empty()).then_some(extension)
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
    /// The quality counters are always written, including zero, so new runs are
    /// distinguishable from historical runs whose columns remain NULL.
    pub async fn finish_run(&self, run_id: i64, counts: RunCounts) -> Result<()> {
        sqlx::query(
            "UPDATE ingest_runs SET status = 'SUCCEEDED', phase = 'DONE', \
                 rows_read = $2, \
                 rows_total = COALESCE(rows_total, $2), \
                 rows_processed = COALESCE(rows_total, $2), \
                 rows_inserted = $3, rows_updated = $4, rows_expired = $5, \
                 rows_skipped = $6, rows_deduplicated = $7, \
                 last_progress_at = now(), finished_at = now() \
             WHERE id = $1",
        )
        .bind(run_id)
        .bind(counts.rows_read as i64)
        .bind(counts.inserted as i64)
        .bind(counts.updated as i64)
        .bind(counts.expired as i64)
        .bind(counts.rows_skipped as i64)
        .bind(counts.rows_deduplicated as i64)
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

    /// Loads the newest snapshot attempt metadata per dataset for a source.
    ///
    /// Every ingest attempt is included (not only `SUCCEEDED`), so a failed or
    /// pending newer snapshot is retried after a 304 discovery response instead
    /// of being masked by an older successful snapshot. The newest
    /// `snapshot_date` wins before `started_at`/`id`, so a later failed
    /// backfill of an older `--snapshot` date cannot mask the newer snapshot in
    /// a subsequent normal run. When `snapshot_date` is provided, history for
    /// that exact date is searched so `--snapshot` and `--force --snapshot`
    /// backfills still work after 304.
    ///
    /// `ingest_runs` does not store the discovery metadata (`title`, original
    /// `filename`), so reconstructed snapshots synthesize those fields:
    /// `filename` is inferred from the resource URL path (falling back to
    /// `{dataset_id}.{source.format()}`), `format` comes from the inferred
    /// extension or source default, `title` is `dataset_id`, and `license` is
    /// the deterministic source licence. `source`, `dataset_id`, `snapshot_date`
    /// and `resource_url` are preserved exactly; only download/archive labels
    /// may differ from a fresh discovery.
    pub async fn latest_snapshot_candidates(
        &self,
        source_type: &str,
        snapshot_date: Option<NaiveDate>,
    ) -> Result<Vec<Snapshot>> {
        let Some(source) = Source::all()
            .iter()
            .copied()
            .find(|source| source.as_str() == source_type)
        else {
            return Ok(Vec::new());
        };

        let rows: Vec<(String, NaiveDate, String)> = sqlx::query_as(
            "SELECT DISTINCT ON (dataset_id) dataset_id, snapshot_date, resource_url \
             FROM ingest_runs \
             WHERE source_type = $1 \
               AND (status = 'SUCCEEDED' OR status = 'FAILED' OR status = 'RUNNING') \
               AND ($2::date IS NULL OR snapshot_date = $2) \
               AND dataset_id IS NOT NULL \
               AND snapshot_date IS NOT NULL \
               AND resource_url IS NOT NULL \
             ORDER BY dataset_id, snapshot_date DESC, started_at DESC, id DESC",
        )
        .bind(source_type)
        .bind(snapshot_date)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|(dataset_id, snapshot_date, resource_url)| {
                let filename = inferred_filename(source, &dataset_id, &resource_url);
                let format = extension_of(&filename)
                    .unwrap_or_else(|| source.format())
                    .to_string();
                Snapshot {
                    source,
                    dataset_id: dataset_id.clone(),
                    snapshot_date,
                    resource_url,
                    filename,
                    format,
                    title: dataset_id,
                    license: license_for_source(source).to_string(),
                }
            })
            .collect())
    }

    /// Reports whether this source already has any successful ingest run.
    pub async fn has_successful_snapshot(&self, source_type: &str) -> Result<bool> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS( \
                 SELECT 1 FROM ingest_runs \
                 WHERE source_type = $1 AND status = 'SUCCEEDED' \
             )",
        )
        .bind(source_type)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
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
        reset_seen_channels(&mut tx).await?;

        for batch in chunks(&stations, self.batch_size().min(STATION_BATCH_MAX)) {
            // `INSERT ... ON CONFLICT` and the seen-key insert cannot process
            // one business key twice, so collapse duplicates in the batch
            // first. The pipeline deduplicates already; direct writer callers
            // get last-row-wins semantics.
            let mut deduped: HashMap<String, &ParsedStation> = HashMap::new();
            for parsed in batch {
                deduped.insert(keys::business_key(&parsed.station), parsed);
            }
            if deduped.is_empty() {
                continue;
            }

            let keys: Vec<String> = deduped.keys().cloned().collect();
            mark_seen_stations(&mut tx, &keys).await?;
            let existing: HashMap<String, (Uuid, String, String)> =
                sqlx::query_as::<_, (Uuid, String, String, String)>(
                    "SELECT id, business_key::text, row_hash, status::text \
                 FROM stations WHERE business_key = ANY($1::char(64)[])",
                )
                .bind(&keys)
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|(id, business_key, row_hash, status)| {
                    (business_key.trim().to_string(), (id, row_hash, status))
                })
                .collect();

            let names: Vec<String> = deduped
                .values()
                .filter_map(|parsed| parsed.station.operator_name.clone())
                .collect();
            let operators = load_or_create_operators(&mut tx, &names).await?;

            let mut new_rows = Vec::new();
            let mut modified_rows = Vec::new();
            let mut seen_rows = Vec::new();
            let mut reactivating_ids = HashSet::new();
            let mut history_ids = Vec::new();
            let mut effective_by_key = HashMap::with_capacity(deduped.len());

            for (business_key, parsed) in deduped {
                let existing = existing.get(&business_key);
                let mut effective = parsed.clone();
                if existing.is_some_and(|(_, _, status)| status == "CONFIRMED_DEAD") {
                    effective.station.status = StationStatus::ConfirmedDead;
                    for channel in &mut effective.station.channels {
                        channel.status = StationStatus::ConfirmedDead;
                    }
                }

                let row_hash = keys::station_row_hash(&effective.station);
                let operator_id =
                    operator_id(&operators, effective.station.operator_name.as_deref());
                let row = match existing {
                    None => StationBatchRow::new(
                        None,
                        &business_key,
                        &effective.station,
                        operator_id,
                        &row_hash,
                        snapshot.snapshot_date,
                    ),
                    Some((station_id, existing_hash, existing_status)) => {
                        let same_row = existing_hash == &row_hash;
                        let reactivating = same_row
                            && existing_status == "EXPIRED"
                            && effective.station.status == StationStatus::Active;
                        if !same_row || reactivating {
                            history_ids.push(*station_id);
                        }
                        if reactivating {
                            reactivating_ids.insert(*station_id);
                        }
                        StationBatchRow::new(
                            Some(*station_id),
                            &business_key,
                            &effective.station,
                            operator_id,
                            &row_hash,
                            snapshot.snapshot_date,
                        )
                    }
                };
                match existing {
                    None => new_rows.push(row),
                    Some((_, existing_hash, _)) if existing_hash == &row_hash => {
                        seen_rows.push(row)
                    }
                    Some(_) => modified_rows.push(row),
                }
                effective_by_key.insert(business_key, effective);
            }

            // Capture every changed station's persisted before state before
            // any batch updates run.
            let mut before_states = load_station_states(&mut tx, &history_ids).await?;
            let inserted_ids = insert_stations_batch(&mut tx, &new_rows).await?;
            update_stations_batch(&mut tx, &modified_rows).await?;
            update_stations_seen_batch(&mut tx, &seen_rows).await?;

            let mut station_ids_by_key: HashMap<String, Uuid> = existing
                .iter()
                .map(|(business_key, (station_id, _, _))| (business_key.clone(), *station_id))
                .collect();
            station_ids_by_key.extend(inserted_ids.iter().map(|(key, id)| (key.clone(), *id)));

            let mut channel_rows = Vec::new();
            let mut source_rows = Vec::new();
            let mut batch_station_ids = Vec::with_capacity(effective_by_key.len());
            for (business_key, effective) in &effective_by_key {
                let station_id = station_ids_by_key[business_key];
                batch_station_ids.push(station_id);
                for channel in &effective.station.channels {
                    channel_rows.push((station_id, channel.clone()));
                }
                for source in &effective.sources {
                    source_rows.push((station_id, source.clone()));
                }
            }
            write_channels_batch(&mut tx, snapshot, &channel_rows, &batch_station_ids, expire)
                .await?;
            write_sources_batch(&mut tx, &source_rows).await?;

            // Read the persisted rows so history carries the values the
            // state-history triggers record (snapshot defaults for first/last
            // seen, not the draft's parse-time values).
            let mut after_ids: Vec<Uuid> = inserted_ids.values().copied().collect();
            after_ids.extend(&history_ids);
            let mut after_states = load_station_states(&mut tx, &after_ids).await?;

            let mut history_rows = Vec::with_capacity(inserted_ids.len() + history_ids.len());
            for station_id in inserted_ids.values() {
                let after = after_states
                    .remove(station_id)
                    .ok_or(sqlx::Error::RowNotFound)?;
                history_rows.push(HistoryBatchRow {
                    station_id: *station_id,
                    snapshot_date: snapshot.snapshot_date,
                    action: "CREATED".to_string(),
                    before: None,
                    after,
                    diff: json!({}),
                    ingest_run_id: run_id,
                });
            }
            for station_id in &history_ids {
                let before = before_states
                    .remove(station_id)
                    .ok_or(sqlx::Error::RowNotFound)?;
                let after = after_states
                    .remove(station_id)
                    .ok_or(sqlx::Error::RowNotFound)?;
                let diff = station_diff(&before, &after);
                let action = if reactivating_ids.contains(station_id) {
                    "REACTIVATED"
                } else {
                    "MODIFIED"
                };
                history_rows.push(HistoryBatchRow {
                    station_id: *station_id,
                    snapshot_date: snapshot.snapshot_date,
                    action: action.to_string(),
                    before: Some(before),
                    after,
                    diff,
                    ingest_run_id: run_id,
                });
            }
            insert_history_batch(&mut tx, &history_rows).await?;

            let inserted = new_rows.len();
            let updated = modified_rows.len() + reactivating_ids.len();
            counts.inserted += inserted;
            counts.updated += updated;
            if let Some(progress) = self.progress() {
                progress
                    .record(ProgressDelta {
                        processed: batch.len(),
                        inserted,
                        updated,
                        expired: 0,
                    })
                    .await;
            }
        }

        if expire {
            let expired = expire_stations_batch(&mut tx, snapshot, run_id).await?;
            counts.expired += expired;
            if let Some(progress) = self.progress() {
                progress
                    .record(ProgressDelta {
                        expired,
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
                        processed: batch.len(),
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

        for batch in chunks(&entries, self.batch_size()) {
            let (inserted, updated) = write_registry_batch(&mut tx, snapshot, batch).await?;
            counts.inserted += inserted;
            counts.updated += updated;
            if let Some(progress) = self.progress() {
                progress
                    .record(ProgressDelta {
                        processed: batch.len(),
                        inserted,
                        updated,
                        expired: 0,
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

        for batch in chunks(&lines, self.batch_size()) {
            let (inserted, updated) = write_pkp_lines_batch(&mut tx, batch).await?;
            counts.inserted += inserted;
            counts.updated += updated;
            if let Some(progress) = self.progress() {
                progress
                    .record(ProgressDelta {
                        processed: batch.len(),
                        inserted,
                        updated,
                        expired: 0,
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

        for batch in chunks(&segments, self.batch_size()) {
            let (inserted, updated) = write_pkp_gsm_r_batch(&mut tx, batch).await?;
            counts.inserted += inserted;
            counts.updated += updated;
            if let Some(progress) = self.progress() {
                progress
                    .record(ProgressDelta {
                        processed: batch.len(),
                        inserted,
                        updated,
                        expired: 0,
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

        for batch in chunks(&channels, self.batch_size()) {
            let (inserted, updated) = write_reference_channels_batch(&mut tx, batch).await?;
            counts.inserted += inserted;
            counts.updated += updated;
            if let Some(progress) = self.progress() {
                progress
                    .record(ProgressDelta {
                        processed: batch.len(),
                        inserted,
                        updated,
                        expired: 0,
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

async fn reset_seen_channels(tx: &mut Tx<'_>) -> Result<()> {
    sqlx::query(
        "CREATE TEMP TABLE IF NOT EXISTS ingest_seen_channels \
         (station_id uuid, channel_key char(64), PRIMARY KEY (station_id, channel_key))",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query("TRUNCATE ingest_seen_channels")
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

/// One station row prepared for a batch insert or update.
#[derive(Debug, Serialize)]
struct StationBatchRow {
    id: Option<Uuid>,
    business_key: String,
    source_type: String,
    source_record_id: Option<String>,
    permit_number: Option<String>,
    permit_status: Option<String>,
    operator_id: Option<i32>,
    station_name: Option<String>,
    station_kind: String,
    network_type: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    location_precision: String,
    teryt_code: Option<String>,
    coverage_radius_km: Option<f64>,
    point_b_lat: Option<f64>,
    point_b_lon: Option<f64>,
    link_group_key: Option<String>,
    link_length_km: Option<f64>,
    link_bearing_deg: Option<f64>,
    callsign: Option<String>,
    status: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    first_seen_snapshot: Option<NaiveDate>,
    last_seen_snapshot: Option<NaiveDate>,
    data_quality: String,
    occurrence_count: i32,
    source_dataset: Option<String>,
    source_file: Option<String>,
    source_url: Option<String>,
    source_license: Option<String>,
    retrieved_at: Option<String>,
    row_hash: String,
}

impl StationBatchRow {
    fn new(
        id: Option<Uuid>,
        business_key: &str,
        station: &StationDraft,
        operator_id: Option<i32>,
        row_hash: &str,
        snapshot_date: NaiveDate,
    ) -> Self {
        Self {
            id,
            business_key: business_key.to_string(),
            source_type: station.source_type.as_str().to_string(),
            source_record_id: station.source_record_id.clone(),
            permit_number: station.permit_number.clone(),
            permit_status: station.permit_status.clone(),
            operator_id,
            station_name: station.station_name.clone(),
            station_kind: station.station_kind.as_str().to_string(),
            network_type: station.network_type.clone(),
            lat: station.location.map(|location| location.lat()),
            lon: station.location.map(|location| location.lon()),
            location_name: station.location_name.clone(),
            location_precision: station.location_precision.as_str().to_string(),
            teryt_code: station.teryt_code.clone(),
            coverage_radius_km: station.coverage_radius_km,
            point_b_lat: station.point_b_location.map(|location| location.lat()),
            point_b_lon: station.point_b_location.map(|location| location.lon()),
            link_group_key: station.link_group_key.clone(),
            link_length_km: station.link_length_km,
            link_bearing_deg: station.link_bearing_deg,
            callsign: station.callsign.clone(),
            status: station.status.as_str().to_string(),
            valid_from: station.valid_from,
            valid_to: station.valid_to,
            first_seen_snapshot: Some(snapshot_date),
            last_seen_snapshot: Some(snapshot_date),
            data_quality: station.data_quality.as_str().to_string(),
            occurrence_count: station.occurrence_count as i32,
            source_dataset: station.source_dataset.clone(),
            source_file: station.source_file.clone(),
            source_url: station.source_url.clone(),
            source_license: station.source_license.clone(),
            // Postgres keeps microsecond timestamps; truncate here so the
            // JSON round trip matches what a direct bind would store.
            retrieved_at: station
                .retrieved_at
                .map(|value| value.to_rfc3339_opts(SecondsFormat::Micros, true)),
            row_hash: row_hash.to_string(),
        }
    }
}

/// One channel row prepared for a batch upsert.
#[derive(Debug, Serialize)]
struct ChannelBatchRow {
    station_id: Uuid,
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
    last_seen_snapshot: NaiveDate,
    row_hash: String,
}

/// One station-source row prepared for a batch upsert.
#[derive(Debug, Serialize)]
struct SourceBatchRow {
    station_id: Uuid,
    source_type: String,
    source_record_id: Option<String>,
    source_dataset: Option<String>,
    source_file: Option<String>,
    source_url: Option<String>,
    source_license: Option<String>,
    retrieved_at: Option<String>,
    raw: Value,
    row_hash: String,
    occurrence_count: i32,
}

async fn insert_stations_batch(
    tx: &mut Tx<'_>,
    rows: &[StationBatchRow],
) -> Result<HashMap<String, Uuid>> {
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let payload = serde_json::to_value(rows).expect("station batch rows are serializable");
    let inserted: Vec<(Uuid, String)> = sqlx::query_as(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, permit_number, permit_status, \
             operator_id, station_name, station_kind, network_type, location, \
             location_name, location_precision, teryt_code, coverage_radius_km, \
             point_b_location, link_group_key, link_length_km, link_bearing_deg, \
             callsign, status, valid_from, valid_to, first_seen_snapshot, \
             last_seen_snapshot, last_confirmed_at, data_quality, occurrence_count, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) \
         SELECT r.business_key, r.source_type, r.source_record_id, r.permit_number, \
                r.permit_status, r.operator_id, r.station_name, r.station_kind, \
                r.network_type, \
                CASE WHEN r.lat IS NULL OR r.lon IS NULL THEN NULL \
                     ELSE ST_SetSRID(ST_MakePoint(r.lon, r.lat), 4326)::geography END, \
                r.location_name, r.location_precision::location_precision, r.teryt_code, \
                r.coverage_radius_km::numeric, \
                CASE WHEN r.point_b_lat IS NULL OR r.point_b_lon IS NULL THEN NULL \
                     ELSE ST_SetSRID(ST_MakePoint(r.point_b_lon, r.point_b_lat), 4326)::geography END, \
                r.link_group_key, r.link_length_km::numeric, \
                r.link_bearing_deg::numeric, r.callsign, r.status::station_status, \
                r.valid_from, r.valid_to, r.first_seen_snapshot, \
                r.last_seen_snapshot, now(), \
                r.data_quality::data_quality, r.occurrence_count, r.source_dataset, \
                r.source_file, r.source_url, r.source_license, r.retrieved_at, r.row_hash \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             id uuid, business_key text, source_type text, source_record_id text, \
             permit_number text, permit_status text, operator_id int, station_name text, \
             station_kind text, network_type text, lat float8, lon float8, \
             location_name text, location_precision text, teryt_code text, \
             coverage_radius_km float8, point_b_lat float8, point_b_lon float8, \
             link_group_key text, link_length_km float8, link_bearing_deg float8, \
             callsign text, status text, valid_from date, valid_to date, \
             first_seen_snapshot date, last_seen_snapshot date, data_quality text, \
             occurrence_count int, source_dataset text, source_file text, source_url text, \
             source_license text, retrieved_at timestamptz, row_hash text\
         ) \
         RETURNING id, business_key",
    )
    .bind(payload)
    .fetch_all(&mut **tx)
    .await?;
    Ok(inserted
        .into_iter()
        .map(|(id, business_key)| (business_key.trim().to_string(), id))
        .collect())
}

async fn update_stations_batch(tx: &mut Tx<'_>, rows: &[StationBatchRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let payload = serde_json::to_value(rows).expect("station batch rows are serializable");
    sqlx::query(
        "UPDATE stations AS s SET \
             source_record_id = r.source_record_id, permit_number = r.permit_number, \
             permit_status = r.permit_status, operator_id = r.operator_id, \
             station_name = r.station_name, station_kind = r.station_kind, \
             network_type = r.network_type, \
             location = CASE WHEN r.lat IS NULL OR r.lon IS NULL THEN NULL \
                             ELSE ST_SetSRID(ST_MakePoint(r.lon, r.lat), 4326)::geography END, \
             location_name = r.location_name, \
             location_precision = r.location_precision::location_precision, \
             teryt_code = r.teryt_code, coverage_radius_km = r.coverage_radius_km::numeric, \
             point_b_location = CASE WHEN r.point_b_lat IS NULL OR r.point_b_lon IS NULL \
                                     THEN NULL \
                                     ELSE ST_SetSRID(ST_MakePoint(r.point_b_lon, r.point_b_lat), 4326)::geography END, \
             link_group_key = r.link_group_key, link_length_km = r.link_length_km::numeric, \
             link_bearing_deg = r.link_bearing_deg::numeric, callsign = r.callsign, \
             status = r.status::station_status, valid_from = r.valid_from, \
             valid_to = r.valid_to, \
             first_seen_snapshot = COALESCE(s.first_seen_snapshot, r.first_seen_snapshot), \
             last_seen_snapshot = r.last_seen_snapshot, \
             last_confirmed_at = now(), data_quality = r.data_quality::data_quality, \
             occurrence_count = r.occurrence_count, source_dataset = r.source_dataset, \
             source_file = r.source_file, source_url = r.source_url, \
             source_license = r.source_license, retrieved_at = r.retrieved_at, \
             row_hash = r.row_hash \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             id uuid, source_record_id text, permit_number text, permit_status text, \
             operator_id int, station_name text, station_kind text, network_type text, \
             lat float8, lon float8, location_name text, location_precision text, \
             teryt_code text, coverage_radius_km float8, point_b_lat float8, \
             point_b_lon float8, link_group_key text, link_length_km float8, \
             link_bearing_deg float8, callsign text, status text, valid_from date, \
             valid_to date, first_seen_snapshot date, last_seen_snapshot date, \
             data_quality text, occurrence_count int, source_dataset text, \
             source_file text, source_url text, source_license text, \
             retrieved_at timestamptz, row_hash text\
         ) \
         WHERE s.id = r.id",
    )
    .bind(payload)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Refreshes the seen timestamp and mutable counters of unchanged rows.
async fn update_stations_seen_batch(tx: &mut Tx<'_>, rows: &[StationBatchRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let payload = serde_json::to_value(rows).expect("station batch rows are serializable");
    sqlx::query(
        "UPDATE stations AS s SET \
             last_seen_snapshot = r.last_seen_snapshot, \
             last_confirmed_at = now(), occurrence_count = r.occurrence_count, \
             retrieved_at = r.retrieved_at, \
             status = CASE WHEN s.status = 'EXPIRED' THEN r.status::station_status \
                           ELSE s.status END \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             id uuid, status text, last_seen_snapshot date, occurrence_count int, \
             retrieved_at timestamptz\
         ) \
         WHERE s.id = r.id",
    )
    .bind(payload)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn write_channels_batch(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    rows: &[(Uuid, ChannelDraft)],
    station_ids: &[Uuid],
    expire: bool,
) -> Result<()> {
    // `ON CONFLICT DO UPDATE` cannot touch one row twice in a single INSERT,
    // so collapse duplicate channel keys first. The last input row wins.
    let mut deduped: HashMap<(Uuid, String), &ChannelDraft> = HashMap::new();
    for (station_id, channel) in rows {
        deduped.insert((*station_id, keys::channel_key(channel)), channel);
    }
    let batch: Vec<ChannelBatchRow> = deduped
        .into_iter()
        .map(|((station_id, channel_key), channel)| ChannelBatchRow {
            station_id,
            channel_key,
            freq_tx_hz: channel.freq_tx_hz,
            freq_rx_hz: channel.freq_rx_hz,
            bandwidth_hz: channel.bandwidth_hz,
            emission_code: channel.emission_code.clone(),
            modulation: channel.modulation.as_str().to_string(),
            is_digital: channel.is_digital,
            modulation_source: channel.modulation_source.as_str().to_string(),
            erp_dbw: channel.erp_dbw,
            erp_watts: channel.erp_watts,
            eirp_dbm: channel.eirp_dbm,
            antenna_height_agl: channel.antenna_height_agl,
            azimuth_deg: channel.azimuth_deg,
            elevation_deg: channel.elevation_deg,
            antenna_gain_db: channel.antenna_gain_db,
            polarization: channel.polarization.map(|value| value.as_str().to_string()),
            channel_role: channel.channel_role.as_str().to_string(),
            status: channel.status.as_str().to_string(),
            valid_from: channel.valid_from,
            valid_to: channel.valid_to,
            last_seen_snapshot: snapshot.snapshot_date,
            row_hash: keys::channel_row_hash(channel),
        })
        .collect();

    for batch in chunks(&batch, CHANNEL_BATCH_MAX) {
        let payload = serde_json::to_value(batch).expect("channel batch rows are serializable");
        sqlx::query(
            "INSERT INTO station_channels (\
                 station_id, channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, \
                 emission_code, modulation, is_digital, modulation_source, erp_dbw, \
                 erp_watts, eirp_dbm, antenna_height_agl, azimuth_deg, elevation_deg, \
                 antenna_gain_db, polarization, channel_role, status, valid_from, \
                 valid_to, last_seen_snapshot, row_hash\
             ) \
             SELECT r.station_id, r.channel_key, r.freq_tx_hz, r.freq_rx_hz, \
                    r.bandwidth_hz, r.emission_code, r.modulation, r.is_digital, \
                    r.modulation_source, r.erp_dbw::numeric, r.erp_watts::numeric, \
                    r.eirp_dbm::numeric, r.antenna_height_agl::numeric, \
                    r.azimuth_deg::numeric, r.elevation_deg::numeric, \
                    r.antenna_gain_db::numeric, r.polarization, r.channel_role, \
                    r.status::station_status, r.valid_from, r.valid_to, \
                    r.last_seen_snapshot, r.row_hash \
             FROM jsonb_to_recordset($1::jsonb) AS r(\
                 station_id uuid, channel_key text, freq_tx_hz bigint, freq_rx_hz bigint, \
                 bandwidth_hz int, emission_code text, modulation text, is_digital boolean, \
                 modulation_source text, erp_dbw float8, erp_watts float8, \
                 eirp_dbm float8, antenna_height_agl float8, azimuth_deg float8, \
                 elevation_deg float8, antenna_gain_db float8, polarization text, \
                 channel_role text, status text, valid_from date, valid_to date, \
                 last_seen_snapshot date, row_hash text\
             ) \
             ON CONFLICT (station_id, channel_key) DO UPDATE SET \
                 freq_tx_hz = EXCLUDED.freq_tx_hz, \
                 freq_rx_hz = EXCLUDED.freq_rx_hz, \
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
        .bind(payload)
        .execute(&mut **tx)
        .await?;

        let seen_station_ids: Vec<Uuid> = batch.iter().map(|row| row.station_id).collect();
        let seen_channel_keys: Vec<String> =
            batch.iter().map(|row| row.channel_key.clone()).collect();
        sqlx::query(
            "INSERT INTO ingest_seen_channels (station_id, channel_key) \
             SELECT * FROM UNNEST($1::uuid[], $2::text[]) ON CONFLICT DO NOTHING",
        )
        .bind(&seen_station_ids)
        .bind(&seen_channel_keys)
        .execute(&mut **tx)
        .await?;
    }

    if expire && !station_ids.is_empty() {
        // The ingestor never physically deletes a channel. Channels absent from
        // a complete snapshot are marked `EXPIRED`, so persisted state keeps
        // the row and history records a status change instead of a removal.
        sqlx::query(
            "UPDATE station_channels c SET status = 'EXPIRED' \
             WHERE c.station_id = ANY($1::uuid[]) AND c.status = 'ACTIVE' \
               AND NOT EXISTS (SELECT 1 FROM ingest_seen_channels seen \
                               WHERE seen.station_id = c.station_id \
                                 AND seen.channel_key = c.channel_key)",
        )
        .bind(station_ids)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn write_sources_batch(
    tx: &mut Tx<'_>,
    rows: &[(Uuid, core_models::models::SourceDraft)],
) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }

    // One INSERT cannot touch the same unique source identity twice, and an
    // UPDATE ... FROM with duplicate matches would be nondeterministic. Fold
    // the rows by identity first, keeping the last draft, then bound the
    // statement size independently of the station batch.
    let mut deduped: HashMap<(Uuid, String, String, String), SourceBatchRow> = HashMap::new();
    for (station_id, source) in rows {
        let row = SourceBatchRow {
            station_id: *station_id,
            source_type: source.source_type.as_str().to_string(),
            source_record_id: source.source_record_id.clone(),
            source_dataset: source.source_dataset.clone(),
            source_file: source.source_file.clone(),
            source_url: source.source_url.clone(),
            source_license: source.source_license.clone(),
            retrieved_at: source
                .retrieved_at
                .map(|value| value.to_rfc3339_opts(SecondsFormat::Micros, true)),
            raw: source.raw.clone(),
            row_hash: keys::source_row_hash(source),
            occurrence_count: source.occurrence_count as i32,
        };
        let key = (
            row.station_id,
            row.source_type.clone(),
            row.source_record_id.clone().unwrap_or_default(),
            row.row_hash.clone(),
        );
        deduped.insert(key, row);
    }

    let batch: Vec<SourceBatchRow> = deduped.into_values().collect();
    for chunk in chunks(&batch, SOURCE_BATCH_MAX) {
        let payload = serde_json::to_value(chunk).expect("source batch rows are serializable");
        sqlx::query(
            "INSERT INTO station_sources (\
                 station_id, source_type, source_record_id, source_dataset, source_file, \
                 source_url, source_license, retrieved_at, raw, row_hash, occurrence_count\
             ) \
             SELECT r.station_id, r.source_type, r.source_record_id, r.source_dataset, \
                    r.source_file, r.source_url, r.source_license, r.retrieved_at, r.raw, \
                    r.row_hash, r.occurrence_count \
             FROM jsonb_to_recordset($1::jsonb) AS r(\
                 station_id uuid, source_type text, source_record_id text, \
                 source_dataset text, source_file text, source_url text, \
                 source_license text, retrieved_at timestamptz, raw jsonb, row_hash text, \
                 occurrence_count int\
             ) \
             ON CONFLICT DO NOTHING",
        )
        .bind(&payload)
        .execute(&mut **tx)
        .await?;

        sqlx::query(
            "UPDATE station_sources AS s \
             SET occurrence_count = r.occurrence_count, raw = r.raw, \
                 retrieved_at = r.retrieved_at \
             FROM jsonb_to_recordset($1::jsonb) AS r(\
                 station_id uuid, source_type text, source_record_id text, \
                 retrieved_at timestamptz, raw jsonb, row_hash text, occurrence_count int\
             ) \
             WHERE s.station_id = r.station_id AND s.source_type = r.source_type \
               AND COALESCE(s.source_record_id, '') = COALESCE(r.source_record_id, '') \
               AND s.row_hash = r.row_hash",
        )
        .bind(&payload)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// One station-history row prepared for a batch insert.
#[derive(Debug, Serialize)]
struct HistoryBatchRow {
    station_id: Uuid,
    snapshot_date: NaiveDate,
    action: String,
    before: Option<Value>,
    after: Value,
    diff: Value,
    ingest_run_id: i64,
}

async fn insert_history_batch(tx: &mut Tx<'_>, rows: &[HistoryBatchRow]) -> Result<()> {
    for batch in chunks(rows, HISTORY_BATCH_MAX) {
        let payload = serde_json::to_value(batch).expect("history batch rows are serializable");
        sqlx::query(
            "INSERT INTO station_history \
             (station_id, snapshot_date, action, before, after, diff, ingest_run_id) \
             SELECT r.station_id, r.snapshot_date, r.action::change_action, r.before, \
                    r.after, r.diff, r.ingest_run_id \
             FROM jsonb_to_recordset($1::jsonb) AS r(\
                 station_id uuid, snapshot_date date, action text, before jsonb, \
                 after jsonb, diff jsonb, ingest_run_id bigint\
             )",
        )
        .bind(payload)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn expire_stations_batch(tx: &mut Tx<'_>, snapshot: &Snapshot, run_id: i64) -> Result<usize> {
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
    if ids.is_empty() {
        return Ok(0);
    }

    let mut before = load_station_states(tx, &ids).await?;
    sqlx::query("UPDATE stations SET status = 'EXPIRED' WHERE id = ANY($1::uuid[])")
        .bind(&ids)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "UPDATE station_channels SET status = 'EXPIRED' \
         WHERE station_id = ANY($1::uuid[]) AND status = 'ACTIVE'",
    )
    .bind(&ids)
    .execute(&mut **tx)
    .await?;

    // Reload after both updates so history reflects the expired channel
    // statuses as well as the station status.
    let mut after = load_station_states(tx, &ids).await?;
    let mut rows = Vec::with_capacity(ids.len());
    for station_id in &ids {
        let before = before.remove(station_id).ok_or(sqlx::Error::RowNotFound)?;
        let after = after.remove(station_id).ok_or(sqlx::Error::RowNotFound)?;
        let diff = station_diff(&before, &after);
        rows.push(HistoryBatchRow {
            station_id: *station_id,
            snapshot_date: snapshot.snapshot_date,
            action: "EXPIRED".to_string(),
            before: Some(before),
            after,
            diff,
            ingest_run_id: run_id,
        });
    }
    insert_history_batch(tx, &rows).await?;
    Ok(ids.len())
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

/// Loads persisted station states for `station_history` payloads in one query.
///
/// Rows are grouped per station and ordered by channel key, so every value is
/// the same JSON the single-station loader produced. A missing station id is a
/// `RowNotFound` error rather than a silently absent map entry.
async fn load_station_states(
    tx: &mut Tx<'_>,
    station_ids: &[Uuid],
) -> Result<HashMap<Uuid, Value>> {
    if station_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT s.id AS station_id, s.business_key::text AS business_key, \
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
         WHERE s.id = ANY($1::uuid[]) \
         ORDER BY s.id, c.channel_key",
    )
    .bind(station_ids)
    .fetch_all(&mut **tx)
    .await?;

    let mut grouped: HashMap<Uuid, Vec<PgRow>> = HashMap::new();
    for row in rows {
        let station_id: Uuid = row.try_get("station_id")?;
        grouped.entry(station_id).or_default().push(row);
    }

    let mut states = HashMap::with_capacity(station_ids.len());
    for station_id in station_ids {
        let rows = grouped.remove(station_id).ok_or(sqlx::Error::RowNotFound)?;
        states.insert(*station_id, station_state_from_rows(&rows)?);
    }
    Ok(states)
}

/// Builds one station's history payload from its grouped query rows.
fn station_state_from_rows(rows: &[PgRow]) -> Result<Value> {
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
    for channel in rows {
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
    site_category: String,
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
            site_category: site.site_category.as_str().to_string(),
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
             location_name, teryt_code, site_category, status, valid_from, valid_to, \
             last_seen_snapshot, source_dataset, source_file, source_url, \
             source_license, retrieved_at, row_hash\
         ) \
         SELECT r.business_key, r.source_type, r.source_record_id, r.permit_number, \
                r.operator_id, r.network_type, r.band_min_hz, r.band_max_hz, r.center_hz, \
                r.site_ref, \
                CASE WHEN r.lat IS NULL OR r.lon IS NULL THEN NULL \
                     ELSE ST_SetSRID(ST_MakePoint(r.lon, r.lat), 4326)::geography END, \
                r.location_name, r.teryt_code, r.site_category, r.status::station_status, \
                r.valid_from, r.valid_to, $2::date, r.source_dataset, r.source_file, \
                r.source_url, r.source_license, r.retrieved_at, r.row_hash \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             business_key text, source_type text, source_record_id text, \
             permit_number text, operator_id int, network_type text, band_min_hz bigint, \
             band_max_hz bigint, center_hz bigint, site_ref text, lat float8, lon float8, \
             location_name text, teryt_code text, site_category text, status text, \
             valid_from date, valid_to date, source_dataset text, source_file text, \
             source_url text, source_license text, retrieved_at timestamptz, row_hash text\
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
             site_category = r.site_category, \
             status = r.status::station_status, valid_from = r.valid_from, \
             valid_to = r.valid_to, last_seen_snapshot = $2::date, \
             source_dataset = r.source_dataset, source_file = r.source_file, \
             source_url = r.source_url, source_license = r.source_license, \
             retrieved_at = r.retrieved_at, row_hash = r.row_hash \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             business_key text, source_record_id text, permit_number text, \
             operator_id int, network_type text, band_min_hz bigint, band_max_hz bigint, \
             center_hz bigint, site_ref text, lat float8, lon float8, location_name text, \
             teryt_code text, site_category text, status text, valid_from date, \
             valid_to date, source_dataset text, source_file text, source_url text, \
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
             site_category = r.site_category, status = r.status::station_status, \
             source_dataset = r.source_dataset, source_file = r.source_file, \
             source_url = r.source_url, source_license = r.source_license \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             business_key text, site_category text, status text, retrieved_at timestamptz, \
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

/// One registry entry prepared for a batch upsert.
#[derive(Debug, Serialize)]
struct RegistryEntryBatchRow {
    business_key: String,
    registry_type: String,
    permit_number: Option<String>,
    name: Option<String>,
    callsign: Option<String>,
    mmsi: Option<String>,
    atis: Option<String>,
    aircraft_type: Option<String>,
    frequency_min_hz: Option<i64>,
    frequency_max_hz: Option<i64>,
    location_name: Option<String>,
    status: String,
    valid_to: Option<NaiveDate>,
    source_type: String,
    source_dataset: Option<String>,
    source_file: Option<String>,
    source_url: Option<String>,
    source_license: Option<String>,
    retrieved_at: Option<String>,
    row_hash: String,
}

impl RegistryEntryBatchRow {
    fn new(
        business_key: &str,
        entry: &RegistryEntryDraft,
        status: StationStatus,
        row_hash: &str,
    ) -> Self {
        Self {
            business_key: business_key.to_string(),
            registry_type: entry.registry_type.as_str().to_string(),
            permit_number: entry.permit_number.clone(),
            name: entry.name.clone(),
            callsign: entry.callsign.clone(),
            mmsi: entry.mmsi.clone(),
            atis: entry.atis.clone(),
            aircraft_type: entry.aircraft_type.clone(),
            frequency_min_hz: entry.frequency_min_hz,
            frequency_max_hz: entry.frequency_max_hz,
            location_name: entry.location_name.clone(),
            status: status.as_str().to_string(),
            valid_to: entry.valid_to,
            source_type: entry.source_type.as_str().to_string(),
            source_dataset: entry.source_dataset.clone(),
            source_file: entry.source_file.clone(),
            source_url: entry.source_url.clone(),
            source_license: entry.source_license.clone(),
            retrieved_at: entry
                .retrieved_at
                .map(|value| value.to_rfc3339_opts(SecondsFormat::Micros, true)),
            row_hash: row_hash.to_string(),
        }
    }
}

/// Upserts one batch of registry entries and returns `(inserted, updated)`.
async fn write_registry_batch(
    tx: &mut Tx<'_>,
    snapshot: &Snapshot,
    rows: &[RegistryEntryDraft],
) -> Result<(usize, usize)> {
    let mut deduped: HashMap<String, &RegistryEntryDraft> = HashMap::new();
    for row in rows {
        deduped.insert(keys::registry_entry_business_key(row), row);
    }
    if deduped.is_empty() {
        return Ok((0, 0));
    }

    let keys: Vec<String> = deduped.keys().cloned().collect();
    let existing: HashMap<String, String> = sqlx::query_as(
        "SELECT business_key::text, status::text FROM registry_entries \
         WHERE business_key = ANY($1::char(64)[])",
    )
    .bind(&keys)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();

    let mut batch = Vec::with_capacity(deduped.len());
    for (business_key, entry) in &deduped {
        let confirmed_dead = existing
            .get(business_key)
            .is_some_and(|status| status == "CONFIRMED_DEAD");
        let mut effective = (*entry).clone();
        if confirmed_dead {
            effective.status = StationStatus::ConfirmedDead;
        }
        let row_hash = keys::registry_entry_row_hash(&effective);
        let status = if confirmed_dead {
            StationStatus::ConfirmedDead
        } else {
            effective_registry_status(entry, snapshot.snapshot_date)
        };
        batch.push(RegistryEntryBatchRow::new(
            business_key,
            &effective,
            status,
            &row_hash,
        ));
    }

    let payload = serde_json::to_value(&batch).expect("registry batch rows are serializable");
    sqlx::query(
        "INSERT INTO registry_entries (\
             business_key, registry_type, permit_number, name, callsign, mmsi, atis, \
             aircraft_type, frequency_min_hz, frequency_max_hz, location_name, status, \
             valid_to, source_type, source_dataset, source_file, source_url, \
             source_license, retrieved_at, row_hash\
         ) \
         SELECT r.business_key, r.registry_type, r.permit_number, r.name, r.callsign, \
                r.mmsi, r.atis, r.aircraft_type, r.frequency_min_hz, \
                r.frequency_max_hz, r.location_name, r.status::station_status, \
                r.valid_to, r.source_type, r.source_dataset, r.source_file, \
                r.source_url, r.source_license, r.retrieved_at, r.row_hash \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             business_key text, registry_type text, permit_number text, name text, \
             callsign text, mmsi text, atis text, aircraft_type text, \
             frequency_min_hz bigint, frequency_max_hz bigint, location_name text, \
             status text, valid_to date, source_type text, source_dataset text, \
             source_file text, source_url text, source_license text, \
             retrieved_at timestamptz, row_hash text\
         ) \
         ON CONFLICT (business_key) DO UPDATE SET \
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
    .bind(payload)
    .execute(&mut **tx)
    .await?;

    let updated = batch
        .iter()
        .filter(|row| existing.contains_key(&row.business_key))
        .count();
    Ok((batch.len() - updated, updated))
}

/// One PKP line prepared for a batch upsert.
#[derive(Debug, Serialize)]
struct PkpLineBatchRow {
    line_number: String,
    name: String,
    start_point: Option<String>,
    start_km: Option<f64>,
    end_point: Option<String>,
    end_km: Option<f64>,
    notes: Option<String>,
    source: Option<String>,
    source_url: Option<String>,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
}

impl PkpLineBatchRow {
    fn new(line: &PkpLineRow) -> Self {
        Self {
            line_number: line.line_number.clone(),
            name: line.name.clone(),
            start_point: line.start_point.clone(),
            start_km: line.start_km,
            end_point: line.end_point.clone(),
            end_km: line.end_km,
            notes: line.notes.clone(),
            source: line.source.clone(),
            source_url: line.source_url.clone(),
            valid_from: line.valid_from,
            valid_to: line.valid_to,
        }
    }
}

/// Upserts one batch of PKP lines and returns `(inserted, updated)`.
async fn write_pkp_lines_batch(tx: &mut Tx<'_>, rows: &[PkpLineRow]) -> Result<(usize, usize)> {
    let mut deduped: HashMap<String, &PkpLineRow> = HashMap::new();
    for row in rows {
        deduped.insert(row.line_number.clone(), row);
    }
    if deduped.is_empty() {
        return Ok((0, 0));
    }

    let keys: Vec<String> = deduped.keys().cloned().collect();
    let existing: HashSet<String> = sqlx::query_scalar(
        "SELECT line_number FROM pkp_lines WHERE line_number = ANY($1::varchar[])",
    )
    .bind(&keys)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();

    let batch: Vec<PkpLineBatchRow> = deduped
        .values()
        .map(|line| PkpLineBatchRow::new(line))
        .collect();
    let payload = serde_json::to_value(&batch).expect("PKP line batch rows are serializable");
    sqlx::query(
        "INSERT INTO pkp_lines (\
             line_number, name, start_point, start_km, end_point, end_km, notes, \
             source, source_url, valid_from, valid_to\
         ) \
         SELECT r.line_number, r.name, r.start_point, r.start_km::numeric, \
                r.end_point, r.end_km::numeric, r.notes, r.source, r.source_url, \
                r.valid_from, r.valid_to \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             line_number text, name text, start_point text, start_km float8, \
             end_point text, end_km float8, notes text, source text, source_url text, \
             valid_from date, valid_to date\
         ) \
         ON CONFLICT (line_number) DO UPDATE SET \
             name = EXCLUDED.name, start_point = EXCLUDED.start_point, \
             start_km = EXCLUDED.start_km, end_point = EXCLUDED.end_point, \
             end_km = EXCLUDED.end_km, notes = EXCLUDED.notes, \
             source = EXCLUDED.source, source_url = EXCLUDED.source_url, \
             valid_from = EXCLUDED.valid_from, valid_to = EXCLUDED.valid_to",
    )
    .bind(payload)
    .execute(&mut **tx)
    .await?;

    let updated = batch
        .iter()
        .filter(|row| existing.contains(&row.line_number))
        .count();
    Ok((batch.len() - updated, updated))
}

/// One PKP GSM-R segment prepared for a batch upsert.
#[derive(Debug, Serialize)]
struct PkpGsmRBatchRow {
    ordinal: usize,
    line_number: String,
    region: Option<String>,
    gsm_r_baseline: Option<String>,
    start_km: Option<f64>,
    end_km: Option<f64>,
    notes: Option<String>,
    source: Option<String>,
    source_url: Option<String>,
}

impl PkpGsmRBatchRow {
    fn new(segment: &PkpGsmRRow, ordinal: usize) -> Self {
        Self {
            ordinal,
            line_number: segment.line_number.clone(),
            region: segment.region.clone(),
            gsm_r_baseline: segment.gsm_r_baseline.clone(),
            start_km: segment.start_km,
            end_km: segment.end_km,
            notes: segment.notes.clone(),
            source: segment.source.clone(),
            source_url: segment.source_url.clone(),
        }
    }
}

/// Upserts one batch of PKP GSM-R segments and returns `(inserted, updated)`.
///
/// Postgres treats NULLs as distinct in the unique constraint, so identity is
/// matched with `IS NOT DISTINCT FROM` against a temp table instead of binding
/// floats from Rust. Rows are deduplicated in that temp table as well, at the
/// table's `numeric(8, 3)` precision, because Rust `f64` rounding can disagree
/// with `numeric` rounding on a half-way value.
async fn write_pkp_gsm_r_batch(tx: &mut Tx<'_>, rows: &[PkpGsmRRow]) -> Result<(usize, usize)> {
    if rows.is_empty() {
        return Ok((0, 0));
    }

    sqlx::query(
        "CREATE TEMP TABLE IF NOT EXISTS ingest_pkp_gsm_r_batch (\
             ordinal int NOT NULL, line_number varchar(10) NOT NULL, \
             region varchar(100), gsm_r_baseline varchar(50), \
             start_km numeric(8, 3), end_km numeric(8, 3), notes text, \
             source varchar(255), source_url text\
         )",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query("TRUNCATE ingest_pkp_gsm_r_batch")
        .execute(&mut **tx)
        .await?;

    let batch: Vec<PkpGsmRBatchRow> = rows
        .iter()
        .enumerate()
        .map(|(ordinal, segment)| PkpGsmRBatchRow::new(segment, ordinal))
        .collect();
    let payload = serde_json::to_value(&batch).expect("GSM-R batch rows are serializable");
    sqlx::query(
        "INSERT INTO ingest_pkp_gsm_r_batch (\
             ordinal, line_number, region, gsm_r_baseline, start_km, end_km, \
             notes, source, source_url\
         ) \
         SELECT r.ordinal, r.line_number, r.region, r.gsm_r_baseline, r.start_km, \
                r.end_km, r.notes, r.source, r.source_url \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             ordinal int, line_number varchar(10), region varchar(100), \
             gsm_r_baseline varchar(50), start_km numeric(8, 3), \
             end_km numeric(8, 3), notes text, source varchar(255), source_url text\
         )",
    )
    .bind(payload)
    .execute(&mut **tx)
    .await?;

    // Keep only the last input row for each database identity.
    sqlx::query(
        "DELETE FROM ingest_pkp_gsm_r_batch AS a \
         USING ingest_pkp_gsm_r_batch AS b \
         WHERE a.ordinal < b.ordinal \
           AND a.line_number = b.line_number \
           AND a.region IS NOT DISTINCT FROM b.region \
           AND a.start_km IS NOT DISTINCT FROM b.start_km \
           AND a.end_km IS NOT DISTINCT FROM b.end_km",
    )
    .execute(&mut **tx)
    .await?;

    let updated: Vec<i32> = sqlx::query_scalar(
        "UPDATE pkp_gsm_r_segments AS s \
         SET gsm_r_baseline = b.gsm_r_baseline, notes = b.notes, \
             source = b.source, source_url = b.source_url \
         FROM ingest_pkp_gsm_r_batch AS b \
         WHERE s.line_number = b.line_number \
           AND s.region IS NOT DISTINCT FROM b.region \
           AND s.start_km IS NOT DISTINCT FROM b.start_km \
           AND s.end_km IS NOT DISTINCT FROM b.end_km \
         RETURNING s.id",
    )
    .fetch_all(&mut **tx)
    .await?;

    let inserted = sqlx::query(
        "INSERT INTO pkp_gsm_r_segments (\
             line_number, region, gsm_r_baseline, start_km, end_km, notes, source, source_url\
         ) \
         SELECT b.line_number, b.region, b.gsm_r_baseline, b.start_km, b.end_km, \
                b.notes, b.source, b.source_url \
         FROM ingest_pkp_gsm_r_batch AS b \
         WHERE NOT EXISTS (\
             SELECT 1 FROM pkp_gsm_r_segments AS s \
             WHERE s.line_number = b.line_number \
               AND s.region IS NOT DISTINCT FROM b.region \
               AND s.start_km IS NOT DISTINCT FROM b.start_km \
               AND s.end_km IS NOT DISTINCT FROM b.end_km\
         )",
    )
    .execute(&mut **tx)
    .await?
    .rows_affected() as usize;

    Ok((inserted, updated.len()))
}

/// One reference channel prepared for a batch upsert.
#[derive(Debug, Serialize)]
struct ReferenceChannelBatchRow {
    channel_group: String,
    channel_name: String,
    freq_hz: i64,
    bandwidth_hz: Option<i32>,
    mode: Option<String>,
    description: Option<String>,
    geometry: Option<String>,
    line_ids: Vec<String>,
    source: Option<String>,
    source_url: Option<String>,
    license: Option<String>,
    confidence: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
}

impl ReferenceChannelBatchRow {
    fn new(channel: &ReferenceChannelRow) -> Self {
        let confidence = match channel.confidence.trim() {
            "" => "MEDIUM",
            value => value,
        };
        Self {
            channel_group: channel.channel_group.clone(),
            channel_name: channel.channel_name.clone(),
            freq_hz: channel.freq_hz,
            bandwidth_hz: channel.bandwidth_hz,
            mode: channel.mode.clone(),
            description: channel.description.clone(),
            geometry: channel.geometry.clone(),
            line_ids: channel.line_ids.clone(),
            source: channel.source.clone(),
            source_url: channel.source_url.clone(),
            license: channel.license.clone(),
            confidence: confidence.to_string(),
            valid_from: channel.valid_from,
            valid_to: channel.valid_to,
        }
    }
}

/// Upserts one batch of reference channels and returns `(inserted, updated)`.
async fn write_reference_channels_batch(
    tx: &mut Tx<'_>,
    rows: &[ReferenceChannelRow],
) -> Result<(usize, usize)> {
    let mut deduped: HashMap<(String, String, i64), &ReferenceChannelRow> = HashMap::new();
    for row in rows {
        deduped.insert(
            (
                row.channel_group.clone(),
                row.channel_name.clone(),
                row.freq_hz,
            ),
            row,
        );
    }
    if deduped.is_empty() {
        return Ok((0, 0));
    }

    let mut groups = Vec::with_capacity(deduped.len());
    let mut names = Vec::with_capacity(deduped.len());
    let mut freqs = Vec::with_capacity(deduped.len());
    for (group, name, freq_hz) in deduped.keys() {
        groups.push(group.clone());
        names.push(name.clone());
        freqs.push(*freq_hz);
    }
    let existing: HashSet<(String, String, i64)> = sqlx::query_as(
        "SELECT channel_group, channel_name, freq_hz FROM reference_channels \
         WHERE (channel_group, channel_name, freq_hz) IN (\
             SELECT * FROM unnest($1::text[], $2::text[], $3::bigint[])\
         )",
    )
    .bind(&groups)
    .bind(&names)
    .bind(&freqs)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();

    let batch: Vec<ReferenceChannelBatchRow> = deduped
        .values()
        .map(|channel| ReferenceChannelBatchRow::new(channel))
        .collect();
    let payload =
        serde_json::to_value(&batch).expect("reference channel batch rows are serializable");
    sqlx::query(
        "INSERT INTO reference_channels (\
             channel_group, channel_name, freq_hz, bandwidth_hz, mode, description, \
             geometry, line_ids, source, source_url, license, confidence, reviewed_at, \
             valid_from, valid_to\
         ) \
         SELECT r.channel_group, r.channel_name, r.freq_hz, r.bandwidth_hz, r.mode, \
                r.description, ST_GeomFromText(r.geometry, 4326), r.line_ids, \
                r.source, r.source_url, r.license, r.confidence, now(), \
                r.valid_from, r.valid_to \
         FROM jsonb_to_recordset($1::jsonb) AS r(\
             channel_group text, channel_name text, freq_hz bigint, bandwidth_hz int, \
             mode text, description text, geometry text, line_ids text[], source text, \
             source_url text, license text, confidence text, valid_from date, \
             valid_to date\
         ) \
         ON CONFLICT (channel_group, channel_name, freq_hz) DO UPDATE SET \
             bandwidth_hz = EXCLUDED.bandwidth_hz, mode = EXCLUDED.mode, \
             description = EXCLUDED.description, geometry = EXCLUDED.geometry, \
             line_ids = EXCLUDED.line_ids, \
             source = EXCLUDED.source, source_url = EXCLUDED.source_url, \
             license = EXCLUDED.license, confidence = EXCLUDED.confidence, \
             reviewed_at = now(), valid_from = EXCLUDED.valid_from, \
             valid_to = EXCLUDED.valid_to",
    )
    .bind(payload)
    .execute(&mut **tx)
    .await?;

    let updated = batch
        .iter()
        .filter(|row| {
            existing.contains(&(
                row.channel_group.clone(),
                row.channel_name.clone(),
                row.freq_hz,
            ))
        })
        .count();
    Ok((batch.len() - updated, updated))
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
