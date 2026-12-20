//! Offline facility energy and contextual-data importer.
//!
//! The CLI reads local CSV/JSON exports for facility energy disclosures
//! (EED/public operator disclosures/benchmarks) and contextual layers
//! (Aqueduct water risk, Global Solar/Wind Atlas, OSM grid proximity, and WRI
//! Global Power Plant Database proximity). Input is validated against strict
//! allowlists and the `source_catalog` gate, facility references are resolved
//! to existing active facilities (or reported as `ImportIssue` and skipped),
//! and accepted rows are upserted in one transaction with an `ENERGY` audit
//! row. No HTTP is performed, no PII/raw/free-note fields are stored, and no
//! facilities are fabricated. Dry runs never write to the database.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

pub use crate::network_refs::{ImportIssue, ImportSummary};
pub use crate::network_sources::SourceGateState;
use crate::network_sources::check_source_gate_state;

const MIN_PERIOD_YEAR: i32 = 2000;
const MAX_PERIOD_YEAR: i32 = 2100;
const DEFAULT_POWER_PLANT_YEAR: i16 = 2021;
const MAX_SOURCE_URL_CHARS: usize = 500;
const MAX_FIELD_CHARS: usize = 500;
const MAX_NUMERIC_VALUE: f64 = 99_999_999_999_999.0;

const ENERGY_CSV_COLUMNS: [&str; 7] = [
    "facility_ref",
    "metric",
    "value",
    "unit",
    "period_year",
    "provenance",
    "source_url",
];
const CONTEXT_CSV_COLUMNS: [&str; 6] = [
    "facility_ref",
    "context_type",
    "value",
    "unit",
    "period_year",
    "provenance",
];
const GRID_CSV_COLUMNS: [&str; 4] = [
    "facility_ref",
    "distance_km",
    "max_voltage_kv",
    "period_year",
];
const GRID_REQUIRED_COLUMNS: [&str; 2] = ["facility_ref", "distance_km"];
const POWER_PLANT_CSV_COLUMNS: [&str; 4] = [
    "facility_ref",
    "distance_km",
    "period_year",
    "nearest_plant_id",
];
const POWER_PLANT_REQUIRED_COLUMNS: [&str; 2] = ["facility_ref", "distance_km"];

const GRID_JSON_COLUMNS: [&str; 4] = [
    "facility_ref",
    "distance_km",
    "max_voltage_kv",
    "period_year",
];
const POWER_PLANT_JSON_COLUMNS: [&str; 4] = [
    "facility_ref",
    "distance_km",
    "period_year",
    "nearest_plant_id",
];

const ENERGY_METRICS: [&str; 11] = [
    "IT_POWER_KW",
    "TOTAL_POWER_MW",
    "ENERGY_KWH_YEAR",
    "PUE",
    "WUE_L_PER_KWH",
    "ERF",
    "REF",
    "WATER_M3_YEAR",
    "RACK_COUNT",
    "OCCUPANCY_PCT",
    "TIER",
];
const ENERGY_PROVENANCES: [&str; 3] = ["SOURCE", "SELF_REPORTED", "OPERATOR_DISCLOSURE"];
const CONTEXT_TYPES: [&str; 5] = [
    "GRID_PROXIMITY",
    "WATER_RISK",
    "SOLAR_PVOUT",
    "WIND_POWER_DENSITY",
    "POWER_PLANT_PROXIMITY",
];
const CONTEXT_PROVENANCES: [&str; 2] = ["SOURCE", "DERIVED"];

