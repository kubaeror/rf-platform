//! Offline import of ASN, prefix, peering edge, and BGP observation routing data.
//!
//! The CLI runs offline against local RouteViews-style CSV or JSON exports: no
//! HTTP is performed. Source provenance is gated through `source_catalog`, and
//! a dry run parses, validates, and reports without writing anything. Only
//! allowlisted fields are parsed: collector identifiers and peer ASNs, never
//! peer IP addresses, next hops, raw MRT/records, or contacts.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Mutex, OnceLock};

use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

use crate::network_refs::{ImportIssue, ImportSummary, SourceGate, check_source_gate};

pub const MIN_EDGE_COLLECTORS: i32 = 1;

const MIN_ASN: i64 = 1;
const MAX_ASN: i64 = 4_294_967_295;
const MAX_AS_PATH_LEN: usize = 64;
const MAX_COLLECTOR_LEN: usize = 32;

const OBS_CSV_COLUMNS: &[&str] = &[
    "collector",
    "peer_asn",
    "prefix",
    "origin_asn",
    "as_path",
    "observed_at",
];
const EDGE_CSV_COLUMNS: &[&str] = &[
    "from_asn",
    "to_asn",
    "relationship",
    "collectors_count",
    "observed_at",
];
const FORBIDDEN_CSV_COLUMNS: &[&str] = &["peer_ip", "next_hop", "raw"];
const RELATIONSHIPS: &[&str] = &["UPSTREAM", "DOWNSTREAM", "PEER", "UNKNOWN"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum RoutingImportFormat {
    #[value(name = "csv")]
    Csv,
    #[value(name = "json")]
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoutingAsnRow {
    pub asn: i64,
    pub name: String,
    pub country_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoutingObservationRow {
    pub collector: String,
    pub peer_asn: i64,
    pub prefix: String,
    pub origin_asn: Option<i64>,
    pub as_path: Vec<i64>,
    pub observed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoutingEdgeRow {
    pub from_asn: i64,
    pub to_asn: i64,
    pub relationship: String,
    pub collectors_count: i32,
    pub observed_at: NaiveDate,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RoutingImportBatch {
    pub asns: Vec<RoutingAsnRow>,
    pub observations: Vec<RoutingObservationRow>,
    pub edges: Vec<RoutingEdgeRow>,
}

#[derive(Debug, Clone, Copy)]
pub struct RoutingImportOptions<'a> {
    pub source_key: &'a str,
    pub format: RoutingImportFormat,
    pub dataset_name: &'a str,
    pub dataset_version: Option<&'a str>,
    pub dry_run: bool,
}

type RowResult<T> = std::result::Result<T, (&'static str, &'static str)>;
type CsvRecordResult = std::result::Result<csv::StringRecord, ()>;
type CsvColumns = HashMap<String, usize>;

const MAX_PENDING_SOURCE_HASHES: usize = 256;

type PendingSourceHash = (String, String);

static PENDING_SOURCE_HASHES: OnceLock<Mutex<VecDeque<PendingSourceHash>>> = OnceLock::new();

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

/// Source hash for an import: a single file is hashed directly; CSV edges are
/// domain-separated with a NUL byte between the primary and edges payloads.
pub fn routing_source_sha256(primary: &[u8], edges: Option<&[u8]>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(primary);
    if let Some(edges) = edges {
        hasher.update([0u8]);
        hasher.update(edges);
    }
    hex::encode(hasher.finalize())
}

fn batch_fingerprint(batch: &RoutingImportBatch) -> Result<String> {
    let bytes = serde_json::to_vec(batch)
        .map_err(|_| anyhow!("cannot serialize routing batch for source fingerprint"))?;
    Ok(sha256_hex(&bytes))
}

fn remember_source_hash(batch: &RoutingImportBatch, source_hash: String) -> Result<()> {
    let key = batch_fingerprint(batch)?;
    let mut pending = PENDING_SOURCE_HASHES
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
        .map_err(|_| anyhow!("pending routing source hash lock is poisoned"))?;
    if pending.len() >= MAX_PENDING_SOURCE_HASHES {
        pending.pop_front();
    }
    pending.push_back((key, source_hash));
    Ok(())
}

fn take_remembered_source_hash(batch: &RoutingImportBatch) -> Result<Option<String>> {
    let key = batch_fingerprint(batch)?;
    let mut pending = PENDING_SOURCE_HASHES
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
        .map_err(|_| anyhow!("pending routing source hash lock is poisoned"))?;
    let matching: Vec<usize> = pending
        .iter()
        .enumerate()
        .filter_map(|(index, (fingerprint, _))| (fingerprint == &key).then_some(index))
        .collect();
    let Some(first_index) = matching.first().copied() else {
        return Ok(None);
    };
    let hash = pending[first_index].1.clone();
    if matching.iter().any(|index| pending[*index].1 != hash) {
        bail!(
            "ambiguous_source_hash: multiple parsed inputs share this batch; use import_routing_with_bytes"
        );
    }
    pending.remove(first_index);
    Ok(Some(hash))
}

fn valid_asn(value: i64) -> bool {
    (MIN_ASN..=MAX_ASN).contains(&value)
}

fn parse_asn(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value: i64 = trimmed.parse().ok()?;
    valid_asn(value).then_some(value)
}

fn valid_collector(value: &str) -> bool {
    let len = value.len();
    (1..=MAX_COLLECTOR_LEN).contains(&len)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

fn normalize_country_code(raw: &str) -> std::result::Result<Option<String>, ()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() != 2 || !trimmed.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(());
    }
    Ok(Some(trimmed.to_ascii_uppercase()))
}

fn normalize_relationship(raw: &str) -> Option<String> {
    let value = raw.trim().to_ascii_uppercase();
    RELATIONSHIPS.contains(&value.as_str()).then_some(value)
}

fn parse_cidr(raw: &str) -> Option<(String, i16)> {
    let trimmed = raw.trim();
    let (address_raw, prefix_raw) = trimmed.split_once('/')?;
    if prefix_raw.is_empty() || !prefix_raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let prefix_len: u8 = prefix_raw.parse().ok()?;
    let address: IpAddr = address_raw.parse().ok()?;
    match address {
        IpAddr::V4(ipv4) => {
            if prefix_len > 32 {
                return None;
            }
            let bits = u32::from(ipv4);
            let mask = if prefix_len == 0 {
                0
            } else {
                u32::MAX << (32 - u32::from(prefix_len))
            };
            if bits & !mask != 0 {
                return None;
            }
            Some((format!("{}/{}", Ipv4Addr::from(bits & mask), prefix_len), 4))
        }
        IpAddr::V6(ipv6) => {
            if prefix_len > 128 {
                return None;
            }
            let bits = u128::from(ipv6);
            let mask = if prefix_len == 0 {
                0
            } else {
                u128::MAX << (128 - u32::from(prefix_len))
            };
            if bits & !mask != 0 {
                return None;
            }
            Some((format!("{}/{}", Ipv6Addr::from(bits & mask), prefix_len), 6))
        }
    }
}

fn parse_observed_at(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|value| value.with_timezone(&Utc))
}

fn parse_edge_date(raw: &str) -> Option<NaiveDate> {
    let trimmed = raw.trim();
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .ok()
        .or_else(|| {
            DateTime::parse_from_rfc3339(trimmed)
                .ok()
                .map(|value| value.date_naive())
        })
}

fn parse_csv_as_path(raw: &str) -> std::result::Result<Vec<i64>, ()> {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() > MAX_AS_PATH_LEN {
        return Err(());
    }
    let mut path = Vec::with_capacity(parts.len());
    for part in parts {
        let asn = parse_asn(part).ok_or(())?;
        path.push(asn);
    }
    Ok(path)
}

fn csv_field<'a>(
    record: &'a csv::StringRecord,
    columns: &HashMap<String, usize>,
    name: &str,
) -> &'a str {
    columns
        .get(name)
        .and_then(|index| record.get(*index))
        .unwrap_or("")
}

