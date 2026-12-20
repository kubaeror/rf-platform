//! Offline performance aggregate import for M-Lab NDT and Ookla Open Data.
//!
//! The parser reads synthetic/exported aggregate rows only (country, optional
//! city reference/name, optional ASN/operator name, network kind, period,
//! sample count, and median metrics). Country rows are resolved against active
//! `network_cities`/`network_operators` without fabricating cities or
//! operators; ambiguous matches stay NULL. Accepted rows are upserted in one
//! transaction with an audit row; rejected rows stay reported in
//! `ImportSummary.errors`. No raw records, IPs, UUIDs, or contacts are stored.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

use crate::network_refs::{ImportIssue, ImportSummary};
pub use crate::network_routes_import::SourceGateState;

pub const MIN_SAMPLE_COUNT: i64 = 100;

const MAX_ASN: i64 = 4_294_967_295;
const MAX_OPERATOR_NAME_CHARS: usize = 200;
const MAX_OPERATOR_KEY_CHARS: usize = 200;
const MAX_ROWS: usize = 100_000;

const CSV_COLUMNS: [&str; 12] = [
    "country_code",
    "city_ref",
    "city_name",
    "operator_asn",
    "operator_name",
    "network_kind",
    "period_start",
    "period_end",
    "sample_count",
    "median_download_mbps",
    "median_upload_mbps",
    "median_latency_ms",
];

const SUPPORTED_COUNTRIES: [&str; 50] = [
    "AD", "AL", "AT", "AX", "BA", "BE", "BG", "BY", "CH", "CY", "CZ", "DE", "DK", "EE", "ES", "FI",
    "FO", "FR", "GB", "GG", "GI", "GR", "HR", "HU", "IE", "IM", "IS", "IT", "JE", "LI", "LT", "LU",
    "LV", "MC", "MD", "ME", "MK", "MT", "NL", "NO", "PL", "PT", "RO", "RS", "SE", "SI", "SK", "SM",
    "UA", "VA",
];

const PERFORMANCE_SOURCES: [&str; 2] = ["MLAB_NDT", "OOKLA_OPEN"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum PerfImportFormat {
    #[value(name = "csv")]
    Csv,
    #[value(name = "json")]
    Json,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PerfImportRow {
    pub country_code: String,
    pub city_ref: Option<String>,
    pub city_name: Option<String>,
    pub operator_asn: Option<i64>,
    pub operator_name: Option<String>,
    pub network_kind: String,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub sample_count: i64,
    pub median_download_mbps: Option<f64>,
    pub median_upload_mbps: Option<f64>,
    pub median_latency_ms: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct PerfImportOptions<'a> {
    pub source_key: &'a str,
    pub format: PerfImportFormat,
    pub dataset_name: &'a str,
    pub dataset_version: Option<&'a str>,
    pub dry_run: bool,
}

type RowResult<T> = std::result::Result<T, (&'static str, &'static str)>;
type NumberedRows = Vec<(usize, PerfImportRow)>;
type ParsedPerfRows = (NumberedRows, Vec<ImportIssue>);
type PerfGateRow = (bool, String, bool, Option<String>, Option<NaiveDate>);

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

fn optional_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn normalize_country_code(raw: Option<&str>) -> RowResult<String> {
    let value = raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_uppercase)
        .ok_or((
            "invalid_country_code",
            "country_code must be a two-letter geo_countries code",
        ))?;
    if value.len() != 2 || !SUPPORTED_COUNTRIES.contains(&value.as_str()) {
        return Err((
            "invalid_country_code",
            "country_code is not an in-scope geo_countries code",
        ));
    }
    Ok(value)
}

fn normalize_network_kind(raw: Option<&str>) -> RowResult<String> {
    let value = raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_uppercase)
        .ok_or((
            "invalid_network_kind",
            "network_kind must be FIXED, MOBILE, or ALL",
        ))?;
    if !matches!(value.as_str(), "FIXED" | "MOBILE" | "ALL") {
        return Err((
            "invalid_network_kind",
            "network_kind must be FIXED, MOBILE, or ALL",
        ));
    }
    Ok(value)
}

