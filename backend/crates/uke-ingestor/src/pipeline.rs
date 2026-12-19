//! Ingestion pipeline: fetch, parse, validate, accumulate, and write snapshots.
//!
//! [`run_parsed`] is the shared write path and the unit-test seam: it accepts
//! an already parsed [`ParseResult`] and applies validation, limits, station
//! accumulation, deduplication, and the database writer. [`run_source`] adds
//! discovery and fetching around it, while [`run_snapshots`] processes a
//! pre-built snapshot list for acceptance tests.
//!
//! A non-dry station ingest loads the pinned city centroids once and applies a
//! centroid only to a station with no coordinate, `UNKNOWN` precision, and a
//! non-empty city name. The first ingest after the reference data is loaded
//! therefore changes the station's row hash and records one `MODIFIED` history
//! event; later ingests are idempotent. Exact and packed-DMS rows are never
//! rewritten.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use bytes::Bytes;
use chrono::{NaiveDate, Utc};
use core_models::dedup::deduplicate_network_sites;
use core_models::geocode::{
    CityCentroidMeta, CityGeocoder, GEONAMES_DATASET, GEONAMES_FILE, GEONAMES_LICENSE,
};
use core_models::keys::registry_entry_business_key;
use core_models::models::{RegistryEntryDraft, SourceDraft, StationDraft};
use fetch_runtime::ErrorStatus;
use serde::Deserialize;
use serde_json::json;

use crate::archive::{RawArchive, sha256_hex};
use crate::cli::RunArgs;
use crate::config::Config;
use crate::dane::{DiscoveryOutcome, Snapshot};
use crate::db::DbWriter;
use crate::drafts::{
    IssueSeverity, ParseIssue, ParseResult, ParsedData, ParsedStation, RunCounts,
    StationAccumulator,
};
use crate::error::{IngestError, Result};
use crate::http::{CacheMeta, CachedBytes, HttpClient, download_request_key};
use crate::progress::{DEFAULT_BATCH_SIZE, Phase, ProgressReporter};
use crate::s3::RawStore;
use crate::sources::{Source, pkp};

/// Options that control one pipeline run.
#[derive(Debug, Clone)]
pub struct RunOptions {
    /// Only ingest this snapshot date.
    pub snapshot: Option<NaiveDate>,
    /// Fetch, parse, and validate without writing to the database or archive.
    pub dry_run: bool,
    /// Re-ingest snapshots that already succeeded.
    pub force: bool,
    /// Stop after this many source rows.
    pub limit: Option<usize>,
    /// Read snapshot files from this directory instead of downloading them.
    pub fixture_dir: Option<PathBuf>,
    /// Continue after validation and parse issues.
    pub skip_invalid: bool,
    /// Stop at the first source failure.
    pub fail_fast: bool,
    /// Maximum rows written in one batch.
    pub batch_size: usize,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            snapshot: None,
            dry_run: false,
            force: false,
            limit: None,
            fixture_dir: None,
            skip_invalid: false,
            fail_fast: false,
            batch_size: DEFAULT_BATCH_SIZE,
        }
    }
}

impl RunOptions {
    /// Builds run options from the command-line arguments.
    pub fn from_args(args: &RunArgs) -> Self {
        Self {
            snapshot: args.snapshot,
            dry_run: args.dry_run,
            force: args.force,
            limit: args.limit,
            fixture_dir: args.fixture_dir.clone(),
            skip_invalid: args.skip_invalid,
            fail_fast: args.fail_fast,
            batch_size: args.batch_size as usize,
        }
    }

    /// Reports whether this run may expire missing rows.
    ///
    /// Dry runs never write, limited runs only see part of a snapshot, and a
    /// `--snapshot` run does not have a full discovery list, so none may expire
    /// rows.
    pub fn should_expire(&self) -> bool {
        !self.dry_run && self.limit.is_none() && self.snapshot.is_none()
    }
}

/// Services and options shared by discovery, parsers, and the pipeline.
#[derive(Debug, Clone)]
pub struct IngestContext {
    /// Runtime configuration.
    pub config: Config,
    /// Run options.
    pub options: RunOptions,
    /// HTTP client used for discovery and downloads.
    pub http: HttpClient,
    /// Database writer, absent in dry runs.
    pub writer: Option<DbWriter>,
    /// Raw archive, absent in dry runs and fixture mode.
    pub store: Option<RawStore>,
}

impl IngestContext {
    /// Builds a context from already prepared services.
    pub fn new(
        config: Config,
        options: RunOptions,
        writer: Option<DbWriter>,
        store: Option<RawStore>,
    ) -> Result<Self> {
        let mut http = HttpClient::new(&config)?;
        if let Some(writer) = &writer {
            http = http.with_pool(writer.pool().clone());
        }
        Ok(Self {
            config,
            options,
            http,
            writer,
            store,
        })
    }

    /// Builds a context, connecting only the services this run needs.
    ///
    /// Dry runs never connect to the database, and fixture mode never connects
    /// to the raw archive.
    pub async fn connect(config: Config, options: RunOptions) -> Result<Self> {
        let writer = if options.dry_run {
            None
        } else {
            let database_url = config.database_url.as_deref().ok_or_else(|| {
                IngestError::Config(
                    "DATABASE_URL must be set to run the ingestion pipeline".to_string(),
                )
            })?;
            let pool = sqlx::PgPool::connect(database_url).await?;
            Some(DbWriter::new(pool))
        };

        let mut http = HttpClient::new(&config)?;
        if let Some(writer) = &writer {
            http = http.with_pool(writer.pool().clone());
        }

        let store = if options.dry_run || options.fixture_dir.is_some() {
            None
        } else {
            Some(RawStore::from_config(&config)?)
        };

        Ok(Self {
            config,
            options,
            http,
            writer,
            store,
        })
    }

    fn writer(&self) -> Result<&DbWriter> {
        self.writer.as_ref().ok_or_else(|| {
            IngestError::Config("DATABASE_URL must be set to write ingested rows".to_string())
        })
    }
}