fn csv_columns(header: &csv::StringRecord, required: &[&str]) -> Result<HashMap<String, usize>> {
    let mut columns = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = field.trim().to_ascii_lowercase();
        if FORBIDDEN_CSV_COLUMNS.contains(&name.as_str()) {
            bail!("forbidden_field: CSV input contains a forbidden column");
        }
        if required.contains(&name.as_str()) {
            columns.entry(name).or_insert(index);
        }
    }
    for column in required {
        if !columns.contains_key(*column) {
            bail!("missing_csv_column: {column}");
        }
    }
    Ok(columns)
}

fn read_csv_records(bytes: &[u8], required: &[&str]) -> Result<(CsvColumns, Vec<CsvRecordResult>)> {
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
    let columns = csv_columns(&header, required)?;
    let rows = records.map(|record| record.map_err(|_| ())).collect();
    Ok((columns, rows))
}

fn parse_observation_csv_record(
    columns: &HashMap<String, usize>,
    record: &csv::StringRecord,
) -> RowResult<RoutingObservationRow> {
    let collector = csv_field(record, columns, "collector").trim();
    if !valid_collector(collector) {
        return Err((
            "invalid_collector",
            "collector must match ^[A-Za-z0-9_.-]{1,32}$",
        ));
    }
    let peer_asn = parse_asn(csv_field(record, columns, "peer_asn")).ok_or((
        "invalid_asn",
        "peer_asn must be an ASN between 1 and 4294967295",
    ))?;
    let (prefix, _) = parse_cidr(csv_field(record, columns, "prefix")).ok_or((
        "invalid_prefix",
        "prefix must be a valid CIDR without host bits",
    ))?;
    let origin_raw = csv_field(record, columns, "origin_asn").trim();
    let origin_asn = if origin_raw.is_empty() {
        None
    } else {
        Some(parse_asn(origin_raw).ok_or((
            "invalid_asn",
            "origin_asn must be an ASN between 1 and 4294967295",
        ))?)
    };
    let as_path = parse_csv_as_path(csv_field(record, columns, "as_path")).map_err(|_| {
        (
            "invalid_as_path",
            "as_path must contain at most 64 valid ASNs",
        )
    })?;
    let observed_at = parse_observed_at(csv_field(record, columns, "observed_at")).ok_or((
        "invalid_observed_at",
        "observed_at must be an RFC3339 timestamp",
    ))?;
    Ok(RoutingObservationRow {
        collector: collector.to_string(),
        peer_asn,
        prefix,
        origin_asn,
        as_path,
        observed_at,
    })
}

