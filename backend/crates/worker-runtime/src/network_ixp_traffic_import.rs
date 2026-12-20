//! Offline import for IXP traffic statistics and the PCH IXP Directory.
//!
//! Traffic rows (`ixp_external_id`, optional `ixp_name`, `metric`,
//! `period_start`, `period_end`, `value`, `sample_kind`, optional `unit`) are
//! imported from local CSV/JSON exports only. `PCH_IXP_DIRECTORY` traffic
//! requires verified `unit=Gbps` and `sample_kind=PUBLIC_STATS`; raw
//! `traf/avg/trgh` "bytes" fields are rejected rather than converted without
//! verification. `IXP_TRAFFIC_OPTIONAL` and temporary test sources require
//! approved+enabled catalog state plus recorded written consent evidence.
//!
//! The PCH directory mode (`directory-csv`/`directory-json`) parses only the
//! safe fields `id,ctry,cit,name,stat,date,prts,lat,lon,updt`; extra URL,
//! rank, contact, and raw fields are ignored and never stored. Public
//! coordinates are kept only when both latitude/longitude are in valid ranges,
//! otherwise `location` stays NULL with `CITY`/`UNKNOWN` precision. No HTTP is
//! performed; writes are transactional and audited in `network_import_runs`.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

use crate::network_refs::{ImportIssue, ImportSummary};
pub use crate::network_sources::SourceGateState;
use crate::network_sources::check_source_gate_state;

pub const SOURCE_IXP_OPTIONAL: &str = "IXP_TRAFFIC_OPTIONAL";
pub const SOURCE_PCH: &str = "PCH_IXP_DIRECTORY";
pub const TRAFFIC_METRICS: [&str; 3] =
    ["TRAFFIC_GBPS_AVG", "TRAFFIC_GBPS_PEAK", "TRAFFIC_GBPS_95TH"];
pub const SAMPLE_KINDS: [&str; 2] = ["PUBLIC_STATS", "CUSTOMER_SCOPED"];
pub const PCH_DIRECTORY_SAFE_COLUMNS: [&str; 10] = [
    "id", "ctry", "cit", "name", "stat", "date", "prts", "lat", "lon", "updt",
];

const TRAFFIC_REQUIRED_COLUMNS: [&str; 6] = [
    "ixp_external_id",
    "metric",
    "period_start",
    "period_end",
    "value",
    "sample_kind",
];
const TRAFFIC_COLUMNS: [&str; 8] = [
    "ixp_external_id",
    "ixp_name",
    "metric",
    "period_start",
    "period_end",
    "value",
    "sample_kind",
    "unit",
];
const PCH_DIRECTORY_REQUIRED_COLUMNS: [&str; 3] = ["id", "name", "ctry"];
const FORBIDDEN_TRAFFIC_FIELDS: [&str; 11] = [
    "raw",
    "ip",
    "ip_address",
    "email",
    "phone",
    "contact",
    "contact_email",
    "contact_phone",
    "traf",
    "avg",
    "trgh",
];
const MAX_VALUE: f64 = 999_999_999_999_999.999;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum IxpTrafficImportFormat {
    #[value(name = "csv")]
    Csv,
    #[value(name = "json")]
    Json,
    #[value(name = "directory-csv")]
    DirectoryCsv,
    #[value(name = "directory-json")]
    DirectoryJson,
}

impl IxpTrafficImportFormat {
    pub fn is_directory(self) -> bool {
        matches!(self, Self::DirectoryCsv | Self::DirectoryJson)
    }