fn parse_date_str(raw: &str) -> RowResult<NaiveDate> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(("invalid_date", "period dates must use YYYY-MM-DD"));
    }
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| ("invalid_date", "period dates must use YYYY-MM-DD"))?;
    if !(2000..=2100).contains(&date.year()) {
        return Err((
            "invalid_period",
            "period years must be between 2000 and 2100",
        ));
    }
    Ok(date)
}

fn parse_sample_count_value(value: i64) -> RowResult<i64> {
    if value < MIN_SAMPLE_COUNT {
        return Err((
            "sample_count_below_min",
            "sample_count must be at least 100",
        ));
    }
    Ok(value)
}

fn parse_sample_count_str(raw: &str) -> RowResult<i64> {
    let value: i64 = raw
        .trim()
        .parse()
        .map_err(|_| ("invalid_sample_count", "sample_count must be an integer"))?;
    parse_sample_count_value(value)
}

fn parse_metric_value(value: f64) -> RowResult<Option<f64>> {
    if !value.is_finite() || value < 0.0 {
        return Err((
            "invalid_metric",
            "median metrics must be finite and non-negative",
        ));
    }
    Ok(Some(value))
}

fn parse_metric_str(raw: &str) -> RowResult<Option<f64>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: f64 = trimmed.parse().map_err(|_| {
        (
            "invalid_metric",
            "median metrics must be finite and non-negative",
        )
    })?;
    parse_metric_value(value)
}

fn parse_optional_asn_value(raw: Option<&str>) -> RowResult<Option<i64>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: i64 = trimmed
        .parse()
        .map_err(|_| ("invalid_operator_asn", "operator_asn must be a valid ASN"))?;
    if !(1..=MAX_ASN).contains(&value) {
        return Err((
            "invalid_operator_asn",
            "operator_asn must be 1..=4294967295",
        ));
    }
    Ok(Some(value))
}

fn validate_operator_name(name: Option<String>) -> RowResult<Option<String>> {
    let Some(name) = name else {
        return Ok(None);
    };
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_OPERATOR_NAME_CHARS
        || trimmed.contains('@')
        || trimmed.chars().any(char::is_control)
    {
        return Err((
            "invalid_operator_name",
            "operator_name must be <=200 chars without @ or control characters",
        ));
    }
    Ok(Some(trimmed.to_string()))
}

