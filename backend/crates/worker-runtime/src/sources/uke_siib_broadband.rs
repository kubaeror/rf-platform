//! UKE SIIS 2020 archival broadband node adapter (B5).
//!
//! The source is the 1.15 GB `2020.zip` published by the Department of
//! Telecommunications (SIIS). It is a frozen 2020-12-31 snapshot: the archive
//! contains nodes, interfaces and radio ranges, but no cable or line geometry,
//! so it must not be presented as current coverage. The data is CC0 1.0 and is
//! imported with `confidence = 'MEDIUM'`.
//!
//! The ZIP holds five CSVs. Only `2020/infrastructure_node_view.csv` is ever
//! opened; the 4.29 GB `networkendpoint_view.csv` is deliberately ignored.
//! Rows are streamed from a blocking parser to the async writer through a
//! bounded channel in 1,000-row batches, so the roughly 373k nodes are never
//! collected into one `Vec`. The full ZIP is downloaded to a temporary file
//! with a streaming SHA-256 on every non-304 run; downloading the whole archive
//! is the documented cost of the first run.
//!
//! Import is batch-by-batch rather than one transaction: if parsing or a
//! database write fails mid-stream, batches already committed stay in
//! `broadband_sites`. The run is recorded as failed, the fetch cache is marked
//! `ERROR`, and the unchanged tail is repaired by the next successful run,
//! whose prune removes rows not written by that run. Prune only runs when the
//! new snapshot reaches at least 50% of the existing source row count, which
//! protects a truncated download from deleting the archive.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use reqwest::header::{
    ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER, USER_AGENT,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "UKE_SIIB_BROADBAND";
const NODE_MEMBER: &str = "2020/infrastructure_node_view.csv";
const LICENSE: &str = "CC0 1.0";
const ATTRIBUTION: &str = "Urząd Komunikacji Elektronicznej";
const CONFIDENCE: &str = "MEDIUM";
const USER_AGENT_VALUE: &str = "rf-platform-uke-siib-broadband/0.1";
const BATCH_SIZE: usize = 1000;
const CHANNEL_CAPACITY: usize = 8;
const DOWNLOAD_TIMEOUT_SECS: u64 = 1_800;
const MAX_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// One node from `2020/infrastructure_node_view.csv`.
#[derive(Debug, Clone, PartialEq)]
pub struct BroadbandSite {
    pub external_id: String,
    pub operator_id: Option<String>,
    pub operator_name: Option<String>,
    pub name: Option<String>,
    pub node_type: Option<String>,
    pub voivodeship: Option<String>,
    pub county: Option<String>,
    pub municipality: Option<String>,
    pub city: Option<String>,
    pub street: Option<String>,
    pub house_no: Option<String>,
    pub postal_code: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub raw: Value,
}

/// Streams the node CSV, invoking `f` once per row. Rows without an `id` are
/// skipped; malformed records are logged and skipped unless the underlying
/// reader fails.
pub fn for_each_node_csv(
    reader: impl Read,
    mut f: impl FnMut(BroadbandSite) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b',')
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(reader);
    let source_headers = reader
        .headers()
        .context("SIIS broadband node CSV has no header")?
        .clone();
    let headers: Vec<String> = source_headers.iter().map(normalize_header).collect();
    let columns = NodeColumns::new(&headers)?;

    let mut skipped = 0usize;
    for record in reader.records() {
        let record = match record {
            Ok(record) => record,
            Err(error) => {
                if matches!(error.kind(), csv::ErrorKind::Io(_)) {
                    return Err(error).context("SIIS broadband node CSV read failed");
                }
                skipped += 1;
                tracing::warn!(%error, "skipping malformed SIIS broadband node row");
                continue;
            }
        };
        let Some(site) = columns.parse(&record, &headers) else {
            skipped += 1;
            continue;
        };
        f(site)?;
    }
    if skipped > 0 {
        tracing::warn!(skipped, "skipped SIIS broadband node rows");
    }
    Ok(())
}

struct NodeColumns {
    id: usize,
    name: Option<usize>,
    operator_id: Option<usize>,
    operator_name: Option<usize>,
    node_type: Option<usize>,
    voivodeship: Option<usize>,
    county: Option<usize>,
    municipality: Option<usize>,
    city: Option<usize>,
    street: Option<usize>,
    house_no: Option<usize>,
    postal_code: Option<usize>,
    latitude: Option<usize>,
    longitude: Option<usize>,
}