    pub fn is_json(self) -> bool {
        matches!(self, Self::Json | Self::DirectoryJson)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct IxpTrafficRow {
    pub ixp_external_id: String,
    pub ixp_name: Option<String>,
    pub metric: String,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub value: f64,
    pub sample_kind: String,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PchDirectoryRow {
    pub external_id: String,
    pub country_code: String,
    pub city_name: Option<String>,
    pub name: String,
    pub status: String,
    pub net_count: Option<i32>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct IxpTrafficImportOptions<'a> {
    pub source_key: &'a str,
    pub format: IxpTrafficImportFormat,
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

fn is_forbidden_traffic_field(name: &str) -> bool {
    let lower = normalized_field(name);
    FORBIDDEN_TRAFFIC_FIELDS.contains(&lower.as_str())
        || lower.starts_with("probe_")
        || lower.starts_with("raw_")
        || lower.contains("email")
        || lower.contains("phone")
        || lower.contains("contact")
        || lower.contains("client")
}

fn valid_code(raw: &str, max_chars: usize) -> bool {
    !raw.is_empty()
        && raw.chars().count() <= max_chars
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'.' | b'_' | b'-'))
}

fn sanitize_text(raw: &str, max_chars: usize) -> RowResult<String> {
    let cleaned: String = raw
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return Err(("invalid_text", "text field must not be empty"));
    }
    if collapsed.contains('@') {
        return Err((
            "invalid_text",
            "text field must not contain contact markers",
        ));
    }
    Ok(collapsed.chars().take(max_chars).collect())
}

fn parse_date(raw: &str) -> RowResult<NaiveDate> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(("invalid_date", "dates must use YYYY-MM-DD"));
    }
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| ("invalid_date", "dates must use YYYY-MM-DD"))?;
    if !(2000..=2100).contains(&date.year()) {
        return Err(("invalid_date", "date years must be between 2000 and 2100"));
    }
    Ok(date)
}

fn parse_value(raw: &str) -> RowResult<f64> {
    let value: f64 = raw.trim().parse().map_err(|_| {
        (
            "invalid_value",
            "value must be a finite non-negative number",
        )
    })?;
    if !value.is_finite() || value < 0.0 || value > MAX_VALUE {
        return Err((
            "invalid_value",
            "value must be a finite non-negative number",
        ));
    }
    Ok(value)
}

fn parse_unit(raw: Option<String>) -> RowResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed == "Gbps" {
        return Ok(Some("Gbps".to_string()));
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "bytes" | "byte" | "b" | "raw" | "traf" | "trgh" | "avg"
    ) {
        return Err((
            "unverified_unit",
            "invalid_unit: unverified_unit — PCH traffic requires verified unit=Gbps",
        ));
    }
    Err(("invalid_unit", "invalid_unit: unit must be Gbps"))
}

#[allow(clippy::too_many_arguments)]
fn build_traffic_row(
    ixp_external_id_raw: &str,
    ixp_name_raw: Option<&str>,
    metric_raw: &str,
    period_start_raw: &str,
    period_end_raw: &str,
    value_raw: &str,
    sample_kind_raw: &str,
    unit_raw: Option<String>,
) -> RowResult<IxpTrafficRow> {
    let ixp_external_id = ixp_external_id_raw.trim();
    if !valid_code(ixp_external_id, 200) {
        return Err((
            "invalid_ixp_external_id",
            "ixp_external_id must be a non-empty safe identifier",
        ));
    }
    let ixp_name = match ixp_name_raw {
        Some(raw) if !raw.trim().is_empty() => Some(sanitize_text(raw, 300).map_err(|_| {
            (
                "invalid_ixp_name",
                "ixp_name must be <=300 chars without @ or control characters",
            )
        })?),
        _ => None,
    };
    let metric = metric_raw.trim().to_ascii_uppercase();
    if !TRAFFIC_METRICS.contains(&metric.as_str()) {
        return Err((
            "invalid_metric",
            "metric must be TRAFFIC_GBPS_AVG, TRAFFIC_GBPS_PEAK, or TRAFFIC_GBPS_95TH",
        ));
    }
    let period_start = parse_date(period_start_raw)?;
    let period_end = parse_date(period_end_raw)?;
    if period_end < period_start {
        return Err((
            "invalid_period",
            "period_end must be on or after period_start",
        ));
    }
    let value = parse_value(value_raw)?;
    let sample_kind = sample_kind_raw.trim().to_ascii_uppercase();
    if !SAMPLE_KINDS.contains(&sample_kind.as_str()) {
        return Err((
            "invalid_sample_kind",
            "sample_kind must be PUBLIC_STATS or CUSTOMER_SCOPED",
        ));
    }
    let unit = parse_unit(unit_raw)?;
    Ok(IxpTrafficRow {
        ixp_external_id: ixp_external_id.to_string(),
        ixp_name,
        metric,
        period_start,
        period_end,
        value,
        sample_kind,
        unit,
    })
}