/// Loads snapshots from `manifest.json` in a fixture directory.
///
/// Fixture mode replaces discovery entirely: the manifest is the source of
/// truth for which snapshots exist, and files are read by `filename` from the
/// same directory.
pub fn load_fixture_snapshots(directory: &Path) -> Result<Vec<Snapshot>> {
    let path = directory.join("manifest.json");
    let json = std::fs::read_to_string(&path).map_err(|error| {
        IngestError::Config(format!(
            "failed to read fixture manifest {}: {error}",
            path.display()
        ))
    })?;
    let manifest: FixtureManifest = serde_json::from_str(&json).map_err(|error| {
        IngestError::Config(format!(
            "invalid fixture manifest {}: {error}",
            path.display()
        ))
    })?;

    manifest
        .snapshots
        .into_iter()
        .map(|snapshot| snapshot.into_snapshot())
        .collect()
}

#[derive(Debug, Deserialize)]
struct FixtureManifest {
    snapshots: Vec<FixtureSnapshot>,
}

#[derive(Debug, Deserialize)]
struct FixtureSnapshot {
    source: String,
    dataset_id: String,
    snapshot_date: NaiveDate,
    resource_url: String,
    filename: String,
    format: String,
    title: String,
    license: String,
}

impl FixtureSnapshot {
    fn into_snapshot(self) -> Result<Snapshot> {
        let source = source_from_str(&self.source)?;
        Ok(Snapshot {
            source,
            dataset_id: self.dataset_id,
            snapshot_date: self.snapshot_date,
            resource_url: self.resource_url,
            filename: self.filename,
            format: self.format,
            title: self.title,
            license: self.license,
        })
    }
}

fn source_from_str(raw: &str) -> Result<Source> {
    let normalized = raw.trim();
    Source::all()
        .iter()
        .copied()
        .find(|source| source.as_str().eq_ignore_ascii_case(normalized))
        .ok_or_else(|| IngestError::Config(format!("unknown fixture source {raw:?}")))
}

type SnapshotDates = HashMap<(Source, String), NaiveDate>;

/// Computes the latest snapshot date for every `(source, dataset_id)` pair.
fn latest_snapshot_dates(snapshots: &[Snapshot]) -> SnapshotDates {
    let mut latest = SnapshotDates::new();
    for snapshot in snapshots {
        let key = (snapshot.source, snapshot.dataset_id.clone());
        latest
            .entry(key)
            .and_modify(|date| {
                if snapshot.snapshot_date > *date {
                    *date = snapshot.snapshot_date;
                }
            })
            .or_insert(snapshot.snapshot_date);
    }
    latest
}

/// Reports whether `snapshot` is the latest date for its `(source, dataset_id)`.
fn is_latest_snapshot(latest: &SnapshotDates, snapshot: &Snapshot) -> bool {
    latest.get(&(snapshot.source, snapshot.dataset_id.clone())) == Some(&snapshot.snapshot_date)
}

/// Filters snapshots by cutoff and an optional exact `--snapshot` date.
fn eligible_snapshots(
    snapshots: Vec<Snapshot>,
    cutoff: NaiveDate,
    snapshot: Option<NaiveDate>,
) -> Vec<Snapshot> {
    snapshots
        .into_iter()
        .filter(|candidate| {
            candidate.snapshot_date >= cutoff
                && snapshot.is_none_or(|date| date == candidate.snapshot_date)
        })
        .collect()
}

/// Decides whether a write may expire rows.
///
/// Expiration is destructive, so it requires all of: a latest-snapshot
/// candidate, a non-dry and unlimited run, non-empty prepared data, and no
/// skipped rows. Warnings do not block expiration because their rows were
/// retained.
fn expire_allowed(
    options: &RunOptions,
    latest: bool,
    data: &ParsedData,
    rows_skipped: usize,
) -> bool {
    latest && options.should_expire() && !data.is_empty() && rows_skipped == 0
}

/// Counters and problems reported for one source.
#[derive(Debug, Clone)]
pub struct SourceReport {
    /// Source that was ingested.
    pub source: Source,
    /// Number of snapshots discovered or supplied.
    pub snapshots: usize,
    /// Source rows read.
    pub rows_read: usize,
    /// Source rows dropped while parsing or validating.
    pub rows_skipped: usize,
    /// Source rows collapsed into an existing unique row.
    pub rows_deduplicated: usize,
    /// Rows inserted.
    pub inserted: usize,
    /// Rows updated.
    pub updated: usize,
    /// Rows expired.
    pub expired: usize,
    /// Non-fatal parse and validation issues.
    pub issues: Vec<ParseIssue>,
    /// Fatal source error, if the source failed.
    pub error: Option<String>,
}

impl SourceReport {
    /// Creates an empty report for `source`.
    pub fn new(source: Source) -> Self {
        Self {
            source,
            snapshots: 0,
            rows_read: 0,
            rows_skipped: 0,
            rows_deduplicated: 0,
            inserted: 0,
            updated: 0,
            expired: 0,
            issues: Vec::new(),
            error: None,
        }
    }
}

/// Builds the run-scoped writer and progress reporter.
///
/// A dry run has no run id and therefore no writer or reporter; a writing run
/// gets a clone of the context writer carrying the configured batch size and a
/// reporter for the rows written outside the snapshot transaction.
fn run_scope(
    ctx: &IngestContext,
    run_id: Option<i64>,
    source: &'static str,
) -> Result<(Option<DbWriter>, Option<ProgressReporter>)> {
    let Some(run_id) = run_id else {
        return Ok((None, None));
    };
    let writer = ctx.writer()?;
    let progress = ProgressReporter::new(writer.pool().clone(), run_id, source);
    let run_writer = writer
        .clone()
        .with_batch_size(ctx.options.batch_size)
        .with_progress(progress.clone());
    Ok((Some(run_writer), Some(progress)))
}

/// Runs the shared validation, accumulation, and write path for one snapshot.
///
/// In dry-run mode this validates and accumulates rows but never touches the
/// database. Expiration is enabled unless the run is dry or limited, the
/// parsed data is empty, or any row was skipped with an issue; callers that
/// process several snapshots of one source pass a latest-snapshot candidate
/// through the shared inner run path.
pub async fn run_parsed(
    ctx: &IngestContext,
    snapshot: &Snapshot,
    parsed: ParseResult,
) -> Result<RunCounts> {
    let run_id = if ctx.options.dry_run {
        None
    } else {
        Some(ctx.writer()?.start_run(snapshot).await?)
    };

    let (run_writer, progress) = run_scope(ctx, run_id, snapshot.source.as_str())?;

    match run_parsed_in_run(
        ctx,
        snapshot,
        run_id,
        parsed,
        true,
        run_writer.as_ref(),
        progress.as_ref(),
    )
    .await
    {
        Ok((counts, _issues)) => Ok(counts),
        Err(error) => {
            fail_run(ctx, run_writer.as_ref(), run_id, &error).await;
            Err(error)
        }
    }
}