impl NodeColumns {
    fn new(headers: &[String]) -> Result<Self> {
        let find = |name: &str| headers.iter().position(|header| header == name);
        let id = find("id").ok_or_else(|| anyhow!("SIIS broadband node CSV has no id column"))?;
        Ok(Self {
            id,
            name: find("name"),
            operator_id: find("users_entity_id"),
            operator_name: find("users_entity_id_name"),
            node_type: find("owner_type"),
            voivodeship: find("voivodeship_name"),
            county: find("county_name"),
            municipality: find("municipality_name"),
            city: find("city_name"),
            street: find("street_name"),
            house_no: find("house_no"),
            postal_code: find("postal_code"),
            latitude: find("latitude"),
            longitude: find("longitude"),
        })
    }

    fn parse(&self, record: &csv::StringRecord, headers: &[String]) -> Option<BroadbandSite> {
        let external_id = text(record, Some(self.id))?;
        Some(BroadbandSite {
            external_id,
            operator_id: text(record, self.operator_id),
            operator_name: text(record, self.operator_name),
            name: text(record, self.name),
            node_type: text(record, self.node_type),
            voivodeship: text(record, self.voivodeship),
            county: text(record, self.county),
            municipality: text(record, self.municipality),
            city: text(record, self.city),
            street: text(record, self.street),
            house_no: text(record, self.house_no),
            postal_code: text(record, self.postal_code),
            latitude: coordinate(record, self.latitude),
            longitude: coordinate(record, self.longitude),
            raw: raw_row(record, headers),
        })
    }
}

fn normalize_header(raw: &str) -> String {
    raw.trim_start_matches('\u{feff}').trim().to_string()
}

fn text(record: &csv::StringRecord, column: Option<usize>) -> Option<String> {
    let value = record.get(column?)?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn coordinate(record: &csv::StringRecord, column: Option<usize>) -> Option<f64> {
    let value = text(record, column)?;
    value.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn raw_row(record: &csv::StringRecord, headers: &[String]) -> Value {
    let mut raw = Map::with_capacity(headers.len());
    for (index, header) in headers.iter().enumerate() {
        let value = record
            .get(index)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        raw.insert(
            header.clone(),
            value.map_or(Value::Null, |value| Value::String(value.to_string())),
        );
    }
    Value::Object(raw)
}

fn snapshot_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2020, 12, 31).expect("2020-12-31 is a valid date")
}

/// Upserts one bounded batch and returns the number of unique rows written.
async fn upsert_batch(
    pool: &PgPool,
    sites: &[BroadbandSite],
    run_start: DateTime<Utc>,
) -> Result<usize> {
    // PostgreSQL rejects an INSERT whose conflict target repeats in one
    // statement, so keep the last row per node id before building the batch.
    let mut by_id: BTreeMap<&str, &BroadbandSite> = BTreeMap::new();
    for site in sites {
        by_id.insert(&site.external_id, site);
    }
    let rows: Vec<&BroadbandSite> = by_id.into_values().collect();
    if rows.is_empty() {
        return Ok(0);
    }
    let snapshot = snapshot_date();

    let mut query = QueryBuilder::<Postgres>::new(
        "INSERT INTO broadband_sites
             (source, external_id, operator_id, operator_name, name, node_type,
              voivodeship, county, municipality, city, street, house_no,
              postal_code, latitude, longitude, location, snapshot_date, license,
              attribution, confidence, raw, fetched_at, updated_at)
         ",
    );
    query.push_values(&rows, |mut row, site| {
        row.push_bind(SOURCE)
            .push_bind(&site.external_id)
            .push_bind(&site.operator_id)
            .push_bind(&site.operator_name)
            .push_bind(&site.name)
            .push_bind(&site.node_type)
            .push_bind(&site.voivodeship)
            .push_bind(&site.county)
            .push_bind(&site.municipality)
            .push_bind(&site.city)
            .push_bind(&site.street)
            .push_bind(&site.house_no)
            .push_bind(&site.postal_code)
            .push_bind(site.latitude)
            .push_bind(site.longitude);
        match (site.longitude, site.latitude) {
            (Some(longitude), Some(latitude)) => {
                row.push("ST_SetSRID(ST_MakePoint(")
                    .push_bind_unseparated(longitude)
                    .push_unseparated(", ")
                    .push_bind_unseparated(latitude)
                    .push_unseparated("), 4326)::geography");
            }
            _ => {
                row.push("NULL");
            }
        }
        row.push_bind(snapshot)
            .push_bind(LICENSE)
            .push_bind(ATTRIBUTION)
            .push_bind(CONFIDENCE)
            .push_bind(&site.raw)
            .push_bind(run_start)
            .push_bind(run_start);
    });
    query.push(
        " ON CONFLICT (source, external_id) DO UPDATE SET \
             operator_id = EXCLUDED.operator_id, \
             operator_name = EXCLUDED.operator_name, \
             name = EXCLUDED.name, \
             node_type = EXCLUDED.node_type, \
             voivodeship = EXCLUDED.voivodeship, \
             county = EXCLUDED.county, \
             municipality = EXCLUDED.municipality, \
             city = EXCLUDED.city, \
             street = EXCLUDED.street, \
             house_no = EXCLUDED.house_no, \
             postal_code = EXCLUDED.postal_code, \
             latitude = EXCLUDED.latitude, \
             longitude = EXCLUDED.longitude, \
             location = EXCLUDED.location, \
             snapshot_date = EXCLUDED.snapshot_date, \
             license = EXCLUDED.license, \
             attribution = EXCLUDED.attribution, \
             confidence = EXCLUDED.confidence, \
             raw = EXCLUDED.raw, \
             fetched_at = EXCLUDED.fetched_at, \
             updated_at = now()",
    );
    query.build().execute(pool).await?;
    Ok(rows.len())
}