pub fn parse_ixp_traffic_csv(bytes: &[u8]) -> Result<(Vec<IxpTrafficRow>, Vec<ImportIssue>)> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(false)
        .from_reader(bytes);
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("invalid IXP traffic CSV header"),
        None => bail!("empty IXP traffic CSV input"),
    };
    let mut columns: HashMap<String, usize> = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = normalized_field(field);
        if name.is_empty() {
            bail!("unexpected_column: empty");
        }
        if is_forbidden_traffic_field(&name) {
            bail!("forbidden_field: {name}");
        }
        if !TRAFFIC_COLUMNS.contains(&name.as_str()) {
            bail!("unexpected_column: {name}");
        }
        if columns.insert(name.clone(), index).is_some() {
            bail!("duplicate_column: {name}");
        }
    }
    for required in TRAFFIC_REQUIRED_COLUMNS {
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
        if record.len() != header.len() {
            issues.push(issue(
                Some(row_number),
                "invalid_csv_row",
                "CSV row must contain exactly the header columns",
            ));
            continue;
        }
        let field_opt = |name: &str| {
            columns
                .get(name)
                .and_then(|index| record.get(*index))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let field = |name: &str| field_opt(name).unwrap_or_default();
        match build_traffic_row(
            &field("ixp_external_id"),
            field_opt("ixp_name").as_deref(),
            &field("metric"),
            &field("period_start"),
            &field("period_end"),
            &field("value"),
            &field("sample_kind"),
            field_opt("unit"),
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

pub fn parse_ixp_traffic_json(bytes: &[u8]) -> Result<(Vec<IxpTrafficRow>, Vec<ImportIssue>)> {
    let root: Value = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!("IXP traffic JSON input is not valid JSON"))?;
    if let Value::Object(object) = &root {
        for key in object.keys() {
            if is_forbidden_traffic_field(key) {
                bail!("forbidden_field: {}", normalized_field(key));
            }
        }
    }
    let rows_value = match &root {
        Value::Array(rows) => rows,
        Value::Object(object) => object
            .get("rows")
            .or_else(|| object.get("samples"))
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("IXP traffic JSON object must contain a rows array"))?,
        _ => bail!("IXP traffic JSON must be an array or an object with rows"),
    };
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in rows_value.iter().enumerate() {
        let row_number = index + 2;
        let Some(object) = value.as_object() else {
            issues.push(issue(
                Some(row_number),
                "invalid_row",
                "IXP traffic row must be a JSON object",
            ));
            continue;
        };
        for key in object.keys() {
            let name = normalized_field(key);
            if is_forbidden_traffic_field(&name) {
                bail!("forbidden_field: {name}");
            }
            if !TRAFFIC_COLUMNS.contains(&name.as_str()) {
                bail!("unexpected_field: {name}");
            }
        }
        let get = |name: &str| object.get(name).and_then(json_scalar_to_string);
        let required = |name: &str| -> std::result::Result<String, ImportIssue> {
            get(name).ok_or_else(|| {
                issue(
                    Some(row_number),
                    "invalid_row",
                    "IXP traffic row is missing a required contract field",
                )
            })
        };
        let ixp_external_id = match required("ixp_external_id") {
            Ok(value) => value,
            Err(issue) => {
                issues.push(issue);
                continue;
            }
        };
        let metric = match required("metric") {
            Ok(value) => value,
            Err(issue) => {
                issues.push(issue);
                continue;
            }
        };
        let period_start = match required("period_start") {
            Ok(value) => value,
            Err(issue) => {
                issues.push(issue);
                continue;
            }
        };
        let period_end = match required("period_end") {
            Ok(value) => value,
            Err(issue) => {
                issues.push(issue);
                continue;
            }
        };
        let value_raw = match required("value") {
            Ok(value) => value,
            Err(issue) => {
                issues.push(issue);
                continue;
            }
        };
        let sample_kind = match required("sample_kind") {
            Ok(value) => value,
            Err(issue) => {
                issues.push(issue);
                continue;
            }
        };
        let ixp_name = get("ixp_name");
        let unit = get("unit");
        match build_traffic_row(
            &ixp_external_id,
            ixp_name.as_deref(),
            &metric,
            &period_start,
            &period_end,
            &value_raw,
            &sample_kind,
            unit,
        ) {
            Ok(row) => rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((rows, issues))
}

/// Additional source-specific traffic validation: PCH requires verified
/// `unit=Gbps` and `sample_kind=PUBLIC_STATS` (raw bytes are never mapped);
/// other sources require Gbps when a unit is present.
pub fn validate_ixp_traffic_for_source(
    source_key: &str,
    rows: &[IxpTrafficRow],
) -> Vec<ImportIssue> {
    let mut issues = Vec::new();
    let source = source_key.trim().to_ascii_uppercase();
    for (index, row) in rows.iter().enumerate() {
        let row_number = Some(index + 2);
        if source == SOURCE_PCH {
            if row.unit.as_deref() != Some("Gbps") {
                issues.push(issue(
                    row_number,
                    "unverified_unit",
                    "invalid_unit: unverified_unit — PCH traffic requires verified unit=Gbps",
                ));
                continue;
            }
            if row.sample_kind != "PUBLIC_STATS" {
                issues.push(issue(
                    row_number,
                    "invalid_sample_kind",
                    "PCH traffic requires sample_kind=PUBLIC_STATS",
                ));
                continue;
            }
        } else if row.unit.as_deref().is_some_and(|unit| unit != "Gbps") {
            issues.push(issue(
                row_number,
                "invalid_unit",
                "invalid_unit: unit must be Gbps",
            ));
        }
    }
    issues
}

fn map_status(raw: Option<&str>) -> String {
    let value = raw.unwrap_or_default().trim().to_ascii_uppercase();
    match value.as_str() {
        "ACTIVE" => "ACTIVE",
        "PLANNED" | "UNDER_CONSTRUCTION" => "PLANNED",
        "DECOMMISSIONED" | "CLOSED" | "INACTIVE" => "DECOMMISSIONED",
        _ => "UNKNOWN",
    }
    .to_string()
}

fn parse_optional_f64(raw: Option<&str>) -> Option<f64> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    raw.parse::<f64>().ok().filter(|value| value.is_finite())
}

#[allow(clippy::too_many_arguments)]
fn build_pch_directory_row(
    id_raw: &str,
    ctry_raw: &str,
    cit_raw: Option<&str>,
    name_raw: &str,
    stat_raw: Option<&str>,
    prts_raw: Option<&str>,
    lat_raw: Option<&str>,
    lon_raw: Option<&str>,
) -> RowResult<PchDirectoryRow> {
    let external_id = id_raw.trim();
    if !valid_code(external_id, 200) {
        return Err(("invalid_id", "id must be a non-empty safe identifier"));
    }
    let country_code = ctry_raw.trim().to_ascii_uppercase();
    if country_code.len() != 2 || !country_code.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err((
            "invalid_country_code",
            "ctry must be a two-letter country code",
        ));
    }
    let name = sanitize_text(name_raw, 300).map_err(|_| {
        (
            "invalid_name",
            "name must be <=300 chars without @ or control characters",
        )
    })?;
    let city_name = match cit_raw {
        Some(raw) if !raw.trim().is_empty() => Some(sanitize_text(raw, 200).map_err(|_| {
            (
                "invalid_city_name",
                "cit must be <=200 chars without @ or control characters",
            )
        })?),
        _ => None,
    };
    let status = map_status(stat_raw);
    let net_count = match prts_raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => {
            let parsed: i64 = raw
                .parse()
                .map_err(|_| ("invalid_net_count", "prts must be a non-negative integer"))?;
            if !(0..=i64::from(i32::MAX)).contains(&parsed) {
                return Err(("invalid_net_count", "prts must be a non-negative integer"));
            }
            Some(parsed as i32)
        }
        None => None,
    };
    let latitude = parse_optional_f64(lat_raw);
    let longitude = parse_optional_f64(lon_raw);
    let (latitude, longitude) = match (latitude, longitude) {
        (Some(lat), Some(lon))
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) =>
        {
            (Some(lat), Some(lon))
        }
        _ => (None, None),
    };
    Ok(PchDirectoryRow {
        external_id: external_id.to_string(),
        country_code,
        city_name,
        name,
        status,
        net_count,
        latitude,
        longitude,
    })
}