/// A source failure together with the counts accumulated before it.
struct SourceFailure {
    report: Box<SourceReport>,
    error: IngestError,
}

impl SourceFailure {
    fn new(report: SourceReport, error: IngestError) -> Self {
        Self {
            report: Box::new(report),
            error,
        }
    }
}

/// Discovers and ingests every snapshot of one source.
///
/// In fixture mode the local `manifest.json` replaces discovery, so no network
/// call is made. The latest date per `(source, dataset_id)` is computed from
/// the unfiltered discovery list before `--snapshot`/cutoff filtering, so an
/// older backfill can never expire rows.
///
/// A fatal error is returned as `Err` for callers that need the failure type;
/// `run_source_report` keeps the partial report instead.
pub async fn run_source(ctx: &IngestContext, source: Source) -> Result<SourceReport> {
    run_source_report(ctx, source)
        .await
        .map_err(|failure| failure.error)
}

/// Ingests one source and reports a failure with its partial counts.
async fn run_source_report(
    ctx: &IngestContext,
    source: Source,
) -> std::result::Result<SourceReport, SourceFailure> {
    let discovered = match &ctx.options.fixture_dir {
        Some(directory) => match load_fixture_snapshots(directory) {
            Ok(snapshots) => snapshots
                .into_iter()
                .filter(|snapshot| snapshot.source == source)
                .collect::<Vec<_>>(),
            Err(error) => {
                return Err(SourceFailure::new(SourceReport::new(source), error));
            }
        },
        None => match discover_source(ctx, source).await {
            Ok(snapshots) => snapshots,
            Err(error) => {
                return Err(SourceFailure::new(SourceReport::new(source), error));
            }
        },
    };

    let latest = latest_snapshot_dates(&discovered);
    let snapshots = eligible_snapshots(discovered, ctx.config.cutoff, ctx.options.snapshot);

    run_snapshot_group(ctx, source, snapshots, &latest).await
}

/// Bundled curated PKP reference channels.
///
/// The CSV is embedded at compile time so `run --all` can seed it in the
/// runtime image, which contains only the binary and `/app/data/reference`.
pub const BUNDLED_REFERENCE_CSV: &[u8] = include_bytes!("../../../data/reference/pkp_channels.csv");

/// Ingests every source in canonical order.
///
/// Errors are collected per source so one failing source does not stop the
/// others unless `fail_fast` is set. After a successful PKP run the bundled
/// reference channel CSV is seeded, so `--all` leaves the reference data in a
/// consistent state. `run --source ...` never seeds the reference.
pub async fn run_all(ctx: &IngestContext) -> Vec<SourceReport> {
    let mut reports = run_selected(ctx, Source::all()).await;
    seed_reference(ctx, &mut reports).await;
    reports
}

/// Seeds the bundled PKP reference CSV when the last report is a successful
/// PKP run.
///
/// Reference seeding writes to the database, so dry runs skip it. A failed or
/// skipped PKP run (including a `fail_fast` stop before PKP) also skips it.
async fn seed_reference(ctx: &IngestContext, reports: &mut [SourceReport]) {
    if ctx.options.dry_run {
        return;
    }
    let Some(report) = reports.last_mut() else {
        return;
    };
    if report.source != Source::Pkp || report.error.is_some() {
        return;
    }

    let result = match ctx.writer() {
        Ok(writer) => pkp::seed_reference_bytes(writer, BUNDLED_REFERENCE_CSV).await,
        Err(error) => Err(error),
    };

    match result {
        Ok(counts) => {
            report.rows_read += counts.rows_read;
            report.rows_skipped += counts.rows_skipped;
            report.rows_deduplicated += counts.rows_deduplicated;
            report.inserted += counts.inserted;
            report.updated += counts.updated;
        }
        Err(error) => report.error = Some(format!("reference seed failed: {error}")),
    }
}

/// Ingests the given sources in order, collecting per-source reports.
///
/// A failing source keeps the counts accumulated before the failure in its
/// report and does not stop the other sources unless `fail_fast` is set.
pub async fn run_selected(ctx: &IngestContext, sources: &[Source]) -> Vec<SourceReport> {
    let mut reports = Vec::with_capacity(sources.len());

    for &source in sources {
        match run_source_report(ctx, source).await {
            Ok(report) => reports.push(report),
            Err(failure) => {
                if report_failure(&mut reports, failure, ctx.options.fail_fast) {
                    break;
                }
            }
        }
    }

    reports
}

/// Records a source failure with its partial counts and reports whether the
/// caller should stop because `fail_fast` is set.
fn report_failure(
    reports: &mut Vec<SourceReport>,
    failure: SourceFailure,
    fail_fast: bool,
) -> bool {
    let SourceFailure { mut report, error } = failure;
    report.error = Some(error.to_string());
    reports.push(*report);
    fail_fast
}

/// Processes a pre-built snapshot list without discovery.
///
/// Snapshots are filtered by `--snapshot`/cutoff, grouped by source, and
/// processed in date order. This is the acceptance-test entry point for
/// fixture runs. The latest date per `(source, dataset_id)` is computed from
/// the full supplied list before filtering, so an older backfill can never
/// expire rows. A source failure becomes an error report with its partial
/// counts rather than a top-level `Err`.
pub async fn run_snapshots(
    ctx: &IngestContext,
    snapshots: Vec<Snapshot>,
) -> Result<Vec<SourceReport>> {
    let latest = latest_snapshot_dates(&snapshots);
    let snapshots = eligible_snapshots(snapshots, ctx.config.cutoff, ctx.options.snapshot);
    let mut groups: Vec<(Source, Vec<Snapshot>)> = Vec::new();
    let mut index: HashMap<Source, usize> = HashMap::new();

    for snapshot in snapshots {
        let position = match index.get(&snapshot.source) {
            Some(position) => *position,
            None => {
                let position = groups.len();
                groups.push((snapshot.source, Vec::new()));
                index.insert(snapshot.source, position);
                position
            }
        };
        groups[position].1.push(snapshot);
    }

    let mut reports = Vec::with_capacity(groups.len());
    for (source, snapshots) in groups {
        match run_snapshot_group(ctx, source, snapshots, &latest).await {
            Ok(report) => reports.push(report),
            Err(failure) => {
                if report_failure(&mut reports, failure, ctx.options.fail_fast) {
                    break;
                }
            }
        }
    }
    Ok(reports)
}

