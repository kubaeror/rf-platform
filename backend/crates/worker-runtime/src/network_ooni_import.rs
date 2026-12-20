//! Offline import of OONI aggregated anomaly indicators.
//!
//! Only aggregate rows (`scope`, `entity_code`, `metric='ANOMALY_INDEX'`,
//! `period_start`, `period_end`, `value`, `unit='percent'`, `sample_count`)
//! are accepted from a local CSV/JSON export. Files containing probe-level
//! or raw identifiers (`probe_id`, `measurement_id`, `ip`, `url`, `test_url`,
//! `raw`, `input`, `probe_*`) are rejected. No HTTP is performed. Writes are
//! transactional and touch only `network_network_metrics` and the
//! `network_import_runs` audit row.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::network_refs::{ImportIssue, ImportSummary};
pub use crate::network_sources::SourceGateState;
use crate::network_sources::{check_source_gate_state, is_supported_country_code};

pub const SOURCE: &str = "OONI";
pub const MIN_SAMPLE_COUNT: i64 = 100;
pub const CSV_COLUMNS: [&str; 8] = [
    "scope",
    "entity_code",
    "metric",
    "period_start",
    "period_end",
    "value",
    "unit",
    "sample_count",
];

const FORBIDDEN_FIELDS: [&str; 8] = [
    "probe_id",
    "measurement_id",
    "ip",
    "url",
    "test_url",
    "raw",
    "input",
    "ip_address",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OoniImportFormat {
    #[value(name = "csv")]
    Csv,
    #[value(name = "json")]
    Json,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoniImportRow {
    pub scope: String,
    pub entity_code: String,
    pub metric: String,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub value: f64,
    pub unit: String,
    pub sample_count: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct OoniImportOptions<'a> {
    pub source_key: &'a str,
    pub format: OoniImportFormat,
    pub dataset_name: &'a str,
    pub dataset_version: Option<&'a str>,
    pub dry_run: bool,
}

type RowResult<T> = std::result::Result<T, (&'static str, &'static str)>;

fn issue(row: Option<usize>, code: &str, message: &str) -> ImportIssue {
    ImportIssue {
        row,
        code: code.to_string(),
        message: message.to_string(),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn normalized_field(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn is_forbidden_field(name: &str) -> bool {
    let lower = normalized_field(name);
    FORBIDDEN_FIELDS.contains(&lower.as_str())
        || lower.starts_with("probe_")
        || lower.starts_with("raw_")
        || lower.contains("email")
        || lower.contains("phone")
        || lower.contains("contact")
}

fn parse_period(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.with_timezone(&Utc));
    }
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|naive| naive.and_utc())
}

fn parse_value(raw: &str) -> Option<f64> {
    let value: f64 = raw.trim().parse().ok()?;
    (value.is_finite() && (0.0..=100.0).contains(&value)).then_some(value)
}

fn parse_sample_count(raw: &str) -> RowResult<i64> {
    let value: i64 = raw
        .trim()
        .parse()
        .map_err(|_| ("invalid_sample_count", "sample_count must be an integer"))?;
    if value < MIN_SAMPLE_COUNT {
        return Err((
            "sample_count_below_min",
            "sample_count must be at least 100",
        ));
    }
    Ok(value)
}

#[allow(clippy::too_many_arguments)]
fn build_row(
    scope_raw: &str,
    entity_raw: &str,
    metric_raw: &str,
    period_start_raw: &str,
    period_end_raw: &str,
    value_raw: &str,
    unit_raw: &str,
    sample_count_raw: &str,
) -> RowResult<OoniImportRow> {
    let scope = scope_raw.trim().to_ascii_uppercase();
    if !matches!(scope.as_str(), "COUNTRY" | "ASN") {
        return Err(("invalid_scope", "scope must be COUNTRY or ASN"));
    }
    let entity_code = match scope.as_str() {
        "COUNTRY" => {
            let code = entity_raw.trim().to_ascii_uppercase();
            if code.len() != 2 || !is_supported_country_code(&code) {
                return Err((
                    "invalid_country_code",
                    "entity_code is not a supported European country code",
                ));
            }
            code
        }
        "ASN" => {
            let trimmed = entity_raw.trim();
            if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(("invalid_asn", "entity_code must be an ASN integer"));
            }
            let asn: i64 = trimmed
                .parse()
                .map_err(|_| ("invalid_asn", "entity_code must be an ASN integer"))?;
            if !(1..=4_294_967_295).contains(&asn) {
                return Err(("invalid_asn", "ASN must be between 1 and 4294967295"));
            }
            asn.to_string()
        }
        _ => unreachable!(),
    };
    let metric = metric_raw.trim().to_ascii_uppercase();
    if metric != "ANOMALY_INDEX" {
        return Err(("invalid_metric", "metric must be ANOMALY_INDEX"));
    }
    let unit = unit_raw.trim().to_ascii_lowercase();
    if unit != "percent" {
        return Err(("invalid_unit", "unit must be percent"));
    }
    let period_start = parse_period(period_start_raw).ok_or((
        "invalid_period",
        "period_start must be an RFC3339 timestamp",
    ))?;
    let period_end = parse_period(period_end_raw)
        .ok_or(("invalid_period", "period_end must be an RFC3339 timestamp"))?;
    if period_end <= period_start {
        return Err(("invalid_period", "period_end must be after period_start"));
    }
    let value = parse_value(value_raw).ok_or((
        "invalid_value",
        "value must be finite and between 0 and 100",
    ))?;
    let sample_count = parse_sample_count(sample_count_raw)?;
    Ok(OoniImportRow {
        scope,
        entity_code,
        metric,
        period_start,
        period_end,
        value,
        unit,
        sample_count,
    })
}

/// Parses the aggregated OONI CSV. Forbidden/probe-level columns reject the
/// file; malformed headers reject the file; row-level validation issues are
/// returned without echoing raw values.
pub fn parse_ooni_csv(bytes: &[u8]) -> Result<(Vec<OoniImportRow>, Vec<ImportIssue>)> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(false)
        .from_reader(bytes);
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("invalid OONI CSV header"),
        None => bail!("empty OONI CSV input"),
    };
    let mut columns: HashMap<String, usize> = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = normalized_field(field);
        if name.is_empty() {
            bail!("unexpected_column: empty");
        }
        if is_forbidden_field(&name) {
            bail!("forbidden_field: {name}");
        }
        if !CSV_COLUMNS.contains(&name.as_str()) {
            bail!("unexpected_column: {name}");
        }
        if columns.insert(name.clone(), index).is_some() {
            bail!("duplicate_column: {name}");
        }
    }
    for required in CSV_COLUMNS {
        if !columns.contains_key(required) {
            bail!("missing_column: {required}");
        }
    }
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, record) in records.enumerate() {
        let row_number = index + 2;
        let record = match record {
            Ok(record) => record,
            Err(_) => {
                issues.push(issue(
                    Some(row_number),
                    "invalid_csv_row",
                    "malformed CSV row",
                ));
                continue;
            }
        };
        if record.len() != CSV_COLUMNS.len() {
            issues.push(issue(
                Some(row_number),
                "invalid_csv_row",
                "CSV row must contain exactly the contract columns",
            ));
            continue;
        }
        let field = |name: &str| -> &str { record.get(columns[name]).unwrap_or_default() };
        match build_row(
            field("scope"),
            field("entity_code"),
            field("metric"),
            field("period_start"),
            field("period_end"),
            field("value"),
            field("unit"),
            field("sample_count"),
        ) {
            Ok(row) => rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((rows, issues))
}

fn json_scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Parses aggregated OONI JSON (`{"rows":[...]}` or a top-level array).
/// Forbidden probe-level keys reject the file; only contract keys are
/// allowed on each row.
pub fn parse_ooni_json(bytes: &[u8]) -> Result<(Vec<OoniImportRow>, Vec<ImportIssue>)> {
    let root: Value =
        serde_json::from_slice(bytes).map_err(|_| anyhow!("OONI JSON input is not valid JSON"))?;
    if let Value::Object(object) = &root {
        for key in object.keys() {
            if is_forbidden_field(key) {
                bail!("forbidden_field: {}", normalized_field(key));
            }
        }
    }
    let rows_value = match &root {
        Value::Array(rows) => rows,
        Value::Object(object) => object
            .get("rows")
            .or_else(|| object.get("metrics"))
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("OONI JSON object must contain a rows array"))?,
        _ => bail!("OONI JSON must be an array or an object with rows"),
    };
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in rows_value.iter().enumerate() {
        let row_number = index + 2;
        let Some(object) = value.as_object() else {
            issues.push(issue(
                Some(row_number),
                "invalid_row",
                "OONI row must be a JSON object",
            ));
            continue;
        };
        let mut forbidden = None;
        let mut unexpected = None;
        for key in object.keys() {
            let name = normalized_field(key);
            if is_forbidden_field(&name) {
                forbidden = Some(name);
                break;
            }
            if !CSV_COLUMNS.contains(&name.as_str()) {
                unexpected = Some(name);
            }
        }
        if let Some(name) = forbidden {
            bail!("forbidden_field: {name}");
        }
        if let Some(name) = unexpected {
            bail!("unexpected_field: {name}");
        }
        let get =
            |name: &str| -> Option<String> { object.get(name).and_then(json_scalar_to_string) };
        let fields = (
            get("scope"),
            get("entity_code"),
            get("metric"),
            get("period_start"),
            get("period_end"),
            get("value"),
            get("unit"),
            get("sample_count"),
        );
        let (
            Some(scope),
            Some(entity_code),
            Some(metric),
            Some(period_start),
            Some(period_end),
            Some(value),
            Some(unit),
            Some(sample_count),
        ) = fields
        else {
            issues.push(issue(
                Some(row_number),
                "invalid_row",
                "OONI row is missing a required contract field",
            ));
            continue;
        };
        match build_row(
            &scope,
            &entity_code,
            &metric,
            &period_start,
            &period_end,
            &value,
            &unit,
            &sample_count,
        ) {
            Ok(row) => rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((rows, issues))
}

pub fn parse_ooni(
    format: OoniImportFormat,
    bytes: &[u8],
) -> Result<(Vec<OoniImportRow>, Vec<ImportIssue>)> {
    match format {
        OoniImportFormat::Csv => parse_ooni_csv(bytes),
        OoniImportFormat::Json => parse_ooni_json(bytes),
    }
}

pub fn ensure_ooni_rows_valid(rows: &[OoniImportRow], issues: &[ImportIssue]) -> Result<()> {
    if !issues.is_empty() {
        let details = issues
            .iter()
            .map(|issue| format!("{}: {}", issue.code, issue.message))
            .collect::<Vec<_>>()
            .join("; ");
        bail!("OONI validation failed: {details}");
    }
    if rows.is_empty() {
        bail!("OONI import has no rows");
    }
    Ok(())
}

pub async fn check_ooni_source_gate(pool: &PgPool, source_key: &str) -> Result<SourceGateState> {
    check_source_gate_state(pool, source_key).await
}

async fn record_ooni_audit(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    options: OoniImportOptions<'_>,
    file_sha256: &str,
    counts: &serde_json::Value,
    started_at: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'METRICS', $2, $3, $4, $5, 'SUCCEEDED', $6,
                 GREATEST(clock_timestamp(), $6))",
    )
    .bind(options.source_key)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(file_sha256)
    .bind(counts)
    .bind(started_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn import_ooni(
    pool: &PgPool,
    options: OoniImportOptions<'_>,
    bytes: &[u8],
) -> Result<ImportSummary> {
    if options.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    if !options.source_key.trim().eq_ignore_ascii_case(SOURCE) {
        bail!("unsupported OONI source");
    }
    let gate = check_ooni_source_gate(pool, SOURCE).await?;
    if gate == SourceGateState::Missing {
        bail!("source not found: {SOURCE}");
    }
    if !options.dry_run && gate != SourceGateState::Approved {
        bail!("source gate blocked: {SOURCE}");
    }

    let (rows, issues) = parse_ooni(options.format, bytes)?;
    ensure_ooni_rows_valid(&rows, &issues)?;

    let mut tx = pool.begin().await?;
    let in_scope: HashSet<String> =
        sqlx::query_scalar("SELECT code::text FROM geo_countries WHERE in_scope")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();
    let mut accepted: Vec<&OoniImportRow> = Vec::new();
    type MetricKey = (String, String, String, DateTime<Utc>, DateTime<Utc>);
    let mut seen: HashSet<MetricKey> = HashSet::new();
    let mut skipped = 0_usize;
    for row in &rows {
        if row.scope == "COUNTRY" && !in_scope.contains(&row.entity_code) {
            let _ = tx.rollback().await;
            bail!("invalid_country_code: country is not in scope");
        }
        let key = (
            row.scope.clone(),
            row.entity_code.clone(),
            row.metric.clone(),
            row.period_start,
            row.period_end,
        );
        if !seen.insert(key) {
            skipped += 1;
            continue;
        }
        accepted.push(row);
    }
    if accepted.is_empty() {
        let _ = tx.rollback().await;
        bail!("OONI import has no accepted rows");
    }
    let mut summary = ImportSummary {
        accepted: accepted.len(),
        rejected: 0,
        skipped,
        ..Default::default()
    };
    if options.dry_run {
        let _ = tx.rollback().await;
        return Ok(summary);
    }

    let audit_started_at: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut *tx)
        .await?;
    let run_started_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT GREATEST(
             now(),
             COALESCE(
                 (SELECT max(fetched_at) FROM network_network_metrics
                  WHERE source_key = $1),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(SOURCE)
    .fetch_one(&mut *tx)
    .await?;
    for row in &accepted {
        sqlx::query(
            "INSERT INTO network_network_metrics
                 (source_key, scope, entity_code, metric, period_start, period_end,
                  value, unit, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true)
             ON CONFLICT (source_key, scope, entity_code, metric, period_start, period_end)
             DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(SOURCE)
        .bind(&row.scope)
        .bind(&row.entity_code)
        .bind(&row.metric)
        .bind(row.period_start)
        .bind(row.period_end)
        .bind(row.value)
        .bind(&row.unit)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }
    let deactivated = sqlx::query(
        "UPDATE network_network_metrics
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(SOURCE)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?
    .rows_affected() as usize;
    let counts = serde_json::json!({
        "accepted": summary.accepted,
        "rejected": summary.rejected,
        "skipped": summary.skipped,
    });
    record_ooni_audit(
        &mut tx,
        options,
        &sha256_hex(bytes),
        &counts,
        audit_started_at,
    )
    .await?;
    tx.commit().await?;
    summary.deactivated = deactivated;
    Ok(summary)
}
