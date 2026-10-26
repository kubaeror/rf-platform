//! Ingestion pipeline: fetch, parse, validate, accumulate, and write snapshots.
//!
//! [`run_parsed`] is the shared write path and the unit-test seam: it accepts
//! an already parsed [`ParseResult`] and applies validation, limits, station
//! accumulation, deduplication, and the database writer. [`run_source`] adds
//! discovery and fetching around it, while [`run_snapshots`] processes a
//! pre-built snapshot list for acceptance tests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bytes::Bytes;
use chrono::NaiveDate;
use core_models::dedup::deduplicate_network_sites;
use core_models::keys::registry_entry_business_key;
use core_models::models::RegistryEntryDraft;

use crate::archive::{RawArchive, sha256_hex};
use crate::cli::RunArgs;
use crate::config::Config;
use crate::dane::Snapshot;
use crate::db::DbWriter;
use crate::drafts::{
    ParseIssue, ParseResult, ParsedData, ParsedStation, RunCounts, StationAccumulator,
};
use crate::error::{IngestError, Result};
use crate::http::HttpClient;
use crate::s3::RawStore;
use crate::sources::Source;

/// Options that control one pipeline run.
#[derive(Debug, Clone, Default)]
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
        }
    }

    /// Reports whether this run may expire missing rows.
    ///
    /// Dry runs never write, and a limited run only sees part of a snapshot, so
    /// neither may expire rows.
    pub fn should_expire(&self) -> bool {
        !self.dry_run && self.limit.is_none()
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
        let http = HttpClient::new(&config)?;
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
        let http = HttpClient::new(&config)?;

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

/// Counters and problems reported for one source.
#[derive(Debug, Clone)]
pub struct SourceReport {
    /// Source that was ingested.
    pub source: Source,
    /// Number of snapshots discovered or supplied.
    pub snapshots: usize,
    /// Source rows read.
    pub rows_read: usize,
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
            inserted: 0,
            updated: 0,
            expired: 0,
            issues: Vec::new(),
            error: None,
        }
    }
}

/// Runs the shared validation, accumulation, and write path for one snapshot.
///
/// In dry-run mode this validates and accumulates rows but never touches the
/// database. Expiration is enabled unless the run is dry or limited; callers
/// that process several snapshots of one source should use the internal
/// variant that only expires the latest snapshot.
pub async fn run_parsed(
    ctx: &IngestContext,
    snapshot: &Snapshot,
    parsed: ParseResult,
) -> Result<RunCounts> {
    let expire = ctx.options.should_expire();
    let run_id = if ctx.options.dry_run {
        None
    } else {
        Some(ctx.writer()?.start_run(snapshot).await?)
    };

    match execute_parsed(ctx, snapshot, run_id, parsed, expire).await {
        Ok((counts, _issues)) => Ok(counts),
        Err(error) => {
            fail_run(ctx, run_id, &error).await;
            Err(error)
        }
    }
}

/// Discovers and ingests every snapshot of one source.
pub async fn run_source(ctx: &IngestContext, source: Source) -> Result<SourceReport> {
    let mut snapshots = source.discover(ctx).await?;
    snapshots.retain(|snapshot| {
        snapshot.snapshot_date >= ctx.config.cutoff
            && ctx
                .options
                .snapshot
                .is_none_or(|date| date == snapshot.snapshot_date)
    });

    run_snapshot_group(ctx, source, snapshots).await
}

/// Ingests every source in canonical order.
///
/// Errors are collected per source so one failing source does not stop the
/// others unless `fail_fast` is set.
pub async fn run_all(ctx: &IngestContext) -> Vec<SourceReport> {
    run_selected(ctx, Source::all()).await
}