async fn discover_source(ctx: &IngestContext, source: Source) -> Result<Vec<Snapshot>> {
    match source.discover(ctx).await? {
        DiscoveryOutcome::Snapshots(snapshots) => Ok(snapshots),
        DiscoveryOutcome::NotModified => {
            let reconstructed = match &ctx.writer {
                Some(writer) => {
                    writer
                        .latest_snapshot_candidates(source.as_str(), ctx.options.snapshot)
                        .await?
                }
                None => Vec::new(),
            };
            let represented = reconstructed.iter().any(|snapshot| {
                snapshot.snapshot_date >= ctx.config.cutoff
                    && ctx
                        .options
                        .snapshot
                        .is_none_or(|date| snapshot.snapshot_date == date)
            });
            if !reconstructed.is_empty() && represented {
                return Ok(reconstructed);
            }
            source.discover_fresh(ctx).await
        }
    }
}

/// Processes one source's snapshots in date order.
///
/// On failure the returned [`SourceFailure`] carries the report built so far,
/// so callers can keep counts from the snapshots that already succeeded.
async fn run_snapshot_group(
    ctx: &IngestContext,
    source: Source,
    mut snapshots: Vec<Snapshot>,
    latest: &SnapshotDates,
) -> std::result::Result<SourceReport, SourceFailure> {
    snapshots.sort_by_key(|snapshot| snapshot.snapshot_date);

    let mut report = SourceReport::new(source);
    report.snapshots = snapshots.len();

    for snapshot in &snapshots {
        if !ctx.options.dry_run && !ctx.options.force {
            let skipped = match ctx.writer() {
                Ok(writer) => writer.find_successful_run(snapshot).await,
                Err(error) => Err(error),
            };
            match skipped {
                Ok(Some(_)) => {
                    tracing::info!(
                        source = source.as_str(),
                        snapshot = %snapshot.snapshot_date,
                        "skipping snapshot that already succeeded"
                    );
                    continue;
                }
                Ok(None) => {}
                Err(error) => return Err(SourceFailure::new(report, error)),
            }
        }

        let latest_snapshot = is_latest_snapshot(latest, snapshot);
        let outcome = match run_snapshot(ctx, source, snapshot, latest_snapshot).await {
            Ok(outcome) => outcome,
            Err(error) => return Err(SourceFailure::new(report, error)),
        };
        let Some((counts, issues)) = outcome else {
            tracing::info!(
                source = source.as_str(),
                snapshot = %snapshot.snapshot_date,
                "snapshot download returned 304; skipping unchanged snapshot"
            );
            continue;
        };

        report.rows_read += counts.rows_read;
        report.rows_skipped += counts.rows_skipped;
        report.rows_deduplicated += counts.rows_deduplicated;
        report.inserted += counts.inserted;
        report.updated += counts.updated;
        report.expired += counts.expired;
        report.issues.extend(issues);
    }

    Ok(report)
}

struct FetchedSnapshot {
    bytes: Bytes,
    cache: Option<CacheMeta>,
}

enum FetchSnapshot {
    Downloaded(FetchedSnapshot),
    NotModified,
}

async fn run_snapshot(
    ctx: &IngestContext,
    source: Source,
    snapshot: &Snapshot,
    expire_candidate: bool,
) -> Result<Option<(RunCounts, Vec<ParseIssue>)>> {
    let fetched = match fetch_snapshot(ctx, snapshot).await {
        Ok(FetchSnapshot::NotModified) => return Ok(None),
        Ok(FetchSnapshot::Downloaded(fetched)) => fetched,
        Err(error) => {
            if !ctx.options.dry_run
                && let Ok(writer) = ctx.writer()
            {
                // Budget exhaustion normally makes zero writes, but once a
                // source has an older successful snapshot we must record the
                // failed attempt so a later 304 discovery does not mask the
                // pending snapshot behind that older success.
                let should_record = if matches!(error, IngestError::Budget(_)) {
                    writer
                        .has_successful_snapshot(source.as_str())
                        .await
                        .unwrap_or(false)
                } else {
                    true
                };
                if should_record {
                    match writer.start_run(snapshot).await {
                        Ok(run_id) => {
                            fail_run(ctx, Some(writer), Some(run_id), &error).await;
                        }
                        Err(db_error) => {
                            tracing::error!(
                                error = %db_error,
                                "failed to record the failed fetch run"
                            );
                        }
                    }
                }
            }
            return Err(error);
        }
    };

    let run_id = if ctx.options.dry_run {
        None
    } else {
        Some(ctx.writer()?.start_run(snapshot).await?)
    };

    let (run_writer, progress) = run_scope(ctx, run_id, source.as_str())?;
    let body_scope = SnapshotBodyScope {
        run_id,
        expire_candidate,
        writer: run_writer.as_ref(),
        progress: progress.as_ref(),
    };

    let result = run_snapshot_body(ctx, source, snapshot, fetched, &body_scope).await;
    match result {
        Ok(outcome) => Ok(Some(outcome)),
        Err(error) => {
            fail_run(ctx, run_writer.as_ref(), run_id, &error).await;
            Err(error)
        }
    }
}

struct SnapshotBodyScope<'a> {
    run_id: Option<i64>,
    expire_candidate: bool,
    writer: Option<&'a DbWriter>,
    progress: Option<&'a ProgressReporter>,
}