type RowResult<T> = std::result::Result<T, (&'static str, &'static str)>;
type CsvRecordResult = std::result::Result<csv::StringRecord, ()>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum FacilityContextFormat {
    #[value(name = "csv")]
    Csv,
    #[value(name = "json")]
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum FacilityContextKind {
    #[value(name = "energy")]
    Energy,
    #[value(name = "water-risk")]
    WaterRisk,
    #[value(name = "solar")]
    Solar,
    #[value(name = "wind")]
    Wind,
    #[value(name = "grid")]
    Grid,
    #[value(name = "power-plant")]
    PowerPlant,
}

impl FacilityContextKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Energy => "energy",
            Self::WaterRisk => "water-risk",
            Self::Solar => "solar",
            Self::Wind => "wind",
            Self::Grid => "grid",
            Self::PowerPlant => "power-plant",
        }
    }

    pub fn import_kind(self) -> &'static str {
        "ENERGY"
    }

    pub fn expected_source(self) -> Option<&'static str> {
        match self {
            Self::Energy => None,
            Self::WaterRisk => Some("WRI_AQUEDUCT"),
            Self::Solar => Some("GLOBAL_SOLAR_ATLAS"),
            Self::Wind => Some("GLOBAL_WIND_ATLAS"),
            Self::Grid => Some("OSM"),
            Self::PowerPlant => Some("WRI_POWER_PLANTS"),
        }
    }

    pub fn context_type(self) -> Option<&'static str> {
        match self {
            Self::Energy => None,
            Self::WaterRisk => Some("WATER_RISK"),
            Self::Solar => Some("SOLAR_PVOUT"),
            Self::Wind => Some("WIND_POWER_DENSITY"),
            Self::Grid => Some("GRID_PROXIMITY"),
            Self::PowerPlant => Some("POWER_PLANT_PROXIMITY"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FacilityContextImportOptions<'a> {
    pub source_key: &'a str,
    pub kind: FacilityContextKind,
    pub format: FacilityContextFormat,
    pub dataset_name: &'a str,
    pub dataset_version: Option<&'a str>,
    pub dry_run: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FacilityEnergyRow {
    pub facility_ref: String,
    pub metric: String,
    pub value: f64,
    pub unit: String,
    pub period_year: i16,
    pub provenance: String,
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FacilityContextRow {
    pub facility_ref: String,
    pub context_type: String,
    pub value: f64,
    pub unit: String,
    pub period_year: Option<i16>,
    pub provenance: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParsedFacilityContextRows {
    Energy(Vec<FacilityEnergyRow>, Vec<ImportIssue>),
    Context(Vec<FacilityContextRow>, Vec<ImportIssue>),
}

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
    name.trim()
        .trim_start_matches('\u{feff}')
        .to_ascii_lowercase()
}

fn is_forbidden_private_field(name: &str) -> bool {
    let lower = normalized_field(name);
    if matches!(
        lower.as_str(),
        "source_url"
            | "nearest_plant_id"
            | "max_voltage_kv"
            | "distance_km"
            | "facility_ref"
            | "context_type"
            | "period_year"
            | "provenance"
            | "metric"
            | "value"
            | "unit"
    ) {
        return false;
    }
    lower == "name"
        || lower.contains("email")
        || lower.contains("phone")
        || lower.contains("contact")
        || lower.contains("address")
        || lower.contains("postcode")
        || lower.contains("postal")
        || lower.contains("customer")
        || lower.starts_with("raw")
        || lower.ends_with("_raw")
        || lower.contains("note")
        || lower.contains("comment")
        || lower.contains("free_text")
        || matches!(
            lower.as_str(),
            "latitude"
                | "longitude"
                | "lat"
                | "lon"
                | "payload"
                | "description"
                | "website"
                | "ip"
                | "ip_address"
                | "person"
                | "metadata"
        )
}

fn normalize_facility_ref(raw: &str) -> RowResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_FIELD_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err((
            "invalid_facility_ref",
            "facility_ref must be a non-blank reference without control characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_energy_metric(raw: &str) -> RowResult<String> {
    let value = raw.trim().to_ascii_uppercase();
    if !ENERGY_METRICS.contains(&value.as_str()) {
        return Err((
            "invalid_metric",
            "metric must be an allowlisted facility energy metric",
        ));
    }
    Ok(value)
}

fn normalize_energy_provenance(raw: &str) -> RowResult<String> {
    let value = raw.trim().to_ascii_uppercase();
    if !ENERGY_PROVENANCES.contains(&value.as_str()) {
        return Err((
            "invalid_provenance",
            "provenance must be SOURCE, SELF_REPORTED, or OPERATOR_DISCLOSURE",
        ));
    }
    Ok(value)
}

fn normalize_context_type(raw: &str) -> RowResult<String> {
    let value = raw.trim().to_ascii_uppercase();
    if !CONTEXT_TYPES.contains(&value.as_str()) {
        return Err((
            "invalid_context_type",
            "context_type must be an allowlisted facility context type",
        ));
    }
    Ok(value)
}

fn normalize_context_provenance(raw: &str) -> RowResult<String> {
    let value = raw.trim().to_ascii_uppercase();
    if !CONTEXT_PROVENANCES.contains(&value.as_str()) {
        return Err((
            "invalid_provenance",
            "context provenance must be SOURCE or DERIVED",
        ));
    }
    Ok(value)
}

fn normalize_energy_unit(metric: &str, raw: &str) -> RowResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 50 {
        return Err((
            "invalid_unit",
            "unit must be a non-blank allowlisted unit for the metric",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    let canonical = match (metric, lower.as_str()) {
        ("IT_POWER_KW", "kw") => "kW",
        ("TOTAL_POWER_MW", "mw") => "MW",
        ("ENERGY_KWH_YEAR", "kwh" | "kwh/year" | "kwh/yr" | "kwh per year") => "kWh/year",
        ("PUE", "ratio" | "pue" | "dimensionless") => "ratio",
        ("WUE_L_PER_KWH", "l/kwh" | "liter/kwh" | "l/kw-h") => "L/kWh",
        ("ERF", "ratio" | "fraction") => "ratio",
        ("REF", "ratio" | "fraction") => "ratio",
        (
            "WATER_M3_YEAR",
            "m3" | "m3/year" | "m3/yr" | "m³" | "m³/year" | "m³/yr" | "cubic meters/year",
        ) => "m3",
        ("RACK_COUNT", "racks" | "rack" | "count") => "racks",
        ("OCCUPANCY_PCT", "percent" | "pct" | "%") => "percent",
        ("TIER", "tier" | "class" | "level") => "tier",
        _ => {
            return Err((
                "invalid_unit",
                "unit must match the allowlisted unit for the metric",
            ));
        }
    };
    Ok(canonical.to_string())
}

fn normalize_context_unit(context_type: &str, raw: &str) -> RowResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 50 {
        return Err((
            "invalid_unit",
            "unit must be a non-blank allowlisted unit for the context type",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    let canonical = match (context_type, lower.as_str()) {
        ("GRID_PROXIMITY" | "POWER_PLANT_PROXIMITY", "km") => "km",
        ("WATER_RISK", "score") => "score",
        ("WATER_RISK", "ratio") => "ratio",
        ("WATER_RISK", "index") => "index",
        ("WATER_RISK", "percent" | "pct") => "percent",
        ("WATER_RISK", "level") => "level",
        (
            "SOLAR_PVOUT",
            "kwh/kwp/day" | "kwh/kwp/yr" | "kwh/kwp/year" | "kwh/m2/day" | "kwh/m2/yr"
            | "kwh/m2/year",
        ) => match lower.as_str() {
            "kwh/kwp/day" => "kWh/kWp/day",
            "kwh/kwp/yr" | "kwh/kwp/year" => "kWh/kWp/yr",
            "kwh/m2/day" => "kWh/m2/day",
            "kwh/m2/yr" | "kwh/m2/year" => "kWh/m2/year",
            _ => unreachable!(),
        },
        ("WIND_POWER_DENSITY", "w/m2" | "w/m²" | "w/m^2") => "W/m2",
        _ => {
            return Err((
                "invalid_unit",
                "unit must match the allowlisted unit for the context type",
            ));
        }
    };
    Ok(canonical.to_string())
}

fn validate_numeric(value: f64) -> RowResult<f64> {
    if !value.is_finite() || value < 0.0 || value > MAX_NUMERIC_VALUE {
        return Err(("invalid_value", "value must be finite and non-negative"));
    }
    Ok(value)
}

fn parse_value(raw: &str) -> RowResult<f64> {
    let trimmed = raw.trim();
    let value: f64 = trimmed.parse().map_err(|_| {
        (
            "invalid_value",
            "value must be a finite non-negative number",
        )
    })?;
    validate_numeric(value)
}

fn validate_energy_value(value: f64, metric: &str) -> RowResult<f64> {
    let value = validate_numeric(value)?;
    if metric == "PUE" && value < 1.0 {
        return Err(("invalid_value", "PUE must be at least 1"));
    }
    Ok(value)
}

fn validate_context_value(value: f64) -> RowResult<f64> {
    validate_numeric(value)
}

fn parse_nonnegative_number(raw: &str, message: &'static str) -> RowResult<f64> {
    let value: f64 = raw.trim().parse().map_err(|_| ("invalid_value", message))?;
    if !value.is_finite() || value < 0.0 || value > MAX_NUMERIC_VALUE {
        return Err(("invalid_value", message));
    }
    Ok(value)
}

fn parse_period_year_required(raw: &str) -> RowResult<i16> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err((
            "invalid_period_year",
            "period_year must be an integer between 2000 and 2100",
        ));
    }
    let year: i32 = trimmed.parse().map_err(|_| {
        (
            "invalid_period_year",
            "period_year must be an integer between 2000 and 2100",
        )
    })?;
    if !(MIN_PERIOD_YEAR..=MAX_PERIOD_YEAR).contains(&year) {
        return Err((
            "invalid_period_year",
            "period_year must be an integer between 2000 and 2100",
        ));
    }
    Ok(year as i16)
}

fn parse_period_year_optional(raw: &str) -> RowResult<Option<i16>> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    parse_period_year_required(raw).map(Some)
}

fn normalize_source_url(raw: Option<&str>) -> RowResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_SOURCE_URL_CHARS {
        return Err((
            "invalid_source_url",
            "source_url must be at most 500 characters",
        ));
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or((
            "invalid_source_url",
            "source_url must be a public http(s) URL",
        ))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || !host.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err((
            "invalid_source_url",
            "source_url must be a public http(s) URL",
        ));
    }
    if trimmed
        .chars()
        .any(|c| c == '@' || c == '\\' || c.is_whitespace() || c.is_control())
    {
        return Err((
            "invalid_source_url",
            "source_url must be a public URL without credentials or control characters",
        ));
    }
    Ok(Some(trimmed.to_string()))
}

fn validate_max_voltage(raw: Option<&str>) -> RowResult<()> {
    let Some(raw) = raw else {
        return Ok(());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let value: f64 = trimmed.parse().map_err(|_| {
        (
            "invalid_max_voltage",
            "max_voltage_kv must be a finite non-negative number",
        )
    })?;
    if !value.is_finite() || value < 0.0 || value > MAX_NUMERIC_VALUE {
        return Err((
            "invalid_max_voltage",
            "max_voltage_kv must be a finite non-negative number",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_energy_row(
    facility_ref: &str,
    metric: &str,
    value_raw: &str,
    unit_raw: &str,
    period_year_raw: &str,
    provenance_raw: &str,
    source_url_raw: Option<&str>,
) -> RowResult<FacilityEnergyRow> {
    let facility_ref = normalize_facility_ref(facility_ref)?;
    let metric = normalize_energy_metric(metric)?;
    let value = parse_value(value_raw)?;
    let value = validate_energy_value(value, &metric)?;
    let unit = normalize_energy_unit(&metric, unit_raw)?;
    let period_year = parse_period_year_required(period_year_raw)?;
    let provenance = normalize_energy_provenance(provenance_raw)?;
    let source_url = normalize_source_url(source_url_raw)?;
    Ok(FacilityEnergyRow {
        facility_ref,
        metric,
        value,
        unit,
        period_year,
        provenance,
        source_url,
    })
}

fn validate_energy_row(row: &FacilityEnergyRow) -> RowResult<FacilityEnergyRow> {
    let facility_ref = normalize_facility_ref(&row.facility_ref)?;
    let metric = normalize_energy_metric(&row.metric)?;
    let value = validate_energy_value(row.value, &metric)?;
    let unit = normalize_energy_unit(&metric, &row.unit)?;
    let year = i32::from(row.period_year);
    if !(MIN_PERIOD_YEAR..=MAX_PERIOD_YEAR).contains(&year) {
        return Err((
            "invalid_period_year",
            "period_year must be an integer between 2000 and 2100",
        ));
    }
    let provenance = normalize_energy_provenance(&row.provenance)?;
    let source_url = normalize_source_url(row.source_url.as_deref())?;
    Ok(FacilityEnergyRow {
        facility_ref,
        metric,
        value,
        unit,
        period_year: row.period_year,
        provenance,
        source_url,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_context_row(
    facility_ref: &str,
    context_type_raw: &str,
    value_raw: &str,
    unit_raw: &str,
    period_year_raw: Option<&str>,
    provenance_raw: &str,
) -> RowResult<FacilityContextRow> {
    let facility_ref = normalize_facility_ref(facility_ref)?;
    let context_type = normalize_context_type(context_type_raw)?;
    let value = parse_value(value_raw)?;
    let value = validate_context_value(value)?;
    let unit = normalize_context_unit(&context_type, unit_raw)?;
    let period_year = match period_year_raw {
        Some(raw) => parse_period_year_optional(raw)?,
        None => None,
    };
    let provenance = normalize_context_provenance(provenance_raw)?;
    Ok(FacilityContextRow {
        facility_ref,
        context_type,
        value,
        unit,
        period_year,
        provenance,
    })
}

fn validate_context_row(row: &FacilityContextRow) -> RowResult<FacilityContextRow> {
    let facility_ref = normalize_facility_ref(&row.facility_ref)?;
    let context_type = normalize_context_type(&row.context_type)?;
    let value = validate_context_value(row.value)?;
    let unit = normalize_context_unit(&context_type, &row.unit)?;
    let period_year = match row.period_year {
        Some(year) => {
            let year_i32 = i32::from(year);
            if !(MIN_PERIOD_YEAR..=MAX_PERIOD_YEAR).contains(&year_i32) {
                return Err((
                    "invalid_period_year",
                    "period_year must be an integer between 2000 and 2100",
                ));
            }
            Some(year)
        }
        None => None,
    };
    let provenance = normalize_context_provenance(&row.provenance)?;
    Ok(FacilityContextRow {
        facility_ref,
        context_type,
        value,
        unit,
        period_year,
        provenance,
    })
}

fn build_grid_row(
    facility_ref: &str,
    distance_raw: &str,
    max_voltage_raw: Option<&str>,
    period_year_raw: Option<&str>,
) -> RowResult<FacilityContextRow> {
    let facility_ref = normalize_facility_ref(facility_ref)?;
    let value = parse_nonnegative_number(
        distance_raw,
        "distance_km must be a finite non-negative number",
    )?;
    validate_max_voltage(max_voltage_raw)?;
    let period_year = match period_year_raw {
        Some(raw) => parse_period_year_optional(raw)?,
        None => None,
    };
    Ok(FacilityContextRow {
        facility_ref,
        context_type: "GRID_PROXIMITY".to_string(),
        value,
        unit: "km".to_string(),
        period_year,
        provenance: "DERIVED".to_string(),
    })
}

fn build_power_plant_row(
    facility_ref: &str,
    distance_raw: &str,
    period_year_raw: Option<&str>,
) -> RowResult<FacilityContextRow> {
    let facility_ref = normalize_facility_ref(facility_ref)?;
    let value = parse_nonnegative_number(
        distance_raw,
        "distance_km must be a finite non-negative number",
    )?;
    let period_year = match period_year_raw {
        Some(raw) => match parse_period_year_optional(raw)? {
            Some(year) => Some(year),
            None => Some(DEFAULT_POWER_PLANT_YEAR),
        },
        None => Some(DEFAULT_POWER_PLANT_YEAR),
    };
    Ok(FacilityContextRow {
        facility_ref,
        context_type: "POWER_PLANT_PROXIMITY".to_string(),
        value,
        unit: "km".to_string(),
        period_year,
        provenance: "DERIVED".to_string(),
    })
}

fn apply_kind_to_context_row(
    kind: FacilityContextKind,
    row: &FacilityContextRow,
) -> RowResult<FacilityContextRow> {
    let row = validate_context_row(row)?;
    let expected = kind
        .context_type()
        .ok_or(("invalid_kind", "context kind is required"))?;
    if row.context_type != expected {
        return Err((
            "context_type_mismatch",
            "context_type does not match the selected kind",
        ));
    }
    if matches!(
        kind,
        FacilityContextKind::Grid | FacilityContextKind::PowerPlant
    ) && row.provenance != "DERIVED"
    {
        return Err((
            "invalid_provenance",
            "grid and power-plant context require DERIVED provenance",
        ));
    }
    let period_year = if kind == FacilityContextKind::PowerPlant && row.period_year.is_none() {
        Some(DEFAULT_POWER_PLANT_YEAR)
    } else {
        row.period_year
    };
    Ok(FacilityContextRow { period_year, ..row })
}

struct CsvHeaderSpec<'a> {
    allowed: &'a [&'a str],
    required: &'a [&'a str],
    label: &'a str,
}

fn parse_csv_columns(
    header: &csv::StringRecord,
    spec: &CsvHeaderSpec<'_>,
) -> Result<HashMap<String, usize>> {
    let mut columns = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = normalized_field(field);
        if name.is_empty() {
            bail!("unexpected_column: CSV header contains an empty column name");
        }
        if is_forbidden_private_field(&name) {
            bail!("forbidden_pii_field: CSV input contains a forbidden column");
        }
        if !spec.allowed.contains(&name.as_str()) {
            bail!(
                "unexpected_column: CSV header contains a column outside the {} contract",
                spec.label
            );
        }
        if columns.insert(name, index).is_some() {
            bail!("duplicate_column: CSV header contains duplicate columns");
        }
    }
    for required in spec.required {
        if !columns.contains_key(*required) {
            bail!("missing_csv_column: {required}");
        }
    }
    Ok(columns)
}

fn read_csv_records(
    bytes: &[u8],
    spec: &CsvHeaderSpec<'_>,
) -> Result<(HashMap<String, usize>, usize, Vec<CsvRecordResult>)> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(false)
        .from_reader(bytes);
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("invalid_csv_header: malformed {} CSV header", spec.label),
        None => bail!("empty_csv_input: {} CSV input is empty", spec.label),
    };
    let header_len = header.len();
    let columns = parse_csv_columns(&header, spec)?;
    let rows = records.map(|record| record.map_err(|_| ())).collect();
    Ok((columns, header_len, rows))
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

fn optional_csv_field<'a>(
    record: &'a csv::StringRecord,
    columns: &HashMap<String, usize>,
    name: &str,
) -> Option<&'a str> {
    columns.get(name).and_then(|index| record.get(*index))
}

pub fn parse_energy_csv(bytes: &[u8]) -> Result<(Vec<FacilityEnergyRow>, Vec<ImportIssue>)> {
    let spec = CsvHeaderSpec {
        allowed: &ENERGY_CSV_COLUMNS,
        required: &ENERGY_CSV_COLUMNS,
        label: "energy",
    };
    let (columns, header_len, records) = read_csv_records(bytes, &spec)?;
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, record) in records.into_iter().enumerate() {
        let row_number = index + 2;
        let record = match record {
            Ok(record) => record,
            Err(()) => {
                issues.push(issue(
                    Some(row_number),
                    "invalid_csv_row",
                    "malformed energy CSV row",
                ));
                continue;
            }
        };
        if record.len() != header_len {
            issues.push(issue(
                Some(row_number),
                "invalid_csv_row",
                "CSV row must contain exactly the contract columns",
            ));
            continue;
        }
        match build_energy_row(
            csv_field(&record, &columns, "facility_ref"),
            csv_field(&record, &columns, "metric"),
            csv_field(&record, &columns, "value"),
            csv_field(&record, &columns, "unit"),
            csv_field(&record, &columns, "period_year"),
            csv_field(&record, &columns, "provenance"),
            Some(csv_field(&record, &columns, "source_url")),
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

fn json_rows(bytes: &[u8], label: &str) -> Result<Vec<Value>> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!("invalid_facility_context_json: {label} input is not valid JSON"))?;
    let root = value
        .as_object()
        .ok_or_else(|| anyhow!("invalid_facility_context_json: {label} root must be an object"))?;
    let mut rows_value: Option<&Value> = None;
    let mut seen = HashSet::new();
    for (key, value) in root {
        let name = normalized_field(key);
        if is_forbidden_private_field(&name) {
            bail!("forbidden_pii_field: JSON input contains a forbidden field");
        }
        if name != "rows" {
            bail!("unexpected_field: JSON root contains a field outside the contract");
        }
        if !seen.insert(name) {
            bail!("duplicate_field: JSON root contains duplicate fields");
        }
        rows_value = Some(value);
    }
    let rows = rows_value
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("invalid_facility_context_json: {label} rows must be an array"))?;
    Ok(rows.clone())
}

fn json_row_fields<'a>(
    value: &'a Value,
    allowed: &[&str],
    label: &str,
) -> Result<Option<HashMap<String, &'a Value>>> {
    let Some(object) = value.as_object() else {
        return Ok(None);
    };
    let mut fields: HashMap<String, &Value> = HashMap::new();
    for (key, value) in object {
        let name = normalized_field(key);
        if is_forbidden_private_field(&name) {
            bail!("forbidden_pii_field: JSON input contains a forbidden field");
        }
        if !allowed.contains(&name.as_str()) {
            bail!("unexpected_field: {label} row contains a field outside the contract");
        }
        if fields.insert(name, value).is_some() {
            bail!("duplicate_field: {label} row contains duplicate fields");
        }
    }
    Ok(Some(fields))
}

fn required_json_field(fields: &HashMap<String, &Value>, key: &str) -> RowResult<String> {
    fields
        .get(key)
        .and_then(|value| json_scalar_to_string(value))
        .ok_or((
            "invalid_row",
            "row is missing a required field or has an invalid type",
        ))
}

fn parse_energy_json_row(value: &Value) -> Result<RowResult<FacilityEnergyRow>> {
    let Some(fields) = json_row_fields(value, &ENERGY_CSV_COLUMNS, "energy")? else {
        return Ok(Err(("invalid_row", "energy row must be a JSON object")));
    };
    let parsed = (|| -> RowResult<FacilityEnergyRow> {
        let facility_ref = required_json_field(&fields, "facility_ref")?;
        let metric = required_json_field(&fields, "metric")?;
        let value = required_json_field(&fields, "value")?;
        let unit = required_json_field(&fields, "unit")?;
        let period_year = required_json_field(&fields, "period_year")?;
        let provenance = required_json_field(&fields, "provenance")?;
        let source_url = match fields.get("source_url") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.clone()),
            Some(Value::Number(number)) => Some(number.to_string()),
            Some(_) => {
                return Err((
                    "invalid_source_url",
                    "source_url must be an http(s) URL or null",
                ));
            }
        };
        build_energy_row(
            &facility_ref,
            &metric,
            &value,
            &unit,
            &period_year,
            &provenance,
            source_url.as_deref(),
        )
    })();
    Ok(parsed)
}