pub fn parse_pch_directory_csv(bytes: &[u8]) -> Result<(Vec<PchDirectoryRow>, Vec<ImportIssue>)> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(false)
        .from_reader(bytes);
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("invalid PCH directory CSV header"),
        None => bail!("empty PCH directory CSV input"),
    };
    let mut columns: HashMap<String, usize> = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = normalized_field(field);
        if !PCH_DIRECTORY_SAFE_COLUMNS.contains(&name.as_str()) {
            // URL/rank/contact/raw and other unknown columns are ignored and
            // never parsed or stored.
            continue;
        }
        if columns.insert(name.clone(), index).is_some() {
            bail!("duplicate_column: {name}");
        }
    }
    for required in PCH_DIRECTORY_REQUIRED_COLUMNS {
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
        if record.len() != header.len() {
            issues.push(issue(
                Some(row_number),
                "invalid_csv_row",
                "CSV row must contain exactly the header columns",
            ));
            continue;
        }
        let field =
            |name: &str| -> Option<&str> { columns.get(name).and_then(|index| record.get(*index)) };
        let required = |name: &str| -> &str { field(name).unwrap_or_default() };
        match build_pch_directory_row(
            required("id"),
            required("ctry"),
            field("cit"),
            required("name"),
            field("stat"),
            field("prts"),
            field("lat"),
            field("lon"),
        ) {
            Ok(row) => rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((rows, issues))
}

pub fn parse_pch_directory_json(bytes: &[u8]) -> Result<(Vec<PchDirectoryRow>, Vec<ImportIssue>)> {
    let root: Value = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!("PCH directory JSON input is not valid JSON"))?;
    let rows_value = match &root {
        Value::Array(rows) => rows,
        Value::Object(object) => object
            .get("rows")
            .or_else(|| object.get("ixps"))
            .or_else(|| object.get("data"))
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("PCH directory JSON object must contain a rows array"))?,
        _ => bail!("PCH directory JSON must be an array or an object with rows"),
    };
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in rows_value.iter().enumerate() {
        let row_number = index + 2;
        let Some(object) = value.as_object() else {
            issues.push(issue(
                Some(row_number),
                "invalid_row",
                "PCH directory row must be a JSON object",
            ));
            continue;
        };
        let get = |name: &str| object.get(name).and_then(json_scalar_to_string);
        let id = get("id").unwrap_or_default();
        let ctry = get("ctry").unwrap_or_default();
        let name = get("name").unwrap_or_default();
        let cit = get("cit");
        let stat = get("stat");
        let prts = get("prts");
        let lat = get("lat");
        let lon = get("lon");
        match build_pch_directory_row(
            &id,
            &ctry,
            cit.as_deref(),
            &name,
            stat.as_deref(),
            prts.as_deref(),
            lat.as_deref(),
            lon.as_deref(),
        ) {
            Ok(row) => rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((rows, issues))
}

pub async fn check_ixp_source_gate(pool: &PgPool, source_key: &str) -> Result<SourceGateState> {
    check_source_gate_state(pool, source_key.trim()).await
}

async fn has_consent_evidence(pool: &PgPool, source_key: &str) -> Result<bool> {
    let ok: Option<bool> = sqlx::query_scalar(
        "SELECT consent_reference IS NOT NULL AND btrim(consent_reference) <> ''
                AND consent_date IS NOT NULL
         FROM source_catalog WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?;
    Ok(ok.unwrap_or(false))
}

fn source_is_supported(source_key: &str) -> bool {
    source_key == SOURCE_IXP_OPTIONAL || source_key == SOURCE_PCH || source_key.starts_with("TEST_")
}

fn validation_error(prefix: &str, issues: &[ImportIssue]) -> anyhow::Error {
    let details = issues
        .iter()
        .map(|issue| format!("{}: {}", issue.code, issue.message))
        .collect::<Vec<_>>()
        .join("; ");
    anyhow!("{prefix}: {details}")
}

async fn resolve_ixp_id(
    conn: &mut PgConnection,
    external_id: &str,
    ixp_name: Option<&str>,
) -> Result<Option<i64>> {
    let matches: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM network_ixps
         WHERE external_id = $1 AND active
         ORDER BY id LIMIT 2",
    )
    .bind(external_id)
    .fetch_all(&mut *conn)
    .await?;
    if matches.len() == 1 {
        return Ok(Some(matches[0]));
    }
    if matches.len() > 1 {
        return Ok(None);
    }
    let Some(name) = ixp_name else {
        return Ok(None);
    };
    let matches: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM network_ixps
         WHERE active AND rf_unaccent(lower(name)) = rf_unaccent(lower($1))
         ORDER BY id LIMIT 2",
    )
    .bind(name)
    .fetch_all(&mut *conn)
    .await?;
    Ok(match matches.as_slice() {
        [id] => Some(*id),
        _ => None,
    })
}