async fn run_snapshot_body(
    ctx: &IngestContext,
    source: Source,
    snapshot: &Snapshot,
    fetched: FetchedSnapshot,
    scope: &SnapshotBodyScope<'_>,
) -> Result<(RunCounts, Vec<ParseIssue>)> {
    let bytes = fetched.bytes;
    let cache = fetched.cache;
    let result = async {
        if let Some(progress) = scope.progress {
            progress.set_phase(Phase::Parse).await;
        }
        let sha256 = sha256_hex(&bytes);

        if let Some(run_id) = scope.run_id {
            ctx.writer()?.set_file_sha256(run_id, &sha256).await?;
        }

        if !ctx.options.dry_run && ctx.options.fixture_dir.is_none() && source.archives_raw() {
            archive_snapshot(ctx, snapshot, &bytes, &sha256, ctx.options.force).await?;
        }

        let archive = RawArchive::from_bytes(snapshot, bytes, ctx.config.max_uncompressed_bytes)?;
        let parsed = source.parse(&archive, ctx)?;
        run_parsed_in_run(
            ctx,
            snapshot,
            scope.run_id,
            parsed,
            scope.expire_candidate,
            scope.writer,
            scope.progress,
        )
        .await
    }
    .await;

    match result {
        Ok(outcome) => {
            if let Some(meta) = &cache {
                ctx.http.commit_cached_success(meta).await?;
            }
            Ok(outcome)
        }
        Err(error) => {
            if let Some(meta) = &cache
                && let Err(cache_error) = ctx
                    .http
                    .record_processing_error(meta, "snapshot processing failed")
                    .await
            {
                tracing::error!(%cache_error, "failed to record snapshot processing error");
            }
            Err(error)
        }
    }
}

async fn fetch_snapshot(ctx: &IngestContext, snapshot: &Snapshot) -> Result<FetchSnapshot> {
    if let Some(directory) = &ctx.options.fixture_dir {
        let path = fixture_path(directory, snapshot)?;
        let bytes = tokio::fs::read(&path).await.map_err(|error| {
            IngestError::Io(std::io::Error::new(
                error.kind(),
                format!("failed to read fixture {}: {error}", path.display()),
            ))
        })?;
        return Ok(FetchSnapshot::Downloaded(FetchedSnapshot {
            bytes: Bytes::from(bytes),
            cache: None,
        }));
    }

    let source_key = snapshot.source.as_str();
    let request_key =
        download_request_key(source_key, &snapshot.dataset_id, &snapshot.resource_url);
    let first = if ctx.options.force {
        ctx.http
            .get_cached_bytes_force(source_key, &request_key, &snapshot.resource_url, true)
            .await?
    } else {
        ctx.http
            .get_cached_bytes(source_key, &request_key, &snapshot.resource_url, true)
            .await?
    };
    match first {
        CachedBytes::Modified { bytes, meta } => Ok(FetchSnapshot::Downloaded(FetchedSnapshot {
            bytes,
            cache: meta,
        })),
        CachedBytes::NotModified { .. } => {
            if !ctx.options.force {
                return Ok(FetchSnapshot::NotModified);
            }
            // --force still sends the conditional request first; when it gets
            // a 304 it re-fetches unconditionally (ignoring the content hash)
            // to obtain the body and repeat the explicit PUT/ingest.
            match ctx
                .http
                .get_cached_bytes_force(source_key, &request_key, &snapshot.resource_url, false)
                .await?
            {
                CachedBytes::Modified { bytes, meta } => {
                    Ok(FetchSnapshot::Downloaded(FetchedSnapshot {
                        bytes,
                        cache: meta,
                    }))
                }
                CachedBytes::NotModified { .. } => {
                    ctx.http
                        .record_cache_error(
                            source_key,
                            &request_key,
                            ErrorStatus::Error,
                            "unexpected 304 to unconditional download",
                            Some(Utc::now() + chrono::Duration::seconds(300)),
                        )
                        .await?;
                    Err(IngestError::Http(
                        "download returned 304 to an unconditional request".to_string(),
                    ))
                }
            }
        }
    }
}

fn fixture_path(directory: &Path, snapshot: &Snapshot) -> Result<PathBuf> {
    let filename = Path::new(&snapshot.filename);
    if filename.as_os_str().is_empty()
        || filename.is_absolute()
        || filename
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(IngestError::Config(format!(
            "fixture filename {:?} must be a relative path with normal components",
            snapshot.filename
        )));
    }

    let candidates = [
        directory.join(&snapshot.filename),
        directory
            .join(snapshot.source.as_str())
            .join(&snapshot.filename),
        directory
            .join(&snapshot.dataset_id)
            .join(&snapshot.filename),
    ];

    candidates
        .iter()
        .find(|path| path.is_file())
        .cloned()
        .ok_or_else(|| {
            IngestError::Config(format!(
                "fixture {} for {} was not found in {}",
                snapshot.filename,
                snapshot.source.as_str(),
                directory.display()
            ))
        })
}

async fn archive_snapshot(
    ctx: &IngestContext,
    snapshot: &Snapshot,
    bytes: &Bytes,
    sha256: &str,
    force: bool,
) -> Result<()> {
    let store = ctx.store.as_ref().ok_or_else(|| {
        IngestError::Config(
            "S3_* settings must be set to archive snapshots; use --fixture-dir for local runs"
                .to_string(),
        )
    })?;

    let outcome = store.put_raw_dedup(snapshot, bytes.clone(), force).await?;
    store
        .put_manifest_dedup(
            snapshot,
            &outcome.key,
            sha256,
            bytes.len() as u64,
            content_type(&snapshot.format),
            force,
        )
        .await?;
    Ok(())
}