/// Ingests the given sources in order, collecting per-source reports.
pub async fn run_selected(ctx: &IngestContext, sources: &[Source]) -> Vec<SourceReport> {
    let mut reports = Vec::with_capacity(sources.len());

    for &source in sources {
        match run_source(ctx, source).await {
            Ok(report) => reports.push(report),
            Err(error) => {
                let mut report = SourceReport::new(source);
                report.error = Some(error.to_string());
                reports.push(report);
                if ctx.options.fail_fast {
                    break;
                }
            }
        }
    }

    reports
}

/// Processes a pre-built snapshot list without discovery.
///
/// Snapshots are grouped by source and processed in date order. This is the
/// acceptance-test entry point for fixture runs.
pub async fn run_snapshots(
    ctx: &IngestContext,
    snapshots: Vec<Snapshot>,
) -> Result<Vec<SourceReport>> {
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
        reports.push(run_snapshot_group(ctx, source, snapshots).await?);
    }
    Ok(reports)
}

async fn run_snapshot_group(
    ctx: &IngestContext,
    source: Source,
    mut snapshots: Vec<Snapshot>,
) -> Result<SourceReport> {
    snapshots.sort_by_key(|snapshot| snapshot.snapshot_date);
    let latest = snapshots
        .iter()
        .map(|snapshot| snapshot.snapshot_date)
        .max();

    let mut report = SourceReport::new(source);
    report.snapshots = snapshots.len();

    for snapshot in &snapshots {
        if !ctx.options.dry_run && !ctx.options.force {
            let writer = ctx.writer()?;
            if writer.find_successful_run(snapshot).await?.is_some() {
                tracing::info!(
                    source = source.as_str(),
                    snapshot = %snapshot.snapshot_date,
                    "skipping snapshot that already succeeded"
                );
                continue;
            }
        }

        let expire = ctx.options.should_expire() && Some(snapshot.snapshot_date) == latest;
        let (counts, issues) = run_snapshot(ctx, source, snapshot, expire).await?;

        report.rows_read += counts.rows_read;
        report.inserted += counts.inserted;
        report.updated += counts.updated;
        report.expired += counts.expired;
        report.issues.extend(issues);
    }

    Ok(report)
}

async fn run_snapshot(
    ctx: &IngestContext,
    source: Source,
    snapshot: &Snapshot,
    expire: bool,
) -> Result<(RunCounts, Vec<ParseIssue>)> {
    let run_id = if ctx.options.dry_run {
        None
    } else {
        Some(ctx.writer()?.start_run(snapshot).await?)
    };

    let result = run_snapshot_body(ctx, source, snapshot, run_id, expire).await;
    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            fail_run(ctx, run_id, &error).await;
            Err(error)
        }
    }
}

async fn run_snapshot_body(
    ctx: &IngestContext,
    source: Source,
    snapshot: &Snapshot,
    run_id: Option<i64>,
    expire: bool,
) -> Result<(RunCounts, Vec<ParseIssue>)> {
    let bytes = fetch_snapshot(ctx, snapshot).await?;
    let sha256 = sha256_hex(&bytes);

    if let Some(run_id) = run_id {
        ctx.writer()?.set_file_sha256(run_id, &sha256).await?;
    }

    if !ctx.options.dry_run && ctx.options.fixture_dir.is_none() {
        archive_snapshot(ctx, snapshot, &bytes, &sha256).await?;
    }

    let archive = RawArchive::from_bytes(snapshot, bytes)?;
    let parsed = source.parse(&archive, ctx)?;
    execute_parsed(ctx, snapshot, run_id, parsed, expire).await
}

async fn fetch_snapshot(ctx: &IngestContext, snapshot: &Snapshot) -> Result<Bytes> {
    if let Some(directory) = &ctx.options.fixture_dir {
        let path = fixture_path(directory, snapshot)?;
        let bytes = tokio::fs::read(&path).await.map_err(|error| {
            IngestError::Io(std::io::Error::new(
                error.kind(),
                format!("failed to read fixture {}: {error}", path.display()),
            ))
        })?;
        return Ok(Bytes::from(bytes));
    }

    ctx.http.get_bytes(&snapshot.resource_url).await
}