fn parse_edge_csv_record(
    columns: &HashMap<String, usize>,
    record: &csv::StringRecord,
) -> RowResult<RoutingEdgeRow> {
    let from_asn = parse_asn(csv_field(record, columns, "from_asn")).ok_or((
        "invalid_asn",
        "from_asn must be an ASN between 1 and 4294967295",
    ))?;
    let to_asn = parse_asn(csv_field(record, columns, "to_asn")).ok_or((
        "invalid_asn",
        "to_asn must be an ASN between 1 and 4294967295",
    ))?;
    if from_asn == to_asn {
        return Err(("invalid_edge", "peering edge must connect distinct ASNs"));
    }
    let relationship =
        normalize_relationship(csv_field(record, columns, "relationship")).ok_or((
            "invalid_relationship",
            "relationship must be UPSTREAM, DOWNSTREAM, PEER, or UNKNOWN",
        ))?;
    let collectors_raw = csv_field(record, columns, "collectors_count").trim();
    let collectors_count: i32 = collectors_raw.parse().map_err(|_| {
        (
            "invalid_collectors_count",
            "collectors_count must be a positive integer",
        )
    })?;
    if collectors_count < MIN_EDGE_COLLECTORS {
        return Err((
            "invalid_collectors_count",
            "collectors_count must be a positive integer",
        ));
    }
    let observed_at = parse_edge_date(csv_field(record, columns, "observed_at")).ok_or((
        "invalid_observed_at",
        "observed_at must be a valid date or RFC3339 timestamp",
    ))?;
    Ok(RoutingEdgeRow {
        from_asn,
        to_asn,
        relationship,
        collectors_count,
        observed_at,
    })
}

pub fn parse_routing_csv(
    obs_csv: &[u8],
    edges_csv: Option<&[u8]>,
) -> Result<(RoutingImportBatch, Vec<ImportIssue>)> {
    let mut issues = Vec::new();
    let (obs_columns, obs_records) = read_csv_records(obs_csv, OBS_CSV_COLUMNS)?;
    let mut observations = Vec::new();
    for (index, record) in obs_records.into_iter().enumerate() {
        let row = index + 2;
        match record {
            Ok(record) => match parse_observation_csv_record(&obs_columns, &record) {
                Ok(observation) => observations.push(observation),
                Err((code, message)) => issues.push(issue(Some(row), code, message)),
            },
            Err(()) => issues.push(issue(
                Some(row),
                "invalid_csv_row",
                "malformed CSV observation record",
            )),
        }
    }

    let mut edges = Vec::new();
    if let Some(edges_csv) = edges_csv {
        let (edge_columns, edge_records) = read_csv_records(edges_csv, EDGE_CSV_COLUMNS)?;
        for (index, record) in edge_records.into_iter().enumerate() {
            let row = index + 2;
            match record {
                Ok(record) => match parse_edge_csv_record(&edge_columns, &record) {
                    Ok(edge) => edges.push(edge),
                    Err((code, message)) => issues.push(issue(Some(row), code, message)),
                },
                Err(()) => issues.push(issue(
                    Some(row),
                    "invalid_csv_row",
                    "malformed CSV edge record",
                )),
            }
        }
    }

    let batch = RoutingImportBatch {
        asns: Vec::new(),
        observations,
        edges,
    };
    remember_source_hash(&batch, routing_source_sha256(obs_csv, edges_csv))?;
    Ok((batch, issues))
}

fn push_json_issues(
    issues: &mut Vec<ImportIssue>,
    row: usize,
    errors: Vec<(&'static str, &'static str)>,
) {
    for (code, message) in errors {
        issues.push(issue(Some(row), code, message));
    }
}

fn parse_json_asn_entry(
    value: &Value,
) -> std::result::Result<RoutingAsnRow, Vec<(&'static str, &'static str)>> {
    let Some(object) = value.as_object() else {
        return Err(vec![("invalid_asn", "ASN entry must be an object")]);
    };
    let mut errors = Vec::new();
    let asn = match object.get("asn").and_then(Value::as_i64) {
        Some(value) if valid_asn(value) => Some(value),
        _ => {
            errors.push(("invalid_asn", "asn must be between 1 and 4294967295"));
            None
        }
    };
    let mut country_code = None;
    match object.get("country_code") {
        None | Some(Value::Null) => {}
        Some(Value::String(raw)) => match normalize_country_code(raw) {
            Ok(value) => country_code = value,
            Err(()) => errors.push((
                "invalid_country_code",
                "country_code must be a two-letter code",
            )),
        },
        Some(_) => errors.push((
            "invalid_country_code",
            "country_code must be a two-letter code",
        )),
    }
    let mut name = None;
    match object.get("name") {
        None | Some(Value::Null) => {}
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                name = Some(trimmed.to_string());
            }
        }
        Some(_) => errors.push(("invalid_name", "name must be a string")),
    }
    let Some(asn) = asn else {
        return Err(errors);
    };
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(RoutingAsnRow {
        asn,
        name: name.unwrap_or_else(|| format!("AS{asn}")),
        country_code,
    })
}

