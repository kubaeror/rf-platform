//! Read-only data-status snapshot for the admin API.
//!
//! The endpoint answers "is the dataset healthy and is ingestion keeping up?".
//! It never selects `resource_url` or `file_sha256`.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;

use core_models::enums::INGEST_SOURCE_NAMES;

use crate::EXPECTED_SCHEMA_VERSION;
use crate::db::ingest::normalize_legacy_run;
use crate::db::live;
use crate::error::ApiError;
use crate::models::{
    ActiveIngestRun, DataStatusCounts, DataStatusDatabase, DataStatusQuality, DataStatusResponse,
    DataStatusRunRef, DataStatusSource, DataStatusSourceCount,
};

/// A `WRITE` run that has not advanced for this long is reported as stalled.
pub const STALLED_AFTER_SECS: i64 = 120;

/// A source whose last success is older than this is reported as stale.
pub const STALE_AFTER_SECS: i64 = 35 * 24 * 3600;

/// Build the complete data-status snapshot.
pub async fn load_data_status(pool: &PgPool) -> Result<DataStatusResponse, ApiError> {
    let now = Utc::now();

    let database = load_database(pool).await?;
    let counts = load_counts(pool).await?;
    let source_counts = load_source_counts(pool).await?;
    let active_runs = load_active_runs(pool, now).await?;
    let sources = load_sources(pool, now).await?;
    // Derive the current-failure count from the same latest-attempt data the
    // per-source view reports, so the two cannot disagree.
    let quality = load_quality(pool, failing_sources(&sources)).await?;
    let workers = live::list_workers(pool, &live::WorkerFilters::default())
        .await?
        .workers;

    Ok(DataStatusResponse {
        generated_at: now,
        database,
        counts,
        source_counts,
        quality,
        active_runs,
        sources,
        workers,
    })
}

#[derive(Debug, sqlx::FromRow)]
struct DatabaseRow {
    postgres_version: String,
    postgis_version: String,
    size_bytes: i64,
}

async fn load_database(pool: &PgPool) -> Result<DataStatusDatabase, ApiError> {
    let row = sqlx::query_as::<_, DatabaseRow>(
        "SELECT current_setting('server_version') AS postgres_version, \
                postgis_lib_version() AS postgis_version, \
                pg_database_size(current_database()) AS size_bytes",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| query_error("data status database", error))?;

    Ok(DataStatusDatabase {
        postgres_version: row.postgres_version,
        postgis_version: row.postgis_version,
        schema_version: load_schema_version(pool).await?,
        size_bytes: row.size_bytes,
    })
}

/// The applied schema version, falling back to the expected version when the
/// migration table is readable only by its owner.
async fn load_schema_version(pool: &PgPool) -> Result<i64, ApiError> {
    let version = sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(max(version), 0) FROM _sqlx_migrations WHERE success",
    )
    .fetch_one(pool)
    .await;

    match version {
        Ok(version) => Ok(version),
        Err(error) if is_insufficient_privilege(&error) => {
            tracing::warn!(
                %error,
                expected = EXPECTED_SCHEMA_VERSION,
                "migration table is not readable; reporting the expected schema version"
            );
            Ok(EXPECTED_SCHEMA_VERSION)
        }
        Err(error) => Err(query_error("data status schema version", error)),
    }
}

fn is_insufficient_privilege(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|database_error| database_error.code())
        .is_some_and(|code| code == "42501")
}

#[derive(Debug, sqlx::FromRow)]
struct CountsRow {
    stations: i64,
    stations_active: i64,
    stations_expired: i64,
    stations_confirmed_dead: i64,
    channels: i64,
    network_sites: i64,
    bts_sites: i64,
    opencellid_cells: i64,
    bts_canonical_sites: i64,
    bts_matched_sites: i64,
    bts_ambiguous_sites: i64,
    registry_entries: i64,
    reference_channels: i64,
    live_repeaters: i64,
    live_sondes: i64,
    web_sdrs: i64,
}