fn approximate_operator_key(asn: Option<i64>, operator_name: Option<&str>) -> String {
    if let Some(asn) = asn {
        return format!("asn:{asn}");
    }
    match operator_name {
        Some(name) => format!("name:{}", name.to_lowercase()),
        None => String::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn make_row(
    country_code: String,
    city_ref: Option<String>,
    city_name: Option<String>,
    operator_asn: Option<i64>,
    operator_name_raw: Option<String>,
    network_kind: String,
    period_start: NaiveDate,
    period_end: NaiveDate,
    sample_count: i64,
    median_download_mbps: Option<f64>,
    median_upload_mbps: Option<f64>,
    median_latency_ms: Option<f64>,
) -> RowResult<PerfImportRow> {
    if period_start > period_end {
        return Err((
            "invalid_period",
            "period_start must be on or before period_end",
        ));
    }
    if median_download_mbps.is_none() && median_upload_mbps.is_none() && median_latency_ms.is_none()
    {
        return Err((
            "missing_metrics",
            "at least one median performance metric is required",
        ));
    }
    let operator_name = validate_operator_name(operator_name_raw)?;
    let operator_key = approximate_operator_key(operator_asn, operator_name.as_deref());
    if operator_key.chars().count() > MAX_OPERATOR_KEY_CHARS {
        return Err((
            "operator_key_too_long",
            "operator_key must be at most 200 characters",
        ));
    }
    Ok(PerfImportRow {
        country_code,
        city_ref,
        city_name,
        operator_asn,
        operator_name,
        network_kind,
        period_start,
        period_end,
        sample_count,
        median_download_mbps,
        median_upload_mbps,
        median_latency_ms,
    })
}

fn parse_perf_csv_internal(bytes: &[u8]) -> Result<ParsedPerfRows> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(bytes);
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("invalid_csv_header: malformed CSV header"),
        None => bail!("empty_csv_input: input is empty"),
    };
    if header.len() != CSV_COLUMNS.len() {
        bail!("invalid_csv_header: expected exactly 12 columns");
    }
    let mut columns = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = field.trim().to_ascii_lowercase();
        if !CSV_COLUMNS.contains(&name.as_str()) {
            bail!("unexpected_csv_column: CSV contains a non-contract column");
        }
        if columns.insert(name, index).is_some() {
            bail!("duplicate_csv_column: CSV contains a duplicate column");
        }
    }
    for column in CSV_COLUMNS {
        if !columns.contains_key(column) {
            bail!("missing_csv_column: {column}");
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
                "malformed CSV row",
            ));
            continue;
        }
        let field = |name: &str| record.get(columns[name]).unwrap_or_default().trim();
        let parsed = (|| -> RowResult<PerfImportRow> {
            let country_code = normalize_country_code(Some(field("country_code")))?;
            let city_ref = optional_trimmed(field("city_ref"));
            let city_name = optional_trimmed(field("city_name"));
            let operator_asn = parse_optional_asn_value(Some(field("operator_asn")))?;
            let operator_name_raw = optional_trimmed(field("operator_name"));
            let network_kind = normalize_network_kind(Some(field("network_kind")))?;
            let period_start = parse_date_str(field("period_start"))?;
            let period_end = parse_date_str(field("period_end"))?;
            let sample_count = parse_sample_count_str(field("sample_count"))?;
            let median_download_mbps = parse_metric_str(field("median_download_mbps"))?;
            let median_upload_mbps = parse_metric_str(field("median_upload_mbps"))?;
            let median_latency_ms = parse_metric_str(field("median_latency_ms"))?;
            make_row(
                country_code,
                city_ref,
                city_name,
                operator_asn,
                operator_name_raw,
                network_kind,
                period_start,
                period_end,
                sample_count,
                median_download_mbps,
                median_upload_mbps,
                median_latency_ms,
            )
        })();
        match parsed {
            Ok(row) => rows.push((row_number, row)),
            Err((code, message)) => {
                issues.push(issue(Some(row_number), code, message));
            }
        }
    }
    Ok((rows, issues))
}

pub fn parse_perf_csv(bytes: &[u8]) -> Result<(Vec<PerfImportRow>, Vec<ImportIssue>)> {
    let (rows, issues) = parse_perf_csv_internal(bytes)?;
    Ok((rows.into_iter().map(|(_, row)| row).collect(), issues))
}

fn json_optional_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
    code: &'static str,
    message: &'static str,
) -> RowResult<Option<String>> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(optional_trimmed(text)),
        Some(_) => Err((code, message)),
    }
}

fn parse_optional_asn_json(value: Option<&Value>) -> RowResult<Option<i64>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            let asn = number
                .as_i64()
                .filter(|value| (1..=MAX_ASN).contains(value))
                .ok_or((
                    "invalid_operator_asn",
                    "operator_asn must be 1..=4294967295",
                ))?;
            Ok(Some(asn))
        }
        Some(Value::String(text)) => parse_optional_asn_value(Some(text)),
        Some(_) => Err(("invalid_operator_asn", "operator_asn must be a valid ASN")),
    }
}