fn parse_json_observation_entry(
    value: &Value,
) -> std::result::Result<RoutingObservationRow, Vec<(&'static str, &'static str)>> {
    let Some(object) = value.as_object() else {
        return Err(vec![(
            "invalid_json_field",
            "observation entry must be an object",
        )]);
    };
    let mut errors = Vec::new();

    let collector = match object.get("collector").and_then(Value::as_str) {
        Some(raw) if valid_collector(raw.trim()) => Some(raw.trim().to_string()),
        _ => {
            errors.push((
                "invalid_collector",
                "collector must match ^[A-Za-z0-9_.-]{1,32}$",
            ));
            None
        }
    };
    let peer_asn = match object.get("peer_asn").and_then(Value::as_i64) {
        Some(value) if valid_asn(value) => Some(value),
        _ => {
            errors.push(("invalid_asn", "peer_asn must be between 1 and 4294967295"));
            None
        }
    };
    let prefix = match object.get("prefix").and_then(Value::as_str) {
        Some(raw) => match parse_cidr(raw) {
            Some((prefix, _)) => Some(prefix),
            None => {
                errors.push((
                    "invalid_prefix",
                    "prefix must be a valid CIDR without host bits",
                ));
                None
            }
        },
        None => {
            errors.push((
                "invalid_prefix",
                "prefix must be a valid CIDR without host bits",
            ));
            None
        }
    };

    let mut origin_asn = None;
    match object.get("origin_asn") {
        None | Some(Value::Null) => {}
        Some(value) => match value.as_i64() {
            Some(origin) if valid_asn(origin) => origin_asn = Some(origin),
            _ => errors.push(("invalid_asn", "origin_asn must be between 1 and 4294967295")),
        },
    }

    let mut as_path = None;
    match object.get("as_path").and_then(Value::as_array) {
        Some(values)
            if values.len() <= MAX_AS_PATH_LEN
                && values
                    .iter()
                    .all(|item| item.as_i64().is_some_and(valid_asn)) =>
        {
            as_path = Some(values.iter().filter_map(Value::as_i64).collect::<Vec<_>>());
        }
        _ => errors.push((
            "invalid_as_path",
            "as_path must contain at most 64 valid ASNs",
        )),
    }

    let observed_at = match object.get("observed_at").and_then(Value::as_str) {
        Some(raw) => match parse_observed_at(raw) {
            Some(value) => Some(value),
            None => {
                errors.push((
                    "invalid_observed_at",
                    "observed_at must be an RFC3339 timestamp",
                ));
                None
            }
        },
        None => {
            errors.push((
                "invalid_observed_at",
                "observed_at must be an RFC3339 timestamp",
            ));
            None
        }
    };

    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(RoutingObservationRow {
        collector: collector.expect("validated collector"),
        peer_asn: peer_asn.expect("validated peer_asn"),
        prefix: prefix.expect("validated prefix"),
        origin_asn,
        as_path: as_path.expect("validated as_path"),
        observed_at: observed_at.expect("validated observed_at"),
    })
}

fn parse_json_edge_entry(
    value: &Value,
) -> std::result::Result<RoutingEdgeRow, Vec<(&'static str, &'static str)>> {
    let Some(object) = value.as_object() else {
        return Err(vec![("invalid_json_field", "edge entry must be an object")]);
    };
    let mut errors = Vec::new();
    let from_asn = match object.get("from_asn").and_then(Value::as_i64) {
        Some(value) if valid_asn(value) => Some(value),
        _ => {
            errors.push(("invalid_asn", "from_asn must be between 1 and 4294967295"));
            None
        }
    };
    let to_asn = match object.get("to_asn").and_then(Value::as_i64) {
        Some(value) if valid_asn(value) => Some(value),
        _ => {
            errors.push(("invalid_asn", "to_asn must be between 1 and 4294967295"));
            None
        }
    };
    if let (Some(from), Some(to)) = (from_asn, to_asn)
        && from == to
    {
        errors.push(("invalid_edge", "peering edge must connect distinct ASNs"));
    }
    let relationship = match object.get("relationship").and_then(Value::as_str) {
        Some(raw) => match normalize_relationship(raw) {
            Some(value) => Some(value),
            None => {
                errors.push((
                    "invalid_relationship",
                    "relationship must be UPSTREAM, DOWNSTREAM, PEER, or UNKNOWN",
                ));
                None
            }
        },
        None => {
            errors.push((
                "invalid_relationship",
                "relationship must be UPSTREAM, DOWNSTREAM, PEER, or UNKNOWN",
            ));
            None
        }
    };
    let collectors_count = match object.get("collectors_count").and_then(Value::as_i64) {
        Some(value) => match i32::try_from(value) {
            Ok(count) if count >= MIN_EDGE_COLLECTORS => Some(count),
            _ => {
                errors.push((
                    "invalid_collectors_count",
                    "collectors_count must be a positive integer",
                ));
                None
            }
        },
        None => {
            errors.push((
                "invalid_collectors_count",
                "collectors_count must be a positive integer",
            ));
            None
        }
    };
    let observed_at = match object.get("observed_at").and_then(Value::as_str) {
        Some(raw) => match parse_edge_date(raw) {
            Some(value) => Some(value),
            None => {
                errors.push((
                    "invalid_observed_at",
                    "observed_at must be a valid date or RFC3339 timestamp",
                ));
                None
            }
        },
        None => {
            errors.push((
                "invalid_observed_at",
                "observed_at must be a valid date or RFC3339 timestamp",
            ));
            None
        }
    };
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(RoutingEdgeRow {
        from_asn: from_asn.expect("validated from_asn"),
        to_asn: to_asn.expect("validated to_asn"),
        relationship: relationship.expect("validated relationship"),
        collectors_count: collectors_count.expect("validated collectors_count"),
        observed_at: observed_at.expect("validated observed_at"),
    })
}