async fn resolve_city_id(
    conn: &mut PgConnection,
    country_code: &str,
    city_name: &str,
) -> Result<Option<i64>> {
    let matches: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM network_cities
         WHERE country_code = $1::char(2) AND active
           AND normalized_name = rf_unaccent(lower($2))
         ORDER BY id LIMIT 2",
    )
    .bind(country_code)
    .bind(city_name)
    .fetch_all(&mut *conn)
    .await?;
    Ok(match matches.as_slice() {
        [id] => Some(*id),
        _ => None,
    })
}

struct PreparedTrafficSample {
    ixp_id: Option<i64>,
    ixp_external_id: String,
    metric: String,
    period_start: NaiveDate,
    period_end: NaiveDate,
    value: f64,
    sample_kind: String,
}

async fn write_traffic_import(
    pool: &PgPool,
    source_key: &str,
    options: IxpTrafficImportOptions<'_>,
    bytes: &[u8],
    rows: &[IxpTrafficRow],
) -> Result<ImportSummary> {
    let mut tx = pool.begin().await?;
    let mut prepared: Vec<PreparedTrafficSample> = Vec::new();
    let mut seen: HashSet<(Option<i64>, String, String, NaiveDate, NaiveDate)> = HashSet::new();
    let mut skipped = 0_usize;
    for row in rows {
        let ixp_id = resolve_ixp_id(&mut tx, &row.ixp_external_id, row.ixp_name.as_deref()).await?;
        let key = (
            ixp_id,
            row.ixp_external_id.clone(),
            row.metric.clone(),
            row.period_start,
            row.period_end,
        );
        if !seen.insert(key) {
            skipped += 1;
            continue;
        }
        prepared.push(PreparedTrafficSample {
            ixp_id,
            ixp_external_id: row.ixp_external_id.clone(),
            metric: row.metric.clone(),
            period_start: row.period_start,
            period_end: row.period_end,
            value: row.value,
            sample_kind: row.sample_kind.clone(),
        });
    }
    if prepared.is_empty() {
        let _ = tx.rollback().await;
        bail!("IXP traffic import has no accepted rows");
    }
    let mut summary = ImportSummary {
        accepted: prepared.len(),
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
                 (SELECT max(fetched_at) FROM network_ixp_traffic_samples
                  WHERE source_key = $1),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(source_key)
    .fetch_one(&mut *tx)
    .await?;
    for row in &prepared {
        sqlx::query(
            "INSERT INTO network_ixp_traffic_samples
                 (source_key, ixp_id, ixp_external_id, metric, period_start,
                  period_end, value, sample_kind, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true)
             ON CONFLICT (source_key, ixp_id, ixp_external_id, metric,
                          period_start, period_end)
             DO UPDATE SET
                 value = EXCLUDED.value,
                 sample_kind = EXCLUDED.sample_kind,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(source_key)
        .bind(row.ixp_id)
        .bind(&row.ixp_external_id)
        .bind(&row.metric)
        .bind(row.period_start)
        .bind(row.period_end)
        .bind(row.value)
        .bind(&row.sample_kind)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }
    let deactivated = sqlx::query(
        "UPDATE network_ixp_traffic_samples
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(source_key)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?
    .rows_affected() as usize;
    let counts = serde_json::json!({
        "accepted": summary.accepted,
        "rejected": summary.rejected,
        "skipped": summary.skipped,
    });
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'METRICS', $2, $3, $4, $5, 'SUCCEEDED', $6,
                 GREATEST(clock_timestamp(), $6))",
    )
    .bind(source_key)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(sha256_hex(bytes))
    .bind(counts)
    .bind(audit_started_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    summary.deactivated = deactivated;
    Ok(summary)
}

struct PreparedDirectoryRow {
    external_id: String,
    country_code: String,
    city_id: Option<i64>,
    city_name: Option<String>,
    name: String,
    status: String,
    net_count: Option<i32>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    location_precision: &'static str,
}

async fn write_pch_directory_import(
    pool: &PgPool,
    options: IxpTrafficImportOptions<'_>,
    bytes: &[u8],
    rows: &[PchDirectoryRow],
) -> Result<ImportSummary> {
    let mut tx = pool.begin().await?;
    let in_scope: HashSet<String> =
        sqlx::query_scalar("SELECT code::text FROM geo_countries WHERE in_scope")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();
    let mut prepared: Vec<PreparedDirectoryRow> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut skipped = 0_usize;
    for row in rows {
        if !seen.insert(row.external_id.clone()) {
            skipped += 1;
            continue;
        }
        if !in_scope.contains(&row.country_code) {
            skipped += 1;
            continue;
        }
        let city_id = match row.city_name.as_deref() {
            Some(city_name) => resolve_city_id(&mut tx, &row.country_code, city_name).await?,
            None => None,
        };
        let (latitude, longitude, precision) = match (row.latitude, row.longitude) {
            (Some(lat), Some(lon)) => (Some(lat), Some(lon), "EXACT_PUBLIC"),
            _ if row.city_name.is_some() => (None, None, "CITY"),
            _ => (None, None, "UNKNOWN"),
        };
        prepared.push(PreparedDirectoryRow {
            external_id: row.external_id.clone(),
            country_code: row.country_code.clone(),
            city_id,
            city_name: row.city_name.clone(),
            name: row.name.clone(),
            status: row.status.clone(),
            net_count: row.net_count,
            latitude,
            longitude,
            location_precision: precision,
        });
    }
    if prepared.is_empty() {
        let _ = tx.rollback().await;
        bail!("PCH directory import has no in-scope rows");
    }
    let mut summary = ImportSummary {
        accepted: prepared.len(),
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
                 (SELECT max(fetched_at) FROM network_ixps
                  WHERE source_key = $1),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(SOURCE_PCH)
    .fetch_one(&mut *tx)
    .await?;
    for row in &prepared {
        sqlx::query(
            "INSERT INTO network_ixps
                 (source_key, external_id, name, city_id, city_name, country_code,
                  location, location_precision, status, net_count, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6::char(2),
                     CASE
                         WHEN $7::float8 IS NOT NULL AND $8::float8 IS NOT NULL
                         THEN ST_SetSRID(ST_MakePoint($8, $7), 4326)::geography
                         ELSE NULL
                     END,
                     $9, $10, $11, $12, true)
             ON CONFLICT (source_key, external_id) DO UPDATE SET
                 name = EXCLUDED.name,
                 city_id = EXCLUDED.city_id,
                 city_name = EXCLUDED.city_name,
                 country_code = EXCLUDED.country_code,
                 location = EXCLUDED.location,
                 location_precision = EXCLUDED.location_precision,
                 status = EXCLUDED.status,
                 net_count = EXCLUDED.net_count,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(SOURCE_PCH)
        .bind(&row.external_id)
        .bind(&row.name)
        .bind(row.city_id)
        .bind(row.city_name.as_deref())
        .bind(&row.country_code)
        .bind(row.latitude)
        .bind(row.longitude)
        .bind(row.location_precision)
        .bind(&row.status)
        .bind(row.net_count)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }
    let deactivated = sqlx::query(
        "UPDATE network_ixps
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(SOURCE_PCH)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?
    .rows_affected() as usize;
    let counts = serde_json::json!({
        "accepted": summary.accepted,
        "rejected": summary.rejected,
        "skipped": summary.skipped,
    });
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'FACILITIES', $2, $3, $4, $5, 'SUCCEEDED', $6,
                 GREATEST(clock_timestamp(), $6))",
    )
    .bind(SOURCE_PCH)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(sha256_hex(bytes))
    .bind(counts)
    .bind(audit_started_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    summary.deactivated = deactivated;
    Ok(summary)
}

pub async fn import_ixp_traffic(
    pool: &PgPool,
    options: IxpTrafficImportOptions<'_>,
    bytes: &[u8],
) -> Result<ImportSummary> {
    if options.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    let source = options.source_key.trim().to_ascii_uppercase();
    if !source_is_supported(&source) {
        bail!("unsupported traffic source");
    }
    let directory = options.format.is_directory();
    if directory && source != SOURCE_PCH {
        bail!("directory mode requires PCH_IXP_DIRECTORY");
    }
    let gate = check_ixp_source_gate(pool, &source).await?;
    if gate == SourceGateState::Missing {
        bail!("source not found: {source}");
    }
    if !options.dry_run {
        if source == SOURCE_PCH {
            if gate != SourceGateState::Approved {
                bail!("source gate blocked: {SOURCE_PCH}");
            }
        } else {
            let consent = has_consent_evidence(pool, &source).await?;
            if gate != SourceGateState::Approved || !consent {
                bail!("source gate blocked: {source}");
            }
        }
    }

    if directory {
        let (rows, issues) = match options.format {
            IxpTrafficImportFormat::DirectoryCsv => parse_pch_directory_csv(bytes)?,
            IxpTrafficImportFormat::DirectoryJson => parse_pch_directory_json(bytes)?,
            IxpTrafficImportFormat::Csv | IxpTrafficImportFormat::Json => {
                unreachable!("directory flag matched only directory formats")
            }
        };
        if !issues.is_empty() {
            bail!(
                "{}",
                validation_error("PCH directory validation failed", &issues)
            );
        }
        if rows.is_empty() {
            bail!("PCH directory import has no rows");
        }
        return write_pch_directory_import(pool, options, bytes, &rows).await;
    }

    let (rows, issues) = match options.format {
        IxpTrafficImportFormat::Csv => parse_ixp_traffic_csv(bytes)?,
        IxpTrafficImportFormat::Json => parse_ixp_traffic_json(bytes)?,
        IxpTrafficImportFormat::DirectoryCsv | IxpTrafficImportFormat::DirectoryJson => {
            unreachable!("directory formats handled above")
        }
    };
    if !issues.is_empty() {
        bail!(
            "{}",
            validation_error("IXP traffic validation failed", &issues)
        );
    }
    let source_issues = validate_ixp_traffic_for_source(&source, &rows);
    if !source_issues.is_empty() {
        bail!(
            "{}",
            validation_error("IXP traffic validation failed", &source_issues)
        );
    }
    if rows.is_empty() {
        bail!("IXP traffic import has no rows");
    }
    write_traffic_import(pool, &source, options, bytes, &rows).await
}