pub fn parse_energy_json(bytes: &[u8]) -> Result<(Vec<FacilityEnergyRow>, Vec<ImportIssue>)> {
    let rows = json_rows(bytes, "energy")?;
    let mut parsed_rows = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in rows.iter().enumerate() {
        let row_number = index + 1;
        match parse_energy_json_row(value)? {
            Ok(row) => parsed_rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((parsed_rows, issues))
}

pub fn parse_context_csv(bytes: &[u8]) -> Result<(Vec<FacilityContextRow>, Vec<ImportIssue>)> {
    let spec = CsvHeaderSpec {
        allowed: &CONTEXT_CSV_COLUMNS,
        required: &CONTEXT_CSV_COLUMNS,
        label: "context",
    };
    let (columns, header_len, records) = read_csv_records(bytes, &spec)?;
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, record) in records.into_iter().enumerate() {
        let row_number = index + 2;
        let record = match record {
            Ok(record) => record,
            Err(()) => {
                issues.push(issue(
                    Some(row_number),
                    "invalid_csv_row",
                    "malformed context CSV row",
                ));
                continue;
            }
        };
        if record.len() != header_len {
            issues.push(issue(
                Some(row_number),
                "invalid_csv_row",
                "CSV row must contain exactly the contract columns",
            ));
            continue;
        }
        match build_context_row(
            csv_field(&record, &columns, "facility_ref"),
            csv_field(&record, &columns, "context_type"),
            csv_field(&record, &columns, "value"),
            csv_field(&record, &columns, "unit"),
            Some(csv_field(&record, &columns, "period_year")),
            csv_field(&record, &columns, "provenance"),
        ) {
            Ok(row) => rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((rows, issues))
}

fn parse_context_json_row(value: &Value) -> Result<RowResult<FacilityContextRow>> {
    let Some(fields) = json_row_fields(value, &CONTEXT_CSV_COLUMNS, "context")? else {
        return Ok(Err(("invalid_row", "context row must be a JSON object")));
    };
    let parsed = (|| -> RowResult<FacilityContextRow> {
        let facility_ref = required_json_field(&fields, "facility_ref")?;
        let context_type = required_json_field(&fields, "context_type")?;
        let value = required_json_field(&fields, "value")?;
        let unit = required_json_field(&fields, "unit")?;
        let period_year = match fields.get("period_year") {
            None | Some(Value::Null) => None,
            Some(field) => Some(json_scalar_to_string(field).ok_or((
                "invalid_period_year",
                "period_year must be an integer between 2000 and 2100",
            ))?),
        };
        let provenance = required_json_field(&fields, "provenance")?;
        build_context_row(
            &facility_ref,
            &context_type,
            &value,
            &unit,
            period_year.as_deref(),
            &provenance,
        )
    })();
    Ok(parsed)
}

pub fn parse_context_json(bytes: &[u8]) -> Result<(Vec<FacilityContextRow>, Vec<ImportIssue>)> {
    let rows = json_rows(bytes, "context")?;
    let mut parsed_rows = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in rows.iter().enumerate() {
        let row_number = index + 1;
        match parse_context_json_row(value)? {
            Ok(row) => parsed_rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((parsed_rows, issues))
}

pub fn parse_grid_csv(bytes: &[u8]) -> Result<(Vec<FacilityContextRow>, Vec<ImportIssue>)> {
    let spec = CsvHeaderSpec {
        allowed: &GRID_CSV_COLUMNS,
        required: &GRID_REQUIRED_COLUMNS,
        label: "grid",
    };
    let (columns, header_len, records) = read_csv_records(bytes, &spec)?;
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, record) in records.into_iter().enumerate() {
        let row_number = index + 2;
        let record = match record {
            Ok(record) => record,
            Err(()) => {
                issues.push(issue(
                    Some(row_number),
                    "invalid_csv_row",
                    "malformed grid CSV row",
                ));
                continue;
            }
        };
        if record.len() != header_len {
            issues.push(issue(
                Some(row_number),
                "invalid_csv_row",
                "CSV row must contain exactly the contract columns",
            ));
            continue;
        }
        match build_grid_row(
            csv_field(&record, &columns, "facility_ref"),
            csv_field(&record, &columns, "distance_km"),
            optional_csv_field(&record, &columns, "max_voltage_kv"),
            optional_csv_field(&record, &columns, "period_year"),
        ) {
            Ok(row) => rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((rows, issues))
}

fn parse_grid_json_row(value: &Value) -> Result<RowResult<FacilityContextRow>> {
    let Some(fields) = json_row_fields(value, &GRID_JSON_COLUMNS, "grid")? else {
        return Ok(Err(("invalid_row", "grid row must be a JSON object")));
    };
    let parsed = (|| -> RowResult<FacilityContextRow> {
        let facility_ref = required_json_field(&fields, "facility_ref")?;
        let distance = required_json_field(&fields, "distance_km")?;
        let max_voltage = match fields.get("max_voltage_kv") {
            None | Some(Value::Null) => None,
            Some(field) => Some(json_scalar_to_string(field).ok_or((
                "invalid_max_voltage",
                "max_voltage_kv must be a finite non-negative number",
            ))?),
        };
        let period_year = match fields.get("period_year") {
            None | Some(Value::Null) => None,
            Some(field) => Some(json_scalar_to_string(field).ok_or((
                "invalid_period_year",
                "period_year must be an integer between 2000 and 2100",
            ))?),
        };
        build_grid_row(
            &facility_ref,
            &distance,
            max_voltage.as_deref(),
            period_year.as_deref(),
        )
    })();
    Ok(parsed)
}

pub fn parse_grid_json(bytes: &[u8]) -> Result<(Vec<FacilityContextRow>, Vec<ImportIssue>)> {
    let rows = json_rows(bytes, "grid")?;
    let mut parsed_rows = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in rows.iter().enumerate() {
        let row_number = index + 1;
        match parse_grid_json_row(value)? {
            Ok(row) => parsed_rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((parsed_rows, issues))
}

pub fn parse_power_plant_csv(bytes: &[u8]) -> Result<(Vec<FacilityContextRow>, Vec<ImportIssue>)> {
    let spec = CsvHeaderSpec {
        allowed: &POWER_PLANT_CSV_COLUMNS,
        required: &POWER_PLANT_REQUIRED_COLUMNS,
        label: "power-plant",
    };
    let (columns, header_len, records) = read_csv_records(bytes, &spec)?;
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, record) in records.into_iter().enumerate() {
        let row_number = index + 2;
        let record = match record {
            Ok(record) => record,
            Err(()) => {
                issues.push(issue(
                    Some(row_number),
                    "invalid_csv_row",
                    "malformed power-plant CSV row",
                ));
                continue;
            }
        };
        if record.len() != header_len {
            issues.push(issue(
                Some(row_number),
                "invalid_csv_row",
                "CSV row must contain exactly the contract columns",
            ));
            continue;
        }
        match build_power_plant_row(
            csv_field(&record, &columns, "facility_ref"),
            csv_field(&record, &columns, "distance_km"),
            optional_csv_field(&record, &columns, "period_year"),
        ) {
            Ok(row) => rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((rows, issues))
}

fn parse_power_plant_json_row(value: &Value) -> Result<RowResult<FacilityContextRow>> {
    let Some(fields) = json_row_fields(value, &POWER_PLANT_JSON_COLUMNS, "power-plant")? else {
        return Ok(Err((
            "invalid_row",
            "power-plant row must be a JSON object",
        )));
    };
    let parsed = (|| -> RowResult<FacilityContextRow> {
        let facility_ref = required_json_field(&fields, "facility_ref")?;
        let distance = required_json_field(&fields, "distance_km")?;
        let period_year = match fields.get("period_year") {
            None | Some(Value::Null) => None,
            Some(field) => Some(json_scalar_to_string(field).ok_or((
                "invalid_period_year",
                "period_year must be an integer between 2000 and 2100",
            ))?),
        };
        build_power_plant_row(&facility_ref, &distance, period_year.as_deref())
    })();
    Ok(parsed)
}

pub fn parse_power_plant_json(bytes: &[u8]) -> Result<(Vec<FacilityContextRow>, Vec<ImportIssue>)> {
    let rows = json_rows(bytes, "power-plant")?;
    let mut parsed_rows = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in rows.iter().enumerate() {
        let row_number = index + 1;
        match parse_power_plant_json_row(value)? {
            Ok(row) => parsed_rows.push(row),
            Err((code, message)) => issues.push(issue(Some(row_number), code, message)),
        }
    }
    Ok((parsed_rows, issues))
}

fn csv_header_has_column(bytes: &[u8], column: &str) -> bool {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let Some(Ok(header)) = reader.records().next() else {
        return false;
    };
    header.iter().any(|field| normalized_field(field) == column)
}

fn json_rows_have_column(bytes: &[u8], column: &str) -> bool {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    let Some(root) = value.as_object() else {
        return false;
    };
    let rows = root
        .iter()
        .find(|(key, _)| normalized_field(key) == "rows")
        .and_then(|(_, value)| value.as_array());
    rows.is_some_and(|rows| {
        rows.iter()
            .filter_map(Value::as_object)
            .any(|object| object.keys().any(|key| normalized_field(key) == column))
    })
}

fn context_uses_dedicated_fields(format: FacilityContextFormat, bytes: &[u8]) -> bool {
    match format {
        FacilityContextFormat::Csv => csv_header_has_column(bytes, "distance_km"),
        FacilityContextFormat::Json => json_rows_have_column(bytes, "distance_km"),
    }
}

fn parse_energy_input(
    format: FacilityContextFormat,
    bytes: &[u8],
) -> Result<(Vec<FacilityEnergyRow>, Vec<ImportIssue>)> {
    match format {
        FacilityContextFormat::Csv => parse_energy_csv(bytes),
        FacilityContextFormat::Json => parse_energy_json(bytes),
    }
}

fn parse_context_input(
    kind: FacilityContextKind,
    format: FacilityContextFormat,
    bytes: &[u8],
) -> Result<(Vec<FacilityContextRow>, Vec<ImportIssue>)> {
    match kind {
        FacilityContextKind::Energy => bail!("kind energy must use the energy parser"),
        FacilityContextKind::Grid if context_uses_dedicated_fields(format, bytes) => match format {
            FacilityContextFormat::Csv => parse_grid_csv(bytes),
            FacilityContextFormat::Json => parse_grid_json(bytes),
        },
        FacilityContextKind::PowerPlant if context_uses_dedicated_fields(format, bytes) => {
            match format {
                FacilityContextFormat::Csv => parse_power_plant_csv(bytes),
                FacilityContextFormat::Json => parse_power_plant_json(bytes),
            }
        }
        _ => match format {
            FacilityContextFormat::Csv => parse_context_csv(bytes),
            FacilityContextFormat::Json => parse_context_json(bytes),
        },
    }
}

pub fn parse_facility_context_input(
    kind: FacilityContextKind,
    format: FacilityContextFormat,
    bytes: &[u8],
) -> Result<ParsedFacilityContextRows> {
    if kind == FacilityContextKind::Energy {
        let (rows, issues) = parse_energy_input(format, bytes)?;
        Ok(ParsedFacilityContextRows::Energy(rows, issues))
    } else {
        let (rows, issues) = parse_context_input(kind, format, bytes)?;
        Ok(ParsedFacilityContextRows::Context(rows, issues))
    }
}

pub async fn check_facility_context_source_gate(
    pool: &PgPool,
    source_key: &str,
) -> Result<SourceGateState> {
    check_source_gate_state(pool, source_key).await
}

pub fn validate_kind_source(kind: FacilityContextKind, source_key: &str) -> Result<()> {
    if let Some(expected) = kind.expected_source()
        && source_key != expected
    {
        bail!(
            "source does not match kind: {} requires {}",
            kind.as_str(),
            expected
        );
    }
    Ok(())
}

/// Validates that the source exists and is approved+enabled (+consent when
/// required). Per the facility energy/context contract the gate applies to
/// writes and dry runs alike whenever a database is available.
pub async fn check_facility_context_import_source(
    pool: &PgPool,
    kind: FacilityContextKind,
    source_key: &str,
) -> Result<SourceGateState> {
    let gate = check_facility_context_source_gate(pool, source_key).await?;
    if gate == SourceGateState::Missing {
        bail!("source not found: {source_key}");
    }
    if gate != SourceGateState::Approved {
        bail!("source gate blocked: {source_key}");
    }
    validate_kind_source(kind, source_key)?;
    Ok(gate)
}

enum FacilityResolution {
    Found(i64),
    Unresolved,
    Ambiguous,
}

async fn resolve_facility(
    conn: &mut PgConnection,
    facility_ref: &str,
) -> Result<FacilityResolution> {
    let trimmed = facility_ref.trim();
    if trimmed.is_empty() {
        return Ok(FacilityResolution::Unresolved);
    }
    if let Ok(id) = trimmed.parse::<i64>() {
        if id <= 0 {
            return Ok(FacilityResolution::Unresolved);
        }
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM network_facilities WHERE id = $1 AND active
             )",
        )
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
        return Ok(if active {
            FacilityResolution::Found(id)
        } else {
            FacilityResolution::Unresolved
        });
    }
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM network_facilities
         WHERE external_id = $1 AND active
         ORDER BY id
         LIMIT 2",
    )
    .bind(trimmed)
    .fetch_all(&mut *conn)
    .await?;
    match ids.as_slice() {
        [] => Ok(FacilityResolution::Unresolved),
        [id] => Ok(FacilityResolution::Found(*id)),
        _ => Ok(FacilityResolution::Ambiguous),
    }
}

fn issues_details(issues: &[ImportIssue]) -> String {
    if issues.is_empty() {
        return "no rows".to_string();
    }
    issues
        .iter()
        .map(|issue| format!("{}: {}", issue.code, issue.message))
        .collect::<Vec<_>>()
        .join("; ")
}

async fn audit_import_run(
    tx: &mut PgConnection,
    options: &FacilityContextImportOptions<'_>,
    file_sha256: &str,
    record_counts: &Value,
    run_started_at: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, $2, $3, $4, $5::char(64), $6, 'SUCCEEDED', $7,
                 GREATEST(clock_timestamp(), $7))",
    )
    .bind(options.source_key)
    .bind(options.kind.import_kind())
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(file_sha256)
    .bind(record_counts)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

pub async fn import_energy(
    pool: &PgPool,
    options: FacilityContextImportOptions<'_>,
    bytes: &[u8],
) -> Result<ImportSummary> {
    if options.kind != FacilityContextKind::Energy {
        bail!("kind energy is required for import_energy");
    }
    if options.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    check_facility_context_import_source(pool, options.kind, options.source_key).await?;
    let (rows, mut issues) = parse_energy_input(options.format, bytes)?;

    let mut tx = pool.begin().await?;
    let mut accepted_rows: Vec<(i64, FacilityEnergyRow)> = Vec::new();
    let mut seen: HashSet<(String, i64, String, i16)> = HashSet::new();
    let mut skipped = 0_usize;
    for (index, row) in rows.iter().enumerate() {
        let row_number = index + 1;
        let normalized = match validate_energy_row(row) {
            Ok(row) => row,
            Err((code, message)) => {
                issues.push(issue(Some(row_number), code, message));
                continue;
            }
        };
        let facility_id = match resolve_facility(&mut tx, &normalized.facility_ref).await? {
            FacilityResolution::Found(id) => id,
            FacilityResolution::Unresolved => {
                issues.push(issue(
                    Some(row_number),
                    "unresolved_facility",
                    "facility_ref does not resolve to an active facility",
                ));
                continue;
            }
            FacilityResolution::Ambiguous => {
                issues.push(issue(
                    Some(row_number),
                    "ambiguous_facility",
                    "facility_ref matches multiple active facilities",
                ));
                continue;
            }
        };
        let key = (
            options.source_key.to_string(),
            facility_id,
            normalized.metric.clone(),
            normalized.period_year,
        );
        if !seen.insert(key) {
            skipped += 1;
            continue;
        }
        accepted_rows.push((facility_id, normalized));
    }

    let accepted = accepted_rows.len();
    let rejected = issues.len();
    if accepted == 0 {
        let _ = tx.rollback().await;
        bail!(
            "energy import has no accepted rows: {}",
            issues_details(&issues)
        );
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
                 (SELECT max(fetched_at) FROM network_facility_energy
                  WHERE source_key = $1),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(options.source_key)
    .fetch_one(&mut *tx)
    .await?;

    for (facility_id, row) in &accepted_rows {
        sqlx::query(
            "INSERT INTO network_facility_energy
                 (facility_id, source_key, metric, value, unit, period_year,
                  provenance, source_url, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true)
             ON CONFLICT ON CONSTRAINT network_facility_energy_source_uq DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 provenance = EXCLUDED.provenance,
                 source_url = EXCLUDED.source_url,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(facility_id)
        .bind(options.source_key)
        .bind(&row.metric)
        .bind(row.value)
        .bind(&row.unit)
        .bind(row.period_year)
        .bind(&row.provenance)
        .bind(row.source_url.as_deref())
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }

    let deactivated = sqlx::query(
        "UPDATE network_facility_energy
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(options.source_key)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?
    .rows_affected() as usize;
    summary.deactivated = deactivated;

    let record_counts = json!({
        "accepted": summary.accepted,
        "rejected": summary.rejected,
        "skipped": summary.skipped,
        "deactivated": summary.deactivated,
    });
    let file_sha256 = sha256_hex(bytes);
    audit_import_run(
        &mut tx,
        &options,
        &file_sha256,
        &record_counts,
        run_started_at,
    )
    .await?;
    tx.commit().await?;
    Ok(summary)
}

pub async fn import_context(
    pool: &PgPool,
    options: FacilityContextImportOptions<'_>,
    bytes: &[u8],
) -> Result<ImportSummary> {
    if options.kind == FacilityContextKind::Energy {
        bail!("kind energy must use import_energy");
    }
    if options.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    check_facility_context_import_source(pool, options.kind, options.source_key).await?;
    let context_type = options
        .kind
        .context_type()
        .ok_or_else(|| anyhow!("context kind is required"))?;
    let (rows, mut issues) = parse_context_input(options.kind, options.format, bytes)?;

    let mut tx = pool.begin().await?;
    let mut accepted_rows: Vec<(i64, FacilityContextRow)> = Vec::new();
    let mut seen: HashSet<(String, i64, String, Option<i16>)> = HashSet::new();
    let mut skipped = 0_usize;
    for (index, row) in rows.iter().enumerate() {
        let row_number = index + 1;
        let normalized = match apply_kind_to_context_row(options.kind, row) {
            Ok(row) => row,
            Err((code, message)) => {
                issues.push(issue(Some(row_number), code, message));
                continue;
            }
        };
        let facility_id = match resolve_facility(&mut tx, &normalized.facility_ref).await? {
            FacilityResolution::Found(id) => id,
            FacilityResolution::Unresolved => {
                issues.push(issue(
                    Some(row_number),
                    "unresolved_facility",
                    "facility_ref does not resolve to an active facility",
                ));
                continue;
            }
            FacilityResolution::Ambiguous => {
                issues.push(issue(
                    Some(row_number),
                    "ambiguous_facility",
                    "facility_ref matches multiple active facilities",
                ));
                continue;
            }
        };
        let key = (
            options.source_key.to_string(),
            facility_id,
            normalized.context_type.clone(),
            normalized.period_year,
        );
        if !seen.insert(key) {
            skipped += 1;
            continue;
        }
        accepted_rows.push((facility_id, normalized));
    }

    let accepted = accepted_rows.len();
    let rejected = issues.len();
    if accepted == 0 {
        let _ = tx.rollback().await;
        bail!(
            "facility context import has no accepted rows: {}",
            issues_details(&issues)
        );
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
                 (SELECT max(fetched_at) FROM network_facility_context
                  WHERE source_key = $1 AND context_type = $2),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(options.source_key)
    .bind(context_type)
    .fetch_one(&mut *tx)
    .await?;

    for (facility_id, row) in &accepted_rows {
        sqlx::query(
            "INSERT INTO network_facility_context
                 (facility_id, source_key, context_type, value, unit,
                  period_year, provenance, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, true)
             ON CONFLICT ON CONSTRAINT network_facility_context_uq DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 provenance = EXCLUDED.provenance,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(facility_id)
        .bind(options.source_key)
        .bind(&row.context_type)
        .bind(row.value)
        .bind(&row.unit)
        .bind(row.period_year)
        .bind(&row.provenance)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }

    let deactivated = sqlx::query(
        "UPDATE network_facility_context
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND context_type = $2
           AND active AND fetched_at < $3",
    )
    .bind(options.source_key)
    .bind(context_type)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?
    .rows_affected() as usize;
    summary.deactivated = deactivated;

    let record_counts = json!({
        "accepted": summary.accepted,
        "rejected": summary.rejected,
        "skipped": summary.skipped,
        "deactivated": summary.deactivated,
    });
    let file_sha256 = sha256_hex(bytes);
    audit_import_run(
        &mut tx,
        &options,
        &file_sha256,
        &record_counts,
        run_started_at,
    )
    .await?;
    tx.commit().await?;
    Ok(summary)
}

pub async fn import_facility_context(
    pool: &PgPool,
    options: FacilityContextImportOptions<'_>,
    bytes: &[u8],
) -> Result<ImportSummary> {
    if options.kind == FacilityContextKind::Energy {
        import_energy(pool, options, bytes).await
    } else {
        import_context(pool, options, bytes).await
    }
}