/// Deletes rows not written by this run, but only when the new snapshot is at
/// least half as large as the current source.
async fn prune(
    pool: &PgPool,
    run_start: DateTime<Utc>,
    new_rows: usize,
    existing_rows: i64,
) -> Result<u64> {
    if existing_rows == 0 {
        return Ok(0);
    }
    if (new_rows as i64) * 2 < existing_rows {
        tracing::warn!(
            new_rows,
            existing_rows,
            "skipping SIIS broadband prune: snapshot is smaller than half the current rows"
        );
        return Ok(0);
    }
    let pruned = sqlx::query(
        "DELETE FROM broadband_sites
         WHERE source = $1 AND fetched_at < $2",
    )
    .bind(SOURCE)
    .bind(run_start)
    .execute(pool)
    .await?
    .rows_affected();
    if pruned > 0 {
        tracing::info!(pruned, "pruned stale SIIS broadband sites");
    }
    Ok(pruned)
}

/// Upserts a small snapshot in 1,000-row batches and prunes under the 50%
/// guard. Production streams through [`run`] instead of collecting rows.
pub async fn upsert(
    pool: &PgPool,
    sites: &[BroadbandSite],
    run_start: DateTime<Utc>,
) -> Result<RunStats> {
    let existing: i64 =
        sqlx::query_scalar("SELECT count(*) FROM broadband_sites WHERE source = $1")
            .bind(SOURCE)
            .fetch_one(pool)
            .await?;

    let mut written = 0usize;
    for batch in sites.chunks(BATCH_SIZE) {
        written += upsert_batch(pool, batch, run_start).await?;
    }
    let pruned = prune(pool, run_start, written, existing).await?;
    tracing::info!(
        rows = sites.len(),
        written,
        pruned,
        "SIIS broadband snapshot upserted"
    );

    Ok(RunStats {
        seen: sites.len() as i64,
        changed: written as i64,
        skipped: false,
    })
}