fn parse_metric_json(value: Option<&Value>) -> RowResult<Option<f64>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            let value = number.as_f64().ok_or((
                "invalid_metric",
                "median metrics must be finite and non-negative",
            ))?;
            parse_metric_value(value)
        }
        Some(Value::String(text)) => parse_metric_str(text),
        Some(_) => Err((
            "invalid_metric",
            "median metrics must be finite and non-negative",
        )),
    }
}

fn parse_sample_count_json(value: Option<&Value>) -> RowResult<i64> {
    match value {
        Some(Value::Number(number)) => {
            let count = number
                .as_i64()
                .ok_or(("invalid_sample_count", "sample_count must be an integer"))?;
            parse_sample_count_value(count)
        }
        Some(Value::String(text)) => parse_sample_count_str(text),
        _ => Err(("invalid_sample_count", "sample_count must be an integer")),
    }
}

fn parse_json_row(object: &serde_json::Map<String, Value>) -> RowResult<PerfImportRow> {
    let country_code = normalize_country_code(object.get("country_code").and_then(Value::as_str))?;
    let city_ref = json_optional_string(
        object,
        "city_ref",
        "invalid_field",
        "city_ref must be a string or null",
    )?;
    let city_name = json_optional_string(
        object,
        "city_name",
        "invalid_field",
        "city_name must be a string or null",
    )?;
    let operator_asn = parse_optional_asn_json(object.get("operator_asn"))?;
    let operator_name_raw = match object.get("operator_name") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => optional_trimmed(text),
        Some(_) => {
            return Err((
                "invalid_operator_name",
                "operator_name must be a string or null",
            ));
        }
    };
    let network_kind = normalize_network_kind(object.get("network_kind").and_then(Value::as_str))?;
    let period_start = parse_date_str(
        object
            .get("period_start")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )?;
    let period_end = parse_date_str(
        object
            .get("period_end")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )?;
    let sample_count = parse_sample_count_json(object.get("sample_count"))?;
    let median_download_mbps = parse_metric_json(object.get("median_download_mbps"))?;
    let median_upload_mbps = parse_metric_json(object.get("median_upload_mbps"))?;
    let median_latency_ms = parse_metric_json(object.get("median_latency_ms"))?;
    make_row(
        country_code,
        city_ref,
        city_name,
        operator_asn,
        operator_name_raw,
        network_kind,
        period_start,
        period_end,
        sample_count,
        median_download_mbps,
        median_upload_mbps,
        median_latency_ms,
    )
}

fn parse_perf_json_internal(bytes: &[u8]) -> Result<ParsedPerfRows> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!("invalid_json: input is not valid JSON"))?;
    let array = match &value {
        Value::Array(array) => array,
        Value::Object(object) => object
            .get("rows")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("invalid_json: rows must be an array"))?,
        _ => bail!("invalid_json: root must be an array or an object with rows"),
    };
    if array.len() > MAX_ROWS {
        bail!("invalid_json: too many rows");
    }
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, item) in array.iter().enumerate() {
        let row_number = index + 1;
        let Some(object) = item.as_object() else {
            issues.push(issue(
                Some(row_number),
                "invalid_json_field",
                "row must be an object",
            ));
            continue;
        };
        match parse_json_row(object) {
            Ok(row) => rows.push((row_number, row)),
            Err((code, message)) => {
                issues.push(issue(Some(row_number), code, message));
            }
        }
    }
    Ok((rows, issues))
}

pub fn parse_perf_json(bytes: &[u8]) -> Result<(Vec<PerfImportRow>, Vec<ImportIssue>)> {
    let (rows, issues) = parse_perf_json_internal(bytes)?;
    Ok((rows.into_iter().map(|(_, row)| row).collect(), issues))
}