pub fn parse_routing_json(bytes: &[u8]) -> Result<(RoutingImportBatch, Vec<ImportIssue>)> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!("invalid_json: input is not valid JSON"))?;
    let root = value
        .as_object()
        .ok_or_else(|| anyhow!("invalid_json: root must be an object"))?;
    let observations_values = root
        .get("observations")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("invalid_json: observations must be an array"))?;
    let edges_values = root
        .get("edges")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("invalid_json: edges must be an array"))?;
    let asns_values = match root.get("asns") {
        None => None,
        Some(value) => Some(
            value
                .as_array()
                .ok_or_else(|| anyhow!("invalid_json: asns must be an array"))?,
        ),
    };

    let mut issues = Vec::new();
    let mut asns = Vec::new();
    if let Some(values) = asns_values {
        for (index, value) in values.iter().enumerate() {
            match parse_json_asn_entry(value) {
                Ok(row) => asns.push(row),
                Err(errors) => push_json_issues(&mut issues, index + 1, errors),
            }
        }
    }
    let mut observations = Vec::new();
    for (index, value) in observations_values.iter().enumerate() {
        match parse_json_observation_entry(value) {
            Ok(row) => observations.push(row),
            Err(errors) => push_json_issues(&mut issues, index + 1, errors),
        }
    }
    let mut edges = Vec::new();
    for (index, value) in edges_values.iter().enumerate() {
        match parse_json_edge_entry(value) {
            Ok(row) => edges.push(row),
            Err(errors) => push_json_issues(&mut issues, index + 1, errors),
        }
    }

    let batch = RoutingImportBatch {
        asns,
        observations,
        edges,
    };
    remember_source_hash(&batch, routing_source_sha256(bytes, None))?;
    Ok((batch, issues))
}

pub async fn check_routing_source_gate(pool: &PgPool, source_key: &str) -> Result<SourceGate> {
    check_source_gate(pool, source_key).await
}

fn validate_batch(batch: &RoutingImportBatch) -> Result<()> {
    for asn in &batch.asns {
        if !valid_asn(asn.asn) {
            bail!("invalid_asn: asn must be between 1 and 4294967295");
        }
        if let Some(country_code) = &asn.country_code
            && normalize_country_code(country_code).is_err()
        {
            bail!("invalid_country_code: country_code must be a two-letter code");
        }
    }
    for observation in &batch.observations {
        if !valid_collector(&observation.collector) {
            bail!("invalid_collector: collector must match ^[A-Za-z0-9_.-]{{1,32}}$");
        }
        if !valid_asn(observation.peer_asn) {
            bail!("invalid_asn: peer_asn must be between 1 and 4294967295");
        }
        if parse_cidr(&observation.prefix).is_none() {
            bail!("invalid_prefix: prefix must be a valid CIDR without host bits");
        }
        if observation.as_path.len() > MAX_AS_PATH_LEN {
            bail!("invalid_as_path: as_path must contain at most 64 valid ASNs");
        }
        if !observation.as_path.iter().all(|asn| valid_asn(*asn)) {
            bail!("invalid_as_path: as_path must contain at most 64 valid ASNs");
        }
        if let Some(origin) = observation.origin_asn
            && !valid_asn(origin)
        {
            bail!("invalid_asn: origin_asn must be between 1 and 4294967295");
        }
    }
    for edge in &batch.edges {
        if !valid_asn(edge.from_asn) || !valid_asn(edge.to_asn) {
            bail!("invalid_asn: edge ASNs must be between 1 and 4294967295");
        }
        if edge.from_asn == edge.to_asn {
            bail!("invalid_edge: peering edge must connect distinct ASNs");
        }
        if normalize_relationship(&edge.relationship).is_none() {
            bail!(
                "invalid_relationship: relationship must be UPSTREAM, DOWNSTREAM, PEER, or UNKNOWN"
            );
        }
        if edge.collectors_count < MIN_EDGE_COLLECTORS {
            bail!("invalid_collectors_count: collectors_count must be a positive integer");
        }
    }
    Ok(())
}