fn content_type(format: &str) -> &'static str {
    match format.to_ascii_lowercase().as_str() {
        "zip" => "application/zip",
        "pdf" => "application/pdf",
        "csv" => "text/csv",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xls" => "application/vnd.ms-excel",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

/// Validates, accumulates, and writes parsed rows.
///
/// This is the shared inner path used by both [`run_parsed`] and
/// [`run_snapshot_body`]. Expiration is allowed only when `expire_candidate`
/// is true, the run is not dry, limited, or `--snapshot`-filtered, the prepared
/// data is non-empty, and no parse or validation issue was recorded. On
/// success the run is finished;
/// on error it is left running so the caller can record the failure with
/// [`DbWriter::fail_run`].
async fn run_parsed_in_run(
    ctx: &IngestContext,
    snapshot: &Snapshot,
    run_id: Option<i64>,
    parsed: ParseResult,
    expire_candidate: bool,
    writer: Option<&DbWriter>,
    progress: Option<&ProgressReporter>,
) -> Result<(RunCounts, Vec<ParseIssue>)> {
    if !ctx.options.skip_invalid {
        let skipped_issue = parsed
            .issues
            .iter()
            .find(|issue| issue.severity == IssueSeverity::Skipped);
        if let Some(issue) = skipped_issue {
            let counter = if parsed.rows_skipped > 0 {
                format!("{} source row(s) were skipped; ", parsed.rows_skipped)
            } else {
                String::new()
            };
            return Err(IngestError::Parse(format!(
                "{}: {counter}first skipped row: {} row {}: {}; rerun with --skip-invalid to continue",
                snapshot.filename, issue.file, issue.row, issue.message
            )));
        }
        if parsed.rows_skipped > 0 {
            return Err(IngestError::Parse(format!(
                "{}: {} source row(s) were skipped; rerun with --skip-invalid to continue",
                snapshot.filename, parsed.rows_skipped
            )));
        }
    }

    let rows_read = match ctx.options.limit {
        Some(limit) => parsed.rows_read.min(limit),
        None => parsed.rows_read,
    };

    let geocoder = if ctx.options.dry_run {
        CityGeocoder::empty()
    } else {
        crate::db::load_city_geocoder(ctx.writer()?.pool()).await?
    };
    let (data, issues, validation_skipped) =
        prepare_data(ctx, snapshot, parsed.data, parsed.issues, &geocoder)?;
    let rows_skipped = parsed.rows_skipped.saturating_add(validation_skipped);
    let rows_deduplicated = rows_read
        .saturating_sub(rows_skipped)
        .saturating_sub(data.len());
    let expire = expire_allowed(&ctx.options, expire_candidate, &data, rows_skipped);

    if ctx.options.dry_run {
        return Ok((
            RunCounts {
                rows_read,
                rows_skipped,
                rows_deduplicated,
                ..RunCounts::default()
            },
            issues,
        ));
    }

    let writer = writer.or(ctx.writer.as_ref()).ok_or_else(|| {
        IngestError::Config("internal error: ingest writer is required".to_string())
    })?;
    let run_id = run_id.ok_or_else(|| {
        IngestError::Config("internal error: ingest run id is required".to_string())
    })?;

    if let Some(progress) = progress {
        progress.set_phase(Phase::Write).await;
        progress.set_total(data.len()).await;
    }

    let mut counts = match data {
        ParsedData::Stations(stations) => {
            writer
                .write_stations(snapshot, run_id, stations, expire)
                .await?
        }
        ParsedData::NetworkSites(sites) => {
            writer
                .write_network_sites(snapshot, run_id, sites, expire)
                .await?
        }
        ParsedData::Registry(entries) => writer.write_registry(snapshot, run_id, entries).await?,
        ParsedData::PkpLines(lines) => writer.write_pkp_lines(snapshot, run_id, lines).await?,
        ParsedData::PkpGsmR(segments) => writer.write_pkp_gsm_r(snapshot, run_id, segments).await?,
        ParsedData::Reference(channels) => {
            writer
                .write_reference_channels(snapshot, run_id, channels)
                .await?
        }
    };

    counts.rows_read = rows_read;
    counts.rows_skipped = rows_skipped;
    counts.rows_deduplicated = rows_deduplicated;
    if let Some(progress) = progress {
        progress.flush().await;
    }
    writer.finish_run(run_id, counts).await?;
    Ok((counts, issues))
}

/// Applies the row limit, validation, accumulation, and deduplication.
///
/// Returns the number of rows dropped by validation so the caller can add it
/// to the parser-reported skipped count.
fn prepare_data(
    ctx: &IngestContext,
    snapshot: &Snapshot,
    data: ParsedData,
    issues: Vec<ParseIssue>,
    geocoder: &CityGeocoder,
) -> Result<(ParsedData, Vec<ParseIssue>, usize)> {
    let file = snapshot.filename.clone();
    let limit = ctx.options.limit;
    let skip_invalid = ctx.options.skip_invalid;

    let mut issues = issues;
    let mut rows_skipped: usize = 0;
    let data = match data {
        ParsedData::Stations(stations) => {
            let mut accumulator = StationAccumulator::new();
            for (index, mut parsed) in truncate(stations, limit).into_iter().enumerate() {
                if geocoder.apply(&mut parsed.station) {
                    parsed
                        .sources
                        .push(city_centroid_source(&parsed.station, geocoder.meta()));
                }
                match validate_station(&parsed) {
                    Ok(()) => accumulator.add(parsed),
                    Err(message) if skip_invalid => {
                        // PWP and radiolink groups fold several source rows
                        // into one prepared station; their `occurrence_count`
                        // is that source span.
                        let span = parsed.station.occurrence_count.max(1);
                        rows_skipped = rows_skipped.saturating_add(span as usize);
                        issues.push(ParseIssue::skipped(&file, index + 1, message));
                    }
                    Err(message) => return Err(IngestError::Validation(message)),
                }
            }
            ParsedData::Stations(accumulator.finish())
        }
        ParsedData::NetworkSites(sites) => {
            let mut valid = Vec::new();
            for (index, site) in truncate(sites, limit).into_iter().enumerate() {
                match site.validate() {
                    Ok(()) => valid.push(site),
                    Err(error) if skip_invalid => {
                        rows_skipped += 1;
                        issues.push(ParseIssue::skipped(&file, index + 1, error.to_string()));
                    }
                    Err(error) => return Err(IngestError::Validation(error.to_string())),
                }
            }
            ParsedData::NetworkSites(deduplicate_network_sites(valid))
        }
        ParsedData::Registry(entries) => {
            // Registry parsers already apply `--limit` per source record, but
            // one record may expand into several entries (rlok frequencies).
            // Validation skips therefore count prepared entries, not source
            // rows.
            let mut valid = Vec::new();
            for (index, entry) in entries.into_iter().enumerate() {
                match entry.validate() {
                    Ok(()) => valid.push(entry),
                    Err(error) if skip_invalid => {
                        rows_skipped += 1;
                        issues.push(ParseIssue::skipped(&file, index + 1, error.to_string()));
                    }
                    Err(error) => return Err(IngestError::Validation(error.to_string())),
                }
            }
            ParsedData::Registry(deduplicate_registry(valid))
        }
        ParsedData::PkpLines(lines) => ParsedData::PkpLines(truncate(lines, limit)),
        ParsedData::PkpGsmR(segments) => ParsedData::PkpGsmR(truncate(segments, limit)),
        ParsedData::Reference(channels) => ParsedData::Reference(truncate(channels, limit)),
    };

    for issue in &issues {
        tracing::warn!(
            file = issue.file,
            row = issue.row,
            message = issue.message,
            severity = ?issue.severity,
            "parse issue"
        );
    }

    Ok((data, issues, rows_skipped))
}

/// Provenance for a centroid applied during ingest.
///
/// The station's existing source type is kept so the geo source is attached to
/// the same record family; `source_record_id` stays null because GeoNames has
/// no station record. The raw payload carries only the matched name and the
/// pinned reference version.
fn city_centroid_source(station: &StationDraft, meta: &CityCentroidMeta) -> SourceDraft {
    let mut source = SourceDraft::new(
        station.source_type,
        json!({
            "city_centroid": {
                "name": station.location_name,
                "version": meta.source_version,
            }
        }),
    );
    source.source_record_id = None;
    source.source_dataset = Some(GEONAMES_DATASET.to_string());
    source.source_file = Some(GEONAMES_FILE.to_string());
    source.source_url = Some(meta.source_url.clone());
    source.source_license = Some(GEONAMES_LICENSE.to_string());
    source.occurrence_count = 1;
    source
}

fn validate_station(parsed: &ParsedStation) -> std::result::Result<(), String> {
    parsed
        .station
        .validate()
        .map_err(|error| format!("invalid station: {error}"))?;
    for source in &parsed.sources {
        source
            .validate()
            .map_err(|error| format!("invalid source record: {error}"))?;
    }
    Ok(())
}

fn deduplicate_registry(entries: Vec<RegistryEntryDraft>) -> Vec<RegistryEntryDraft> {
    let mut seen = std::collections::HashSet::new();
    entries
        .into_iter()
        .filter(|entry| seen.insert(registry_entry_business_key(entry)))
        .collect()
}

fn truncate<T>(mut rows: Vec<T>, limit: Option<usize>) -> Vec<T> {
    if let Some(limit) = limit {
        rows.truncate(limit);
    }
    rows
}

async fn fail_run(
    ctx: &IngestContext,
    writer: Option<&DbWriter>,
    run_id: Option<i64>,
    error: &IngestError,
) {
    let (Some(run_id), Some(writer)) = (run_id, writer.or(ctx.writer.as_ref())) else {
        return;
    };

    if let Err(fail_error) = writer.fail_run(run_id, &error.to_string()).await {
        tracing::error!(
            run_id,
            error = %fail_error,
            "failed to record the ingest run failure"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiration_requires_an_unlimited_run() {
        assert!(RunOptions::default().should_expire());
        assert!(
            !RunOptions {
                dry_run: true,
                ..RunOptions::default()
            }
            .should_expire()
        );
        assert!(
            RunOptions {
                dry_run: false,
                ..RunOptions::default()
            }
            .should_expire()
        );
        assert!(
            !RunOptions {
                dry_run: false,
                limit: Some(10),
                ..RunOptions::default()
            }
            .should_expire()
        );
        assert!(
            !RunOptions {
                snapshot: Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()),
                ..RunOptions::default()
            }
            .should_expire()
        );
    }

    #[test]
    fn content_types_cover_known_formats() {
        assert_eq!(content_type("ZIP"), "application/zip");
        assert_eq!(content_type("pdf"), "application/pdf");
        assert_eq!(content_type("bin"), "application/octet-stream");
    }

    #[tokio::test]
    async fn run_scope_applies_the_configured_batch_size() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://rf:rf@127.0.0.1:1/rf_platform")
            .expect("lazy pool");
        let config = Config::from_lookup(|_| None).expect("config defaults");
        let ctx = IngestContext::new(
            config,
            RunOptions {
                batch_size: 7,
                ..RunOptions::default()
            },
            Some(DbWriter::new(pool)),
            None,
        )
        .expect("context");

        let (writer, progress) = run_scope(&ctx, Some(1), "RRL").expect("run scope");

        assert_eq!(
            writer.expect("writer").batch_size(),
            7,
            "RunOptions.batch_size must reach the run-scoped writer"
        );
        assert!(progress.is_some(), "a writing run gets a progress reporter");
    }

    #[test]
    fn expiration_is_gated_by_latest_data_and_skipped_rows() {
        let options = RunOptions::default();
        let data = ParsedData::Reference(vec![crate::drafts::ReferenceChannelRow::default()]);
        let empty = ParsedData::Reference(Vec::new());

        assert!(expire_allowed(&options, true, &data, 0));
        assert!(!expire_allowed(&options, false, &data, 0));
        assert!(!expire_allowed(&options, true, &empty, 0));
        assert!(!expire_allowed(&options, true, &data, 1));
        assert!(!expire_allowed(
            &RunOptions {
                dry_run: true,
                ..RunOptions::default()
            },
            true,
            &data,
            0
        ));
        assert!(!expire_allowed(
            &RunOptions {
                limit: Some(1),
                ..RunOptions::default()
            },
            true,
            &data,
            0
        ));
    }

    #[test]
    fn latest_is_computed_per_dataset_before_filtering() {
        let old = snapshot("1070", "2026-09-01");
        let new = snapshot("1070", "2026-10-01");
        let latest = latest_snapshot_dates(&[old.clone(), new.clone()]);

        assert!(!is_latest_snapshot(&latest, &old));
        assert!(is_latest_snapshot(&latest, &new));

        // An old `--snapshot` backfill is selected for parsing but is not the
        // latest snapshot, so it cannot expire rows.
        let selected = eligible_snapshots(
            vec![old.clone(), new.clone()],
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            Some(old.snapshot_date),
        );
        assert_eq!(selected.len(), 1);
        assert!(!is_latest_snapshot(&latest, &selected[0]));

        // An old snapshot of another dataset is still that dataset's latest.
        let other = snapshot("1071", "2026-08-01");
        let latest = latest_snapshot_dates(&[old.clone(), new, other.clone()]);
        assert!(!is_latest_snapshot(&latest, &old));
        assert!(is_latest_snapshot(&latest, &other));
    }

    #[test]
    fn amateur_snapshots_are_not_archived() {
        assert!(!Source::Amateur.archives_raw());
        assert!(Source::Rrl.archives_raw());
    }

    #[test]
    fn fixture_path_rejects_parent_traversal() {
        let directory = tempfile::tempdir().unwrap();
        let mut snapshot = snapshot("1070", "2026-10-01");
        snapshot.filename = "../escape.zip".to_string();

        let error = fixture_path(directory.path(), &snapshot).unwrap_err();

        assert!(
            matches!(error, IngestError::Config(message) if message.contains("filename") && message.contains("../escape.zip"))
        );
    }

    #[tokio::test]
    async fn parser_issues_fail_strict_runs_and_are_returned_when_skipped() {
        let snapshot = snapshot("1070", "2026-10-01");
        let parsed = ParseResult {
            data: ParsedData::Reference(vec![crate::drafts::ReferenceChannelRow::default()]),
            rows_read: 1,
            rows_skipped: 1,
            issues: vec![ParseIssue::skipped("rrl.xlsx", 7, "invalid frequency")],
        };
        let config = Config::from_lookup(|_| None).unwrap();
        let strict = IngestContext::new(
            config.clone(),
            RunOptions {
                dry_run: true,
                ..RunOptions::default()
            },
            None,
            None,
        )
        .unwrap();
        let error = run_parsed_in_run(&strict, &snapshot, None, parsed.clone(), true, None, None)
            .await
            .unwrap_err();
        assert!(
            matches!(error, IngestError::Parse(message) if message.contains("rrl.xlsx") && message.contains("row 7") && message.contains("invalid frequency") && message.contains("--skip-invalid"))
        );

        let skip_invalid = IngestContext::new(
            config.clone(),
            RunOptions {
                dry_run: true,
                skip_invalid: true,
                ..RunOptions::default()
            },
            None,
            None,
        )
        .unwrap();
        let (counts, issues) =
            run_parsed_in_run(&skip_invalid, &snapshot, None, parsed, true, None, None)
                .await
                .expect("skip-invalid continues");
        assert_eq!(counts.rows_skipped, 1);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].file, "rrl.xlsx");
        assert_eq!(issues[0].row, 7);
        assert_eq!(issues[0].message, "invalid frequency");
        assert_eq!(issues[0].severity, IssueSeverity::Skipped);

        let skipped_without_issue = ParseResult {
            data: ParsedData::Reference(vec![crate::drafts::ReferenceChannelRow::default()]),
            rows_read: 2,
            rows_skipped: 1,
            issues: Vec::new(),
        };
        let error = run_parsed_in_run(
            &strict,
            &snapshot,
            None,
            skipped_without_issue,
            true,
            None,
            None,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(error, IngestError::Parse(message) if message.contains("1 source row(s) were skipped") && message.contains("--skip-invalid"))
        );
    }

    #[tokio::test]
    async fn warnings_do_not_block_strict_runs() {
        let snapshot = snapshot("1070", "2026-10-01");
        let parsed = ParseResult {
            data: ParsedData::Reference(vec![crate::drafts::ReferenceChannelRow::default()]),
            rows_read: 1,
            rows_skipped: 0,
            issues: vec![ParseIssue::warning("rrl.xlsx", 7, "invalid coordinates")],
        };
        let ctx = IngestContext::new(
            Config::from_lookup(|_| None).unwrap(),
            RunOptions {
                dry_run: true,
                ..RunOptions::default()
            },
            None,
            None,
        )
        .unwrap();

        let (counts, issues) = run_parsed_in_run(&ctx, &snapshot, None, parsed, true, None, None)
            .await
            .expect("warnings do not fail a strict run");

        assert_eq!(counts.rows_read, 1);
        assert_eq!(counts.rows_skipped, 0);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].severity, IssueSeverity::Warning);
    }

    #[test]
    fn limit_does_not_truncate_expanded_registry_entries() {
        use crate::drafts::ParseContext;
        use crate::sources::registry;

        // One source record whose frequency column lists four values.
        let text = "\
31.10.2026 DC.WML.5101.7254.2025.3 Advanced Protection Systems S.A. stacja radarowa 2780, 2800, 2820, 2840 MHz Gdynia
";
        let parsed = registry::parse_text(
            text,
            "BIP_RLOC",
            &ParseContext::new(snapshot("BIP_RLOC", "2026-10-01"), chrono::Utc::now()),
        );
        assert_eq!(parsed.rows_read, 1);
        assert_eq!(parsed.rows_skipped, 0);
        assert!(parsed.issues.is_empty());
        let ParsedData::Registry(entries) = parsed.data else {
            panic!("expected registry data");
        };
        assert_eq!(entries.len(), 4, "one rlok record expands to four entries");

        let config = Config::from_lookup(|_| None).expect("config defaults");
        let ctx = IngestContext::new(
            config,
            RunOptions {
                dry_run: true,
                limit: Some(1),
                ..RunOptions::default()
            },
            None,
            None,
        )
        .expect("context");

        let (data, issues, skipped) = prepare_data(
            &ctx,
            &snapshot("BIP_RLOC", "2026-10-01"),
            ParsedData::Registry(entries),
            Vec::new(),
            &CityGeocoder::empty(),
        )
        .expect("prepare registry entries");

        let ParsedData::Registry(entries) = data else {
            panic!("expected registry data, got {data:?}");
        };
        assert_eq!(
            entries.len(),
            4,
            "one rlok source record expands to four entries despite --limit 1"
        );
        assert!(issues.is_empty());
        assert_eq!(skipped, 0);
    }

    fn snapshot(dataset_id: &str, snapshot_date: &str) -> Snapshot {
        Snapshot {
            source: Source::Rrl,
            dataset_id: dataset_id.to_string(),
            snapshot_date: NaiveDate::parse_from_str(snapshot_date, "%Y-%m-%d").unwrap(),
            resource_url: format!("https://example.test/{dataset_id}"),
            filename: format!("{dataset_id}.zip"),
            format: "zip".to_string(),
            title: dataset_id.to_string(),
            license: "CC BY 4.0".to_string(),
        }
    }
}