pub async fn check_perf_source_gate(pool: &PgPool, source_key: &str) -> Result<SourceGateState> {
    let row: Option<PerfGateRow> = sqlx::query_as(
        "SELECT enabled, license_status, consent_required, consent_reference, consent_date
         FROM source_catalog
         WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?;
    let Some((enabled, license_status, consent_required, consent_reference, consent_date)) = row
    else {
        return Ok(SourceGateState::Missing);
    };
    match license_status.as_str() {
        "approved" => {}
        "rejected" => return Ok(SourceGateState::Rejected),
        _ => return Ok(SourceGateState::Pending),
    }
    if !enabled {
        return Ok(SourceGateState::Disabled);
    }
    if consent_required {
        let has_reference = consent_reference
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        if !has_reference || consent_date.is_none() {
            return Ok(SourceGateState::Pending);
        }
    }
    Ok(SourceGateState::Approved)
}

async fn load_scope_countries(conn: &mut PgConnection) -> Result<HashSet<String>> {
    let codes: Vec<String> =
        sqlx::query_scalar("SELECT code::text FROM geo_countries WHERE in_scope")
            .fetch_all(&mut *conn)
            .await?;
    Ok(codes.into_iter().collect())
}

async fn resolve_city(conn: &mut PgConnection, row: &PerfImportRow) -> Result<Option<i64>> {
    if let Some(city_ref) = row.city_ref.as_deref() {
        let by_key: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM network_cities
             WHERE city_key = $1 AND active
             ORDER BY id
             LIMIT 2",
        )
        .bind(city_ref)
        .fetch_all(&mut *conn)
        .await?;
        if by_key.len() == 1 {
            return Ok(Some(by_key[0]));
        }
        let by_ref: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT c.id
             FROM network_city_external_refs r
             JOIN network_cities c ON c.id = r.city_id AND c.active
             WHERE r.external_id = $1
               AND r.ref_type = 'CITY'
               AND r.active
             ORDER BY c.id
             LIMIT 2",
        )
        .bind(city_ref)
        .fetch_all(&mut *conn)
        .await?;
        if by_ref.len() == 1 {
            return Ok(Some(by_ref[0]));
        }
    }
    if let Some(city_name) = row.city_name.as_deref() {
        let by_name: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM network_cities
             WHERE country_code = $1::char(2)
               AND active
               AND normalized_name = rf_unaccent(lower($2))
             ORDER BY id
             LIMIT 2",
        )
        .bind(&row.country_code)
        .bind(city_name)
        .fetch_all(&mut *conn)
        .await?;
        if by_name.len() == 1 {
            return Ok(Some(by_name[0]));
        }
    }
    Ok(None)
}

async fn resolve_operator(
    conn: &mut PgConnection,
    row: &PerfImportRow,
) -> Result<(Option<i64>, Option<String>, String)> {
    let mut operator_name = row.operator_name.clone();
    let mut operator_id = None;
    if let Some(asn) = row.operator_asn {
        let matches: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id, name FROM network_operators
             WHERE asn = $1 AND active
             ORDER BY id
             LIMIT 2",
        )
        .bind(asn)
        .fetch_all(&mut *conn)
        .await?;
        if let [(id, name)] = matches.as_slice() {
            operator_id = Some(*id);
            if operator_name.is_none() {
                let trimmed = name.trim();
                if !trimmed.is_empty()
                    && trimmed.chars().count() <= MAX_OPERATOR_NAME_CHARS
                    && !trimmed.contains('@')
                    && !trimmed.chars().any(char::is_control)
                {
                    operator_name = Some(trimmed.to_string());
                }
            }
        }
    }
    let operator_key = if let Some(asn) = row.operator_asn {
        format!("asn:{asn}")
    } else if let Some(name) = operator_name.as_deref() {
        let normalized: String = sqlx::query_scalar("SELECT rf_unaccent(lower($1))")
            .bind(name)
            .fetch_one(&mut *conn)
            .await?;
        format!("name:{normalized}")
    } else {
        String::new()
    };
    Ok((operator_id, operator_name, operator_key))
}

struct ResolvedPerfRow {
    country_code: String,
    city_id: Option<i64>,
    city_name: Option<String>,
    operator_id: Option<i64>,
    operator_name: Option<String>,
    operator_key: String,
    network_kind: String,
    period_start: NaiveDate,
    period_end: NaiveDate,
    sample_count: i64,
    median_download_mbps: Option<f64>,
    median_upload_mbps: Option<f64>,
    median_latency_ms: Option<f64>,
}