fn batch_row_count(batch: &RoutingImportBatch) -> usize {
    batch.asns.len() + batch.observations.len() + batch.edges.len()
}

fn sanitize_error(raw: &str) -> String {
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
    let redacted = cleaned
        .split_whitespace()
        .map(|token| {
            let lower = token.to_ascii_lowercase();
            let sensitive = token.contains('@')
                || lower.contains("://")
                || lower.contains("password=")
                || lower.contains("passwd=")
                || lower.contains("secret=")
                || lower.contains("token=")
                || lower.contains("apikey=");
            if sensitive { "[redacted]" } else { token }
        })
        .collect::<Vec<_>>()
        .join(" ");
    redacted.chars().take(500).collect()
}

pub fn validate_routing_dataset_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    Ok(())
}

/// Checks that the source exists and, for writes, is approved+enabled(+consent).
/// Dry runs allow pending/disabled sources but still reject missing sources.
pub async fn check_routing_import_source(
    pool: &PgPool,
    source_key: &str,
    dry_run: bool,
) -> Result<SourceGate> {
    let gate = check_routing_source_gate(pool, source_key).await?;
    if gate == SourceGate::NotFound {
        bail!("source not found: {source_key}");
    }
    if !dry_run && gate != SourceGate::Approved {
        bail!("source gate blocked: {source_key}");
    }
    Ok(gate)
}

async fn prepare_routing_import(
    pool: &PgPool,
    options: RoutingImportOptions<'_>,
    batch: &RoutingImportBatch,
) -> Result<Option<ImportSummary>> {
    validate_routing_dataset_name(options.dataset_name)?;
    validate_batch(batch)?;
    check_routing_import_source(pool, options.source_key, options.dry_run).await?;
    if options.dry_run {
        Ok(Some(ImportSummary {
            accepted: batch_row_count(batch),
            ..Default::default()
        }))
    } else {
        Ok(None)
    }
}

pub async fn import_routing(
    pool: &PgPool,
    options: RoutingImportOptions<'_>,
    batch: &RoutingImportBatch,
) -> Result<ImportSummary> {
    if let Some(summary) = prepare_routing_import(pool, options, batch).await? {
        return Ok(summary);
    }
    let sha256 = match take_remembered_source_hash(batch)? {
        Some(hash) => hash,
        None => {
            let bytes = serde_json::to_vec(batch)
                .map_err(|_| anyhow!("cannot serialize routing batch for audit hash"))?;
            sha256_hex(&bytes)
        }
    };
    import_routing_internal(pool, options, batch, &sha256).await
}

pub async fn import_routing_with_source_bytes(
    pool: &PgPool,
    options: RoutingImportOptions<'_>,
    batch: &RoutingImportBatch,
    primary_bytes: &[u8],
    edges_bytes: Option<&[u8]>,
) -> Result<ImportSummary> {
    if let Some(summary) = prepare_routing_import(pool, options, batch).await? {
        return Ok(summary);
    }
    let sha256 = routing_source_sha256(primary_bytes, edges_bytes);
    import_routing_internal(pool, options, batch, &sha256).await
}

pub async fn import_routing_with_bytes(
    pool: &PgPool,
    options: RoutingImportOptions<'_>,
    batch: &RoutingImportBatch,
    bytes: &[u8],
) -> Result<ImportSummary> {
    import_routing_with_source_bytes(pool, options, batch, bytes, None).await
}

async fn import_routing_internal(
    pool: &PgPool,
    options: RoutingImportOptions<'_>,
    batch: &RoutingImportBatch,
    file_sha256: &str,
) -> Result<ImportSummary> {
    let mut tx = pool.begin().await?;
    let (audit_started_at, fetched_at): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT now(), GREATEST(
             now(),
             COALESCE((SELECT max(fetched_at) FROM network_asns WHERE source_key = $1), now()),
             COALESCE((SELECT max(fetched_at) FROM network_prefixes WHERE source_key = $1), now()),
             COALESCE((SELECT max(fetched_at) FROM network_peering_edges WHERE source_key = $1), now()),
             COALESCE((SELECT max(fetched_at) FROM network_routing_observations WHERE source_key = $1), now())
         ) + interval '1 microsecond'",
    )
    .bind(options.source_key)
    .fetch_one(&mut *tx)
    .await?;

    let run_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at)
         VALUES ($1, 'ROUTING', $2, $3, $4, '{}'::jsonb, 'RUNNING', $5)
         RETURNING id",
    )
    .bind(options.source_key)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(file_sha256)
    .bind(audit_started_at)
    .fetch_one(&mut *tx)
    .await?;

    let result = write_routing_batch(&mut tx, options.source_key, batch, fetched_at).await;
    match result {
        Ok((summary, record_counts)) => {
            sqlx::query(
                "UPDATE network_import_runs
                 SET status = 'SUCCEEDED', record_counts = $2,
                     finished_at = GREATEST(clock_timestamp(), started_at)
                 WHERE id = $1",
            )
            .bind(run_id)
            .bind(record_counts)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(summary)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            let error_message = sanitize_error(&error.to_string());
            let _ =
                record_failed_routing_run(pool, options, Some(file_sha256), &error_message).await;
            Err(error)
        }
    }
}