fn fixture_path(directory: &Path, snapshot: &Snapshot) -> Result<PathBuf> {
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
) -> Result<()> {
    let store = ctx.store.as_ref().ok_or_else(|| {
        IngestError::Config(
            "S3_* settings must be set to archive snapshots; use --fixture-dir for local runs"
                .to_string(),
        )
    })?;

    let key = store.put_raw(snapshot, bytes.clone()).await?;
    store
        .put_manifest(
            snapshot,
            &key,
            sha256,
            bytes.len() as u64,
            content_type(&snapshot.format),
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
/// On success the run is finished; on error it is left running so the caller
/// can record the failure with [`DbWriter::fail_run`].
async fn execute_parsed(
    ctx: &IngestContext,
    snapshot: &Snapshot,
    run_id: Option<i64>,
    parsed: ParseResult,
    expire: bool,
) -> Result<(RunCounts, Vec<ParseIssue>)> {
    let data_len = parsed.data.len();
    let rows_read = match ctx.options.limit {
        Some(limit) => parsed.rows_read.max(data_len).min(limit),
        None => parsed.rows_read.max(data_len),
    };

    let (data, issues) = prepare_data(ctx, snapshot, parsed.data, parsed.issues)?;

    if ctx.options.dry_run {
        return Ok((
            RunCounts {
                rows_read,
                ..RunCounts::default()
            },
            issues,
        ));
    }

    let writer = ctx.writer()?;
    let run_id = run_id.ok_or_else(|| {
        IngestError::Config("internal error: ingest run id is required".to_string())
    })?;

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
    writer.finish_run(run_id, counts).await?;
    Ok((counts, issues))
}

/// Applies the row limit, validation, accumulation, and deduplication.
fn prepare_data(
    ctx: &IngestContext,
    snapshot: &Snapshot,
    data: ParsedData,
    issues: Vec<ParseIssue>,
) -> Result<(ParsedData, Vec<ParseIssue>)> {
    let file = snapshot.filename.clone();
    let limit = ctx.options.limit;
    let skip_invalid = ctx.options.skip_invalid;

    let mut issues = issues;
    let data = match data {
        ParsedData::Stations(stations) => {
            let mut accumulator = StationAccumulator::new();
            for (index, parsed) in truncate(stations, limit).into_iter().enumerate() {
                match validate_station(&parsed) {
                    Ok(()) => accumulator.add(parsed),
                    Err(message) if skip_invalid => issues.push(ParseIssue {
                        file: file.clone(),
                        row: index + 1,
                        message,
                    }),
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
                    Err(error) if skip_invalid => issues.push(ParseIssue {
                        file: file.clone(),
                        row: index + 1,
                        message: error.to_string(),
                    }),
                    Err(error) => return Err(IngestError::Validation(error.to_string())),
                }
            }
            ParsedData::NetworkSites(deduplicate_network_sites(valid))
        }
        ParsedData::Registry(entries) => {
            let mut valid = Vec::new();
            for (index, entry) in truncate(entries, limit).into_iter().enumerate() {
                match entry.validate() {
                    Ok(()) => valid.push(entry),
                    Err(error) if skip_invalid => issues.push(ParseIssue {
                        file: file.clone(),
                        row: index + 1,
                        message: error.to_string(),
                    }),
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
            "parse issue"
        );
    }

    Ok((data, issues))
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

async fn fail_run(ctx: &IngestContext, run_id: Option<i64>, error: &IngestError) {
    let (Some(run_id), Some(writer)) = (run_id, ctx.writer.as_ref()) else {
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
    }

    #[test]
    fn content_types_cover_known_formats() {
        assert_eq!(content_type("ZIP"), "application/zip");
        assert_eq!(content_type("pdf"), "application/pdf");
        assert_eq!(content_type("bin"), "application/octet-stream");
    }
}