async fn load_counts(pool: &PgPool) -> Result<DataStatusCounts, ApiError> {
    let row = sqlx::query_as::<_, CountsRow>(
        "SELECT \
             (SELECT count(*) FROM stations) AS stations, \
             (SELECT count(*) FROM stations WHERE status = 'ACTIVE') AS stations_active, \
             (SELECT count(*) FROM stations WHERE status = 'EXPIRED') AS stations_expired, \
             (SELECT count(*) FILTER (WHERE status = 'CONFIRMED_DEAD') FROM stations) \
                 AS stations_confirmed_dead, \
             (SELECT count(*) FROM station_channels) AS channels, \
             (SELECT count(*) FROM network_sites) AS network_sites, \
             (SELECT count(*) FROM network_sites WHERE site_category = 'BTS') AS bts_sites, \
             (SELECT count(*) FROM cell_sites \
              WHERE source_key = 'OPENCELLID' AND active) AS opencellid_cells, \
             (SELECT count(*) FROM bts_sites) AS bts_canonical_sites, \
             (SELECT count(*) FROM bts_sites WHERE match_state = 'MATCHED') \
                 AS bts_matched_sites, \
             (SELECT count(*) FROM bts_sites WHERE match_state = 'AMBIGUOUS') \
                 AS bts_ambiguous_sites, \
             (SELECT count(*) FROM registry_entries) AS registry_entries, \
             (SELECT count(*) FROM reference_channels) AS reference_channels, \
             (SELECT count(*) FROM live_repeaters) AS live_repeaters, \
             (SELECT count(*) FROM live_sondes) AS live_sondes, \
             (SELECT count(*) FROM web_sdr_receivers WHERE is_active = true) AS web_sdrs",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| query_error("data status counts", error))?;

    Ok(DataStatusCounts {
        stations: row.stations,
        stations_active: row.stations_active,
        stations_expired: row.stations_expired,
        stations_confirmed_dead: row.stations_confirmed_dead,
        channels: row.channels,
        network_sites: row.network_sites,
        bts_sites: row.bts_sites,
        opencellid_cells: row.opencellid_cells,
        bts_canonical_sites: row.bts_canonical_sites,
        bts_matched_sites: row.bts_matched_sites,
        bts_ambiguous_sites: row.bts_ambiguous_sites,
        registry_entries: row.registry_entries,
        reference_channels: row.reference_channels,
        live_repeaters: row.live_repeaters,
        live_sondes: row.live_sondes,
        web_sdrs: row.web_sdrs,
    })
}

#[derive(Debug, sqlx::FromRow)]
struct SourceCountRow {
    source_type: String,
    stations: i64,
    channels: i64,
}

async fn load_source_counts(pool: &PgPool) -> Result<Vec<DataStatusSourceCount>, ApiError> {
    let mut rows = sqlx::query_as::<_, SourceCountRow>(
        "SELECT station_counts.source_type, station_counts.stations, \
                COALESCE(channel_counts.channels, 0) AS channels \
         FROM ( \
             SELECT source_type, count(*) AS stations \
             FROM stations \
             GROUP BY source_type \
         ) station_counts \
         LEFT JOIN ( \
             SELECT stations.source_type, count(channels.id) AS channels \
             FROM station_channels channels \
             JOIN stations ON stations.id = channels.station_id \
             GROUP BY stations.source_type \
         ) channel_counts USING (source_type) \
         ORDER BY station_counts.source_type",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| query_error("data status source counts", error))?;

    // The canonical `INGEST_SOURCE_NAMES` order is not alphabetical, so rank
    // the known sources in Rust. Unknown source types rank after every known
    // one and fall back to the stable alphabetical order the query returns.
    rows.sort_by(|left, right| {
        source_count_rank(&left.source_type)
            .cmp(&source_count_rank(&right.source_type))
            .then_with(|| left.source_type.cmp(&right.source_type))
    });

    Ok(rows
        .into_iter()
        .map(|row| DataStatusSourceCount {
            source_type: row.source_type,
            stations: row.stations,
            channels: row.channels,
        })
        .collect())
}