/// Downloads the archival ZIP, streams the node member into the database and
/// records fetch-cache/heartbeat state.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow!("UKE_SIIB_BROADBAND has no bulk source URL"))?;
    let now = Utc::now();
    let request_key = http_cache::redacted_key("uke_siib_broadband", &["resource"]);
    let budget = fetch_runtime::reserve_budget(pool, SOURCE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "UKE_SIIB_BROADBAND budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!("UKE_SIIB_BROADBAND request is in cache backoff; skipping fetch");
        return Ok(Some(RunStats::default()));
    }
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, &request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(DOWNLOAD_TIMEOUT_SECS))
        .user_agent(USER_AGENT_VALUE)
        .build()?;
    let mut request = client.get(url).header(USER_AGENT, USER_AGENT_VALUE);
    if let Some(etag) = conditional.etag.as_deref() {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = conditional.last_modified.as_deref() {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }

    let mut response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("SIIS broadband request failed: {}", error.without_url());
            if let Err(cache_error) = http_cache::record_error(
                pool,
                SOURCE,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await
            {
                tracing::error!(%cache_error, "SIIS broadband cache error write failed");
            }
            anyhow::bail!("{message}");
        }
    };
    let status = response.status();
    let etag = header_value(&response, ETAG);
    let last_modified = header_value(&response, LAST_MODIFIED);

    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, SOURCE, &request_key, now).await?;
        return Ok(Some(RunStats::default()));
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok());
        let next = fetch_runtime::policy::parse_retry_after(retry_after, now)
            .or(Some(now + chrono::Duration::seconds(60)));
        let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            fetch_runtime::ErrorStatus::RateLimited
        } else {
            fetch_runtime::ErrorStatus::Error
        };
        http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            error_status,
            &format!("SIIS broadband HTTP {status}"),
            next,
        )
        .await?;
        anyhow::bail!("SIIS broadband rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("SIIS broadband HTTP {status}"),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await?;
        anyhow::bail!("SIIS broadband fetch failed: HTTP {status}");
    }

    let processed = async {
        if response
            .content_length()
            .is_some_and(|length| length > MAX_ARCHIVE_BYTES)
        {
            bail!("SIIS broadband response exceeds the size limit");
        }

        let download = NamedTempFile::new()
            .context("could not create a temporary file for the SIIS broadband ZIP")?;
        let std_file = download
            .as_file()
            .try_clone()
            .context("could not clone the SIIS broadband temporary file")?;
        let mut output = tokio::fs::File::from_std(std_file);
        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|error| {
            anyhow::anyhow!("SIIS broadband body read failed: {}", error.without_url())
        })? {
            downloaded = downloaded
                .checked_add(chunk.len() as u64)
                .ok_or_else(|| anyhow!("SIIS broadband download size overflow"))?;
            if downloaded > MAX_ARCHIVE_BYTES {
                bail!("SIIS broadband response exceeds the size limit");
            }
            hasher.update(&chunk);
            output
                .write_all(&chunk)
                .await
                .context("could not write the SIIS broadband ZIP to disk")?;
        }
        output
            .flush()
            .await
            .context("could not flush the SIIS broadband ZIP to disk")?;
        drop(output);
        let sha256 = hex::encode(hasher.finalize());
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            fetch_runtime::record_not_modified(pool, SOURCE, &request_key, now).await?;
            return Ok::<_, anyhow::Error>(RunStats::default());
        }
        let zip_path = download.path().to_path_buf();

        let existing: i64 =
            sqlx::query_scalar("SELECT count(*) FROM broadband_sites WHERE source = $1")
                .bind(SOURCE)
                .fetch_one(pool)
                .await?;

        let (sender, mut receiver) =
            tokio::sync::mpsc::channel::<Vec<BroadbandSite>>(CHANNEL_CAPACITY);
        let producer = tokio::task::spawn_blocking(move || stream_node_batches(&zip_path, sender));

        let mut seen = 0usize;
        let mut written = 0usize;
        let mut consumer_error = None;
        while let Some(batch) = receiver.recv().await {
            seen += batch.len();
            match upsert_batch(pool, &batch, now).await {
                Ok(count) => written += count,
                Err(error) => {
                    consumer_error = Some(error);
                    break;
                }
            }
        }
        drop(receiver);
        let producer_result = producer
            .await
            .context("SIIS broadband node parse task panicked")?;
        if let Some(error) = consumer_error {
            return Err(error);
        }
        producer_result?;
        if seen == 0 {
            bail!("SIIS broadband archive contains no valid node rows");
        }

        let pruned = prune(pool, now, written, existing).await?;
        fetch_runtime::record_success(
            pool,
            SOURCE,
            &request_key,
            now,
            etag.as_deref(),
            last_modified.as_deref(),
            &sha256,
        )
        .await?;
        tracing::info!(
            seen,
            written,
            pruned,
            bytes = downloaded,
            "SIIS broadband import complete"
        );

        Ok::<_, anyhow::Error>(RunStats {
            seen: seen as i64,
            changed: written as i64,
            skipped: false,
        })
    }
    .await;

    if let Err(error) = &processed {
        let message = format!(
            "SIIS broadband response processing failed: {}",
            http_cache::without_url_message(error)
        );
        if let Err(cache_error) = http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await
        {
            tracing::error!(%cache_error, "SIIS broadband cache error write failed");
        }
        tracing::warn!(%error, "SIIS broadband response processing failed");
    }

    processed.map(Some)
}

/// Blocking producer: opens only the node member and streams bounded batches.
fn stream_node_batches(
    zip_path: &Path,
    sender: tokio::sync::mpsc::Sender<Vec<BroadbandSite>>,
) -> Result<()> {
    let file = File::open(zip_path)
        .with_context(|| format!("could not open the SIIS broadband ZIP {zip_path:?}"))?;
    let mut archive =
        zip::ZipArchive::new(BufReader::new(file)).context("invalid SIIS broadband ZIP archive")?;
    let mut member = archive
        .by_name(NODE_MEMBER)
        .with_context(|| format!("SIIS broadband archive has no {NODE_MEMBER} member"))?;

    let mut batch = Vec::with_capacity(BATCH_SIZE);
    for_each_node_csv(&mut member, |site| {
        batch.push(site);
        if batch.len() >= BATCH_SIZE {
            sender
                .blocking_send(std::mem::take(&mut batch))
                .map_err(|_| anyhow!("SIIS broadband database consumer stopped"))?;
            batch.reserve(BATCH_SIZE);
        }
        Ok(())
    })?;
    if !batch.is_empty() {
        sender
            .blocking_send(batch)
            .map_err(|_| anyhow!("SIIS broadband database consumer stopped"))?;
    }
    Ok(())
}

fn header_value(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}