pub async fn import_performance(
    pool: &PgPool,
    options: PerfImportOptions<'_>,
    bytes: &[u8],
) -> Result<ImportSummary> {
    if options.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    let source_supported = PERFORMANCE_SOURCES.contains(&options.source_key);
    let gate = check_perf_source_gate(pool, options.source_key).await?;
    if !options.dry_run {
        if gate != SourceGateState::Approved {
            bail!("source gate blocked: {}", options.source_key);
        }
        if !source_supported {
            bail!("unsupported performance source");
        }
    } else {
        if gate == SourceGateState::Missing {
            bail!("source not found: {}", options.source_key);
        }
        if !source_supported && gate == SourceGateState::Approved {
            bail!("unsupported performance source");
        }
    }

    let (numbered_rows, mut issues) = match options.format {
        PerfImportFormat::Csv => parse_perf_csv_internal(bytes)?,
        PerfImportFormat::Json => parse_perf_json_internal(bytes)?,
    };

    let mut tx = pool.begin().await?;
    let in_scope = load_scope_countries(&mut tx).await?;
    let mut resolved_rows: Vec<ResolvedPerfRow> = Vec::new();
    let mut seen_keys: HashSet<(String, Option<i64>, String, String, NaiveDate, NaiveDate)> =
        HashSet::new();
    let mut skipped = 0_usize;

    for (row_number, row) in numbered_rows {
        if source_supported {
            let allowed = match options.source_key {
                "MLAB_NDT" => row.network_kind == "ALL",
                "OOKLA_OPEN" => matches!(row.network_kind.as_str(), "FIXED" | "MOBILE"),
                _ => true,
            };
            if !allowed {
                issues.push(issue(
                    Some(row_number),
                    "invalid_network_kind_for_source",
                    "network_kind is not allowed for this source",
                ));
                continue;
            }
        }
        if !in_scope.contains(&row.country_code) {
            issues.push(issue(
                Some(row_number),
                "invalid_country_code",
                "country_code is not an in-scope geo_countries code",
            ));
            continue;
        }
        let city_id = resolve_city(&mut tx, &row).await?;
        let (operator_id, operator_name, operator_key) = resolve_operator(&mut tx, &row).await?;
        if operator_key.chars().count() > MAX_OPERATOR_KEY_CHARS {
            issues.push(issue(
                Some(row_number),
                "operator_key_too_long",
                "operator_key must be at most 200 characters",
            ));
            continue;
        }
        let key = (
            row.country_code.clone(),
            city_id,
            operator_key.clone(),
            row.network_kind.clone(),
            row.period_start,
            row.period_end,
        );
        if !seen_keys.insert(key) {
            skipped += 1;
            continue;
        }
        resolved_rows.push(ResolvedPerfRow {
            country_code: row.country_code,
            city_id,
            city_name: row.city_name,
            operator_id,
            operator_name,
            operator_key,
            network_kind: row.network_kind,
            period_start: row.period_start,
            period_end: row.period_end,
            sample_count: row.sample_count,
            median_download_mbps: row.median_download_mbps,
            median_upload_mbps: row.median_upload_mbps,
            median_latency_ms: row.median_latency_ms,
        });
    }

    let accepted = resolved_rows.len();
    let rejected = issues.len();
    if accepted == 0 {
        let _ = tx.rollback().await;
        let details = if issues.is_empty() {
            "no rows".to_string()
        } else {
            issues
                .iter()
                .map(|issue| format!("{}: {}", issue.code, issue.message))
                .collect::<Vec<_>>()
                .join("; ")
        };
        bail!("performance import has no accepted rows: {details}");
    }
    let mut summary = ImportSummary {
        accepted,
        rejected,
        skipped,
        ..Default::default()
    };
    summary.errors = issues;

    if options.dry_run {
        let _ = tx.rollback().await;
        return Ok(summary);
    }

    let run_started_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT GREATEST(
             now(),
             COALESCE(
                 (SELECT max(fetched_at) FROM network_performance_samples
                  WHERE source_key = $1),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(options.source_key)
    .fetch_one(&mut *tx)
    .await?;

    for row in &resolved_rows {
        sqlx::query(
            "INSERT INTO network_performance_samples
                 (source_key, country_code, city_id, city_name, operator_id,
                  operator_key, operator_name, network_kind, period_start,
                  period_end, sample_count, median_download_mbps,
                  median_upload_mbps, median_latency_ms, fetched_at, active)
             VALUES ($1, $2::char(2), $3, $4, $5, $6, $7, $8, $9, $10,
                     $11, $12, $13, $14, $15, true)
             ON CONFLICT (source_key, country_code, city_id, operator_key,
                          network_kind, period_start, period_end)
             DO UPDATE SET
                 city_name = EXCLUDED.city_name,
                 operator_id = EXCLUDED.operator_id,
                 operator_name = EXCLUDED.operator_name,
                 sample_count = EXCLUDED.sample_count,
                 median_download_mbps = EXCLUDED.median_download_mbps,
                 median_upload_mbps = EXCLUDED.median_upload_mbps,
                 median_latency_ms = EXCLUDED.median_latency_ms,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(options.source_key)
        .bind(&row.country_code)
        .bind(row.city_id)
        .bind(row.city_name.as_deref())
        .bind(row.operator_id)
        .bind(&row.operator_key)
        .bind(row.operator_name.as_deref())
        .bind(&row.network_kind)
        .bind(row.period_start)
        .bind(row.period_end)
        .bind(row.sample_count)
        .bind(row.median_download_mbps)
        .bind(row.median_upload_mbps)
        .bind(row.median_latency_ms)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }
    let deactivated = sqlx::query(
        "UPDATE network_performance_samples
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(options.source_key)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?
    .rows_affected() as usize;

    let record_counts = json!({
        "accepted": summary.accepted,
        "rejected": summary.rejected,
        "skipped": summary.skipped,
    });
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'PERFORMANCE', $2, $3, $4, $5, 'SUCCEEDED', $6, $6)",
    )
    .bind(options.source_key)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(sha256_hex(bytes))
    .bind(record_counts)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    summary.deactivated = deactivated;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimum_sample_count_and_rejects_99() {
        let header = CSV_COLUMNS.join(",");
        let ok = format!(
            "{header}\nPL,,,,Synthetic Operator,ALL,2026-01-01,2026-01-31,100,10.0,,30.0\n"
        );
        let (rows, issues) = parse_perf_csv(ok.as_bytes()).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(issues.is_empty(), "{issues:?}");

        let below =
            format!("{header}\nPL,,,,Synthetic Operator,ALL,2026-01-01,2026-01-31,99,10.0,,30.0\n");
        let (rows, issues) = parse_perf_csv(below.as_bytes()).unwrap();
        assert!(rows.is_empty());
        assert_eq!(issues[0].code, "sample_count_below_min");
    }

    #[test]
    fn json_ignores_unknown_fields_and_reports_bad_rows() {
        let body = json!({"rows": [
            {"country_code":"PL","operator_name":"Synthetic","network_kind":"ALL",
             "period_start":"2026-01-01","period_end":"2026-01-31","sample_count":100,
             "median_download_mbps":10.0,"raw":"IGNORED_RAW","email":"ignored@example.invalid"},
            {"country_code":"ZZ","operator_name":"Synthetic","network_kind":"ALL",
             "period_start":"2026-01-01","period_end":"2026-01-31","sample_count":100,
             "median_download_mbps":10.0}
        ]});
        let (rows, issues) = parse_perf_json(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, "invalid_country_code");
    }
}