/// Rank of a source type in the canonical `INGEST_SOURCE_NAMES` order.
///
/// Sources outside the canonical list share the final rank.
fn source_count_rank(source_type: &str) -> usize {
    INGEST_SOURCE_NAMES
        .iter()
        .position(|known| *known == source_type)
        .unwrap_or(INGEST_SOURCE_NAMES.len())
}

#[derive(Debug, sqlx::FromRow)]
struct QualityRow {
    stations_missing_location: i64,
    stations_unknown_precision: i64,
    stations_without_channels: i64,
    failed_runs_7d: i64,
}

/// Loads the station-quality counters and copies in `sources_failing`.
///
/// `sources_failing` is derived from the caller's latest-attempt `sources`
/// view and must be passed in, so the quality tile and the per-source table
/// cannot disagree.
async fn load_quality(pool: &PgPool, sources_failing: i64) -> Result<DataStatusQuality, ApiError> {
    let row = sqlx::query_as::<_, QualityRow>(
        "SELECT \
             (SELECT count(*) FROM stations \
              WHERE status = 'ACTIVE' AND location IS NULL) AS stations_missing_location, \
             (SELECT count(*) FROM stations \
              WHERE status = 'ACTIVE' AND location_precision = 'UNKNOWN') \
                  AS stations_unknown_precision, \
             (SELECT count(*) FROM stations station \
              WHERE station.status = 'ACTIVE' AND NOT EXISTS ( \
                  SELECT 1 FROM station_channels channel \
                  WHERE channel.station_id = station.id \
              )) AS stations_without_channels, \
             (SELECT count(*) FROM ingest_runs \
              WHERE status = 'FAILED' \
                AND started_at >= now() - interval '7 days') AS failed_runs_7d",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| query_error("data status quality", error))?;

    Ok(DataStatusQuality {
        stations_missing_location: row.stations_missing_location,
        stations_unknown_precision: row.stations_unknown_precision,
        stations_without_channels: row.stations_without_channels,
        sources_failing,
        failed_runs_7d: row.failed_runs_7d,
    })
}

/// Count expected sources whose latest attempt is a failure.
fn failing_sources(sources: &[DataStatusSource]) -> i64 {
    sources
        .iter()
        .filter(|source| source.expected)
        .filter(|source| {
            source
                .last_attempt
                .as_ref()
                .is_some_and(|attempt| attempt.status == "FAILED")
        })
        .count() as i64
}

#[derive(Debug, sqlx::FromRow)]
struct ActiveRunRow {
    id: i64,
    source_type: String,
    phase: String,
    rows_total: Option<i64>,
    rows_processed: i64,
    rows_inserted: i64,
    rows_updated: i64,
    rows_expired: i64,
    started_at: DateTime<Utc>,
    last_progress_at: DateTime<Utc>,
}

async fn load_active_runs(
    pool: &PgPool,
    now: DateTime<Utc>,
) -> Result<Vec<ActiveIngestRun>, ApiError> {
    let rows = sqlx::query_as::<_, ActiveRunRow>(
        "SELECT id, source_type, phase, rows_total, rows_processed, \
                rows_inserted, rows_updated, rows_expired, started_at, last_progress_at \
         FROM ingest_runs \
         WHERE status = 'RUNNING' \
         ORDER BY started_at, id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| query_error("data status active runs", error))?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let elapsed_seconds = (now - row.started_at).num_seconds().max(0);
            let progress_pct = row
                .rows_total
                .filter(|total| *total > 0)
                .map(|total| (row.rows_processed as f64 / total as f64 * 100.0).min(100.0));
            let stalled = row.phase == "WRITE"
                && (now - row.last_progress_at).num_seconds() > STALLED_AFTER_SECS;

            ActiveIngestRun {
                id: row.id,
                source_type: row.source_type,
                phase: row.phase,
                rows_total: row.rows_total,
                rows_processed: row.rows_processed,
                rows_inserted: row.rows_inserted,
                rows_updated: row.rows_updated,
                rows_expired: row.rows_expired,
                started_at: row.started_at,
                last_progress_at: row.last_progress_at,
                elapsed_seconds,
                progress_pct,
                stalled,
            }
        })
        .collect())
}