pub async fn record_failed_routing_run(
    pool: &PgPool,
    options: RoutingImportOptions<'_>,
    file_sha256: Option<&str>,
    error: &str,
) -> Result<()> {
    let sanitized = sanitize_error(error);
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, error, started_at, finished_at)
         VALUES ($1, 'ROUTING', $2, $3, $4, '{}'::jsonb, 'FAILED', $5,
                 now(), GREATEST(clock_timestamp(), now()))",
    )
    .bind(options.source_key)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(file_sha256)
    .bind(sanitized)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn write_routing_batch(
    conn: &mut PgConnection,
    source_key: &str,
    batch: &RoutingImportBatch,
    fetched_at: DateTime<Utc>,
) -> Result<(ImportSummary, Value)> {
    let mut asn_entries: BTreeMap<i64, (String, Option<String>)> = BTreeMap::new();
    for row in &batch.asns {
        let country_code = match row.country_code.as_deref() {
            Some(raw) => normalize_country_code(raw).map_err(|_| {
                anyhow!("invalid_country_code: country_code must be a two-letter code")
            })?,
            None => None,
        };
        let name = if row.name.trim().is_empty() {
            format!("AS{}", row.asn)
        } else {
            row.name.trim().to_string()
        };
        asn_entries.insert(row.asn, (name, country_code));
    }
    let mut ensure_asn = |asn: i64| {
        if valid_asn(asn) {
            asn_entries
                .entry(asn)
                .or_insert_with(|| (format!("AS{asn}"), None));
        }
    };
    for observation in &batch.observations {
        ensure_asn(observation.peer_asn);
        if let Some(origin) = observation.origin_asn {
            ensure_asn(origin);
        }
        for asn in &observation.as_path {
            ensure_asn(*asn);
        }
    }
    for edge in &batch.edges {
        ensure_asn(edge.from_asn);
        ensure_asn(edge.to_asn);
    }
    drop(ensure_asn);

    let mut asn_ids: HashMap<i64, i64> = HashMap::new();
    for (asn, (name, country_code)) in &asn_entries {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO network_asns
                 (asn, name, normalized_name, country_code, operator_id,
                  source_key, fetched_at, active)
             VALUES ($1, $2, rf_unaccent(lower($2)), $3::char(2),
                     (SELECT id FROM network_operators WHERE asn = $1
                      ORDER BY active DESC, id LIMIT 1),
                     $4, $5, true)
             ON CONFLICT (asn) DO UPDATE SET
                 name = CASE
                     WHEN EXCLUDED.name ~ '^AS[0-9]+$'
                          AND network_asns.name !~ '^AS[0-9]+$'
                     THEN network_asns.name
                     ELSE EXCLUDED.name
                 END,
                 normalized_name = CASE
                     WHEN EXCLUDED.name ~ '^AS[0-9]+$'
                          AND network_asns.name !~ '^AS[0-9]+$'
                     THEN network_asns.normalized_name
                     ELSE EXCLUDED.normalized_name
                 END,
                 country_code = EXCLUDED.country_code,
                 operator_id = EXCLUDED.operator_id,
                 source_key = EXCLUDED.source_key,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()
             RETURNING id",
        )
        .bind(asn)
        .bind(name)
        .bind(country_code.as_deref())
        .bind(source_key)
        .bind(fetched_at)
        .fetch_one(&mut *conn)
        .await?;
        asn_ids.insert(*asn, id);
    }

    for observation in &batch.observations {
        let (prefix, af) = parse_cidr(&observation.prefix).ok_or_else(|| {
            anyhow!("invalid_prefix: prefix must be a valid CIDR without host bits")
        })?;
        let origin_asn_id = observation
            .origin_asn
            .and_then(|origin| asn_ids.get(&origin).copied());
        sqlx::query(
            "INSERT INTO network_prefixes
                 (prefix, af, origin_asn, origin_asn_id, rpki_status,
                  source_key, observed_at, fetched_at, active)
             VALUES ($1::cidr, $2, $3, $4, 'UNKNOWN', $5, $6, $7, true)
             ON CONFLICT (source_key, prefix, origin_asn, observed_at) DO UPDATE SET
                 af = EXCLUDED.af,
                 origin_asn = EXCLUDED.origin_asn,
                 origin_asn_id = EXCLUDED.origin_asn_id,
                 rpki_status = 'UNKNOWN',
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(&prefix)
        .bind(af)
        .bind(observation.origin_asn)
        .bind(origin_asn_id)
        .bind(source_key)
        .bind(observation.observed_at.date_naive())
        .bind(fetched_at)
        .execute(&mut *conn)
        .await?;
    }

    for edge in &batch.edges {
        let relationship = normalize_relationship(&edge.relationship).ok_or_else(|| {
            anyhow!(
                "invalid_relationship: relationship must be UPSTREAM, DOWNSTREAM, PEER, or UNKNOWN"
            )
        })?;
        let from_asn_id = asn_ids
            .get(&edge.from_asn)
            .copied()
            .ok_or_else(|| anyhow!("invalid_asn: edge ASNs must be between 1 and 4294967295"))?;
        let to_asn_id = asn_ids
            .get(&edge.to_asn)
            .copied()
            .ok_or_else(|| anyhow!("invalid_asn: edge ASNs must be between 1 and 4294967295"))?;
        sqlx::query(
            "INSERT INTO network_peering_edges
                 (from_asn_id, to_asn_id, relationship, source_key, observed_at,
                  collectors_count, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, true)
             ON CONFLICT (source_key, from_asn_id, to_asn_id, relationship, observed_at)
             DO UPDATE SET
                 collectors_count = EXCLUDED.collectors_count,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(from_asn_id)
        .bind(to_asn_id)
        .bind(&relationship)
        .bind(source_key)
        .bind(edge.observed_at)
        .bind(edge.collectors_count)
        .bind(fetched_at)
        .execute(&mut *conn)
        .await?;
    }

    for observation in &batch.observations {
        let (prefix, _) = parse_cidr(&observation.prefix).ok_or_else(|| {
            anyhow!("invalid_prefix: prefix must be a valid CIDR without host bits")
        })?;
        sqlx::query(
            "INSERT INTO network_routing_observations
                 (source_key, collector, peer_asn, prefix, as_path, origin_asn,
                  observed_at, fetched_at, active)
             VALUES ($1, $2, $3, $4::cidr, $5::bigint[], $6, $7, $8, true)
             ON CONFLICT (source_key, collector, peer_asn, prefix, as_path, observed_at)
             DO UPDATE SET
                 origin_asn = EXCLUDED.origin_asn,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true",
        )
        .bind(source_key)
        .bind(&observation.collector)
        .bind(observation.peer_asn)
        .bind(&prefix)
        .bind(observation.as_path.clone())
        .bind(observation.origin_asn)
        .bind(observation.observed_at)
        .bind(fetched_at)
        .execute(&mut *conn)
        .await?;
    }

    let asns_deactivated = sqlx::query(
        "UPDATE network_asns
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(source_key)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let prefixes_deactivated = sqlx::query(
        "UPDATE network_prefixes
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(source_key)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let edges_deactivated = sqlx::query(
        "UPDATE network_peering_edges
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(source_key)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let observations_deactivated = sqlx::query(
        "UPDATE network_routing_observations
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(source_key)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();

    let summary = ImportSummary {
        accepted: batch_row_count(batch),
        deactivated: (asns_deactivated
            + prefixes_deactivated
            + edges_deactivated
            + observations_deactivated) as usize,
        ..Default::default()
    };
    let record_counts = json!({
        "asns": asn_entries.len(),
        "observations": batch.observations.len(),
        "edges": batch.edges.len(),
    });
    Ok((summary, record_counts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_error_redacts_urls_emails_and_secret_tokens() {
        let sanitized = sanitize_error(
            "failed\nhttps://secret.example/path leak@example.invalid password=hunter2 passwd=pw token=tok123 apikey=key987 secret=s3cr3t ok",
        );
        assert!(sanitized.contains("[redacted]"));
        assert!(sanitized.contains("ok"));
        for forbidden in [
            "https://secret.example/path",
            "leak@example.invalid",
            "hunter2",
            "pw",
            "tok123",
            "key987",
            "s3cr3t",
            "\n",
        ] {
            assert!(
                !sanitized.contains(forbidden),
                "leaked {forbidden}: {sanitized}"
            );
        }
    }

    #[test]
    fn sanitize_error_truncates_to_500_characters() {
        let sanitized = sanitize_error(&"a".repeat(700));
        assert_eq!(sanitized.len(), 500);
    }

    #[test]
    fn routing_source_hash_separates_edges_from_primary_bytes() {
        let primary = b"collector,peer_asn,prefix,origin_asn,as_path,observed_at\n";
        let edges = b"from_asn,to_asn,relationship,collectors_count,observed_at\n";
        assert_eq!(routing_source_sha256(primary, None), sha256_hex(primary));
        let combined = routing_source_sha256(primary, Some(edges));
        assert_ne!(combined, sha256_hex(primary));
        assert_eq!(combined.len(), 64);
    }

    #[test]
    fn remembered_source_hashes_are_consumed_and_ambiguous_inputs_fail() {
        let batch = RoutingImportBatch::default();
        let first = "a".repeat(64);
        remember_source_hash(&batch, first.clone()).expect("remember hash");
        assert_eq!(
            take_remembered_source_hash(&batch).expect("take hash"),
            Some(first)
        );
        assert_eq!(
            take_remembered_source_hash(&batch).expect("consumed hash"),
            None
        );

        remember_source_hash(&batch, "b".repeat(64)).expect("remember first");
        remember_source_hash(&batch, "c".repeat(64)).expect("remember second");
        let error = take_remembered_source_hash(&batch).expect_err("ambiguous inputs");
        assert!(
            error.to_string().contains("ambiguous_source_hash"),
            "{error}"
        );
        PENDING_SOURCE_HASHES
            .get_or_init(|| Mutex::new(VecDeque::new()))
            .lock()
            .expect("lock pending hashes")
            .clear();
    }
}