#[derive(Debug, sqlx::FromRow)]
struct SourceRunRow {
    id: i64,
    source_type: String,
    status: String,
    phase: String,
    snapshot_date: Option<NaiveDate>,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    rows_read: i64,
    rows_skipped: Option<i64>,
    rows_deduplicated: Option<i64>,
    rows_total: Option<i64>,
    rows_inserted: i64,
    rows_updated: i64,
    rows_expired: i64,
    error: Option<String>,
}

impl SourceRunRow {
    fn into_ref(mut self, now: DateTime<Utc>) -> DataStatusRunRef {
        // The compact ref has no `rows_processed` field, so the helper's
        // processed-count normalization is intentionally discarded here. The
        // `rows_total` gate still keeps new-format runs from being rewritten.
        let mut rows_processed = 0;
        normalize_legacy_run(
            &self.status,
            &mut self.phase,
            self.rows_total,
            self.rows_read,
            &mut rows_processed,
        );

        let reference_at = self.finished_at.unwrap_or(self.started_at);
        DataStatusRunRef {
            id: self.id,
            status: self.status,
            phase: self.phase,
            snapshot_date: self.snapshot_date,
            started_at: self.started_at,
            finished_at: self.finished_at,
            rows_read: self.rows_read,
            rows_skipped: self.rows_skipped,
            rows_deduplicated: self.rows_deduplicated,
            rows_inserted: self.rows_inserted,
            rows_updated: self.rows_updated,
            rows_expired: self.rows_expired,
            error: self.error,
            age_seconds: Some((now - reference_at).num_seconds().max(0)),
        }
    }
}

const LATEST_ATTEMPT_SQL: &str = "\
    SELECT DISTINCT ON (source_type) \
        id, source_type, status, phase, snapshot_date, started_at, finished_at, \
        rows_read, rows_skipped, rows_deduplicated, rows_total, rows_inserted, \
        rows_updated, rows_expired, error \
    FROM ingest_runs \
    ORDER BY source_type, started_at DESC, id DESC";

const LATEST_SUCCESS_SQL: &str = "\
    SELECT DISTINCT ON (source_type) \
        id, source_type, status, phase, snapshot_date, started_at, finished_at, \
        rows_read, rows_skipped, rows_deduplicated, rows_total, rows_inserted, \
        rows_updated, rows_expired, error \
    FROM ingest_runs \
    WHERE status = 'SUCCEEDED' \
    ORDER BY source_type, started_at DESC, id DESC";

async fn load_sources(
    pool: &PgPool,
    now: DateTime<Utc>,
) -> Result<Vec<DataStatusSource>, ApiError> {
    let attempts = sqlx::query_as::<_, SourceRunRow>(LATEST_ATTEMPT_SQL)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("data status latest runs", error))?;

    let successes = sqlx::query_as::<_, SourceRunRow>(LATEST_SUCCESS_SQL)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("data status latest successes", error))?;

    let mut last_attempt: HashMap<String, DataStatusRunRef> = attempts
        .into_iter()
        .map(|row| (row.source_type.clone(), row.into_ref(now)))
        .collect();
    let mut last_success: HashMap<String, DataStatusRunRef> = successes
        .into_iter()
        .map(|row| (row.source_type.clone(), row.into_ref(now)))
        .collect();

    Ok(INGEST_SOURCE_NAMES
        .iter()
        .map(|source_type| {
            let success = last_success.remove(*source_type);
            let attempt = last_attempt.remove(*source_type);
            let stale = success
                .as_ref()
                .and_then(|run| run.age_seconds)
                .is_none_or(|age| age > STALE_AFTER_SECS);

            DataStatusSource {
                source_type: (*source_type).to_string(),
                expected: true,
                last_success: success,
                last_attempt: attempt,
                stale,
            }
        })
        .collect())
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "data status query failed",
        "data status unavailable",
        error,
    )
}
