//! Offline import of aggregated country coverage indicators.
//!
//! The CLI reads local CSV/JSON files and optional licensed LAU/municipality
//! boundary GeoJSON, validates them against the source gate and privacy
//! contract, and writes only aggregate units/stats plus a `COVERAGE` audit row.
//! No HTTP is performed. Files containing forbidden PII/postcode/address/contact
//! or raw columns are rejected with `forbidden_pii_field` without echoing values.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::Serialize;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

pub use crate::network_refs::{ImportIssue, ImportSummary};
pub use crate::network_sources::SourceGateState;
use crate::network_sources::check_source_gate_state;

const MIN_PERIOD_YEAR: i32 = 2015;
const MAX_PERIOD_YEAR: i32 = 2100;
const MAX_UNIT_CODE_CHARS: usize = 100;
const MAX_UNIT_NAME_CHARS: usize = 200;
const DEFAULT_GEOGRAPHY_TYPE: &str = "PREMISES";

const CSV_COLUMNS: [&str; 9] = [
    "unit_code",
    "unit_name",
    "level",
    "technology",
    "metric",
    "value",
    "unit",
    "period_date",
    "geography_type",
];

const LEVELS: [&str; 4] = ["COUNTRY", "NUTS", "LAU", "MUNICIPALITY"];
const TECHNOLOGIES: [&str; 11] = [
    "FIXED", "FTTH", "FTTC", "DSL", "HFC", "FWA", "4G", "5G", "5G_SA", "VHCN", "GIGABIT",
];
const METRICS: [&str; 6] = [
    "COVERAGE_PCT",
    "PREMISES_COVERED",
    "PREMISES_TOTAL",
    "TAKEUP_PCT",
    "MAX_DOWNLOAD_MBPS",
    "MEDIAN_DOWNLOAD_MBPS",
];
const GEOGRAPHY_TYPES: [&str; 3] = ["PREMISES", "OUTDOOR", "INDOOR"];

type RowResult<T> = std::result::Result<T, (&'static str, &'static str)>;
type CsvRecordResult = std::result::Result<csv::StringRecord, ()>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum CoverageFormat {
    #[value(name = "csv")]
    Csv,
    #[value(name = "json")]
    Json,
}

#[derive(Debug, Clone, Copy)]
pub struct CoverageImportOptions<'a> {
    pub source_key: &'a str,
    pub format: CoverageFormat,
    pub areas_geojson: Option<&'a Path>,
    pub dataset_name: &'a str,
    pub dataset_version: Option<&'a str>,
    pub dry_run: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CoverageStatRow {
    pub unit_code: String,
    pub unit_name: String,
    pub level: String,
    pub technology: String,
    pub metric: String,
    pub value: f64,
    pub unit: String,
    pub period_date: NaiveDate,
    pub geography_type: String,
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
    name.trim().to_ascii_lowercase()
}

fn is_forbidden_pii_field(name: &str) -> bool {
    let lower = normalized_field(name);
    lower == "postcode"
        || lower.starts_with("postcode")
        || lower == "address"
        || lower.starts_with("address")
        || matches!(lower.as_str(), "latitude" | "longitude" | "lat" | "lon")
        || lower.contains("email")
        || lower.contains("phone")
        || lower.contains("contact")
        || lower == "raw"
        || lower.starts_with("raw_")
        || lower.ends_with("_raw")
        || lower.starts_with("operator_customer")
        || lower == "customer"
        || lower.starts_with("customer_")
}

fn normalize_unit_code(raw: &str) -> RowResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_UNIT_CODE_CHARS {
        return Err((
            "invalid_unit_code",
            "unit_code must be 1-100 non-blank characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_unit_name(raw: &str) -> RowResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_UNIT_NAME_CHARS {
        return Err((
            "invalid_unit_name",
            "unit_name must be 1-200 non-blank characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_level(raw: &str) -> RowResult<String> {
    let value = raw.trim().to_ascii_uppercase();
    if !LEVELS.contains(&value.as_str()) {
        return Err((
            "invalid_level",
            "level must be COUNTRY, NUTS, LAU, or MUNICIPALITY",
        ));
    }
    Ok(value)
}

fn normalize_technology(raw: &str) -> RowResult<String> {
    let value = raw.trim().to_ascii_uppercase();
    if !TECHNOLOGIES.contains(&value.as_str()) {
        return Err((
            "invalid_technology",
            "technology must be an allowlisted coverage technology",
        ));
    }
    Ok(value)
}

fn normalize_metric(raw: &str) -> RowResult<String> {
    let value = raw.trim().to_ascii_uppercase();
    if !METRICS.contains(&value.as_str()) {
        return Err((
            "invalid_metric",
            "metric must be an allowlisted coverage metric",
        ));
    }
    Ok(value)
}

fn metric_expected_unit(metric: &str) -> &'static str {
    match metric {
        "COVERAGE_PCT" | "TAKEUP_PCT" => "percent",
        "PREMISES_COVERED" | "PREMISES_TOTAL" => "premises",
        "MAX_DOWNLOAD_MBPS" | "MEDIAN_DOWNLOAD_MBPS" => "Mbps",
        _ => "",
    }
}

fn normalize_unit(raw: &str, metric: &str) -> RowResult<String> {
    let canonical = match raw.trim().to_ascii_lowercase().as_str() {
        "percent" => "percent",
        "premises" => "premises",
        "mbps" => "Mbps",
        _ => {
            return Err((
                "invalid_unit",
                "unit must be percent, premises, or Mbps for the metric",
            ));
        }
    };
    if canonical != metric_expected_unit(metric) {
        return Err((
            "invalid_unit",
            "unit must match the metric (percent, premises, or Mbps)",
        ));
    }
    Ok(canonical.to_string())
}

fn validate_value(value: f64, metric: &str) -> RowResult<()> {
    if !value.is_finite() || value < 0.0 {
        return Err(("invalid_value", "value must be finite and non-negative"));
    }
    if matches!(metric, "COVERAGE_PCT" | "TAKEUP_PCT") && value > 100.0 {
        return Err((
            "invalid_value",
            "percent metrics must have a value between 0 and 100",
        ));
    }
    Ok(())
}

fn parse_value(raw: &str, metric: &str) -> RowResult<f64> {
    let value: f64 = raw
        .trim()
        .parse()
        .map_err(|_| ("invalid_value", "value must be a finite number"))?;
    validate_value(value, metric)?;
    Ok(value)
}

fn parse_period_date(raw: &str) -> RowResult<NaiveDate> {
    let trimmed = raw.trim();
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
        (
            "invalid_period_date",
            "period_date must be a YYYY-MM-DD date between 2015 and 2100",
        )
    })?;
    if !(MIN_PERIOD_YEAR..=MAX_PERIOD_YEAR).contains(&date.year()) {
        return Err((
            "invalid_period_date",
            "period_date must be between 2015 and 2100",
        ));
    }
    Ok(date)
}

fn normalize_geography_type(raw: &str) -> RowResult<String> {
    let value = raw.trim().to_ascii_uppercase();
    if !GEOGRAPHY_TYPES.contains(&value.as_str()) {
        return Err((
            "invalid_geography_type",
            "geography_type must be PREMISES, OUTDOOR, or INDOOR",
        ));
    }
    Ok(value)
}

#[allow(clippy::too_many_arguments)]
fn build_row(
    unit_code_raw: &str,
    unit_name_raw: &str,
    level_raw: &str,
    technology_raw: &str,
    metric_raw: &str,
    value_raw: &str,
    unit_raw: &str,
    period_date_raw: &str,
    geography_type_raw: Option<&str>,
) -> RowResult<CoverageStatRow> {
    let unit_code = normalize_unit_code(unit_code_raw)?;
    let unit_name = normalize_unit_name(unit_name_raw)?;
    let level = normalize_level(level_raw)?;
    let technology = normalize_technology(technology_raw)?;
    let metric = normalize_metric(metric_raw)?;
    let value = parse_value(value_raw, &metric)?;
    let unit = normalize_unit(unit_raw, &metric)?;
    let period_date = parse_period_date(period_date_raw)?;
    let geography_type = match geography_type_raw {
        None => DEFAULT_GEOGRAPHY_TYPE.to_string(),
        Some(raw) => normalize_geography_type(raw)?,
    };
    Ok(CoverageStatRow {
        unit_code,
        unit_name,
        level,
        technology,
        metric,
        value,
        unit,
        period_date,
        geography_type,
    })
}

fn validate_typed_row(row: &CoverageStatRow) -> RowResult<CoverageStatRow> {
    let unit_code = normalize_unit_code(&row.unit_code)?;
    let unit_name = normalize_unit_name(&row.unit_name)?;
    let level = normalize_level(&row.level)?;
    let technology = normalize_technology(&row.technology)?;
    let metric = normalize_metric(&row.metric)?;
    validate_value(row.value, &metric)?;
    let unit = normalize_unit(&row.unit, &metric)?;
    if !(MIN_PERIOD_YEAR..=MAX_PERIOD_YEAR).contains(&row.period_date.year()) {
        return Err((
            "invalid_period_date",
            "period_date must be between 2015 and 2100",
        ));
    }
    let geography_type = normalize_geography_type(&row.geography_type)?;
    Ok(CoverageStatRow {
        unit_code,
        unit_name,
        level,
        technology,
        metric,
        value: row.value,
        unit,
        period_date: row.period_date,
        geography_type,
    })
}

fn csv_columns(header: &csv::StringRecord) -> Result<HashMap<String, usize>> {
    let mut columns = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = normalized_field(field);
        if name.is_empty() {
            bail!("unexpected_column: CSV header contains an empty column name");
        }
        if is_forbidden_pii_field(&name) {
            bail!("forbidden_pii_field: CSV input contains a forbidden column");
        }
        if !CSV_COLUMNS.contains(&name.as_str()) {
            bail!("unexpected_column: CSV header contains a column outside the coverage contract");
        }
        if columns.insert(name, index).is_some() {
            bail!("duplicate_column: CSV header contains duplicate columns");
        }
    }
    for required in CSV_COLUMNS {
        if !columns.contains_key(required) {
            bail!("missing_csv_column: {required}");
        }
    }
    Ok(columns)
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

pub fn parse_coverage_csv(bytes: &[u8]) -> Result<(Vec<CoverageStatRow>, Vec<ImportIssue>)> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(false)
        .from_reader(bytes);
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("invalid_csv_header: malformed coverage CSV header"),
        None => bail!("empty_csv_input: coverage CSV input is empty"),
    };
    let columns = csv_columns(&header)?;

    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, record) in records.enumerate() {
        let row_number = index + 2;
        let record: CsvRecordResult = record.map_err(|_| ());
        let record = match record {
            Ok(record) => record,
            Err(()) => {
                issues.push(issue(
                    Some(row_number),
                    "invalid_csv_row",
                    "malformed coverage CSV row",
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
        match build_row(
            csv_field(&record, &columns, "unit_code"),
            csv_field(&record, &columns, "unit_name"),
            csv_field(&record, &columns, "level"),
            csv_field(&record, &columns, "technology"),
            csv_field(&record, &columns, "metric"),
            csv_field(&record, &columns, "value"),
            csv_field(&record, &columns, "unit"),
            csv_field(&record, &columns, "period_date"),
            Some(csv_field(&record, &columns, "geography_type")),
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

struct UniqueJson(Value);

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(UniqueJsonVisitor)
    }
}

struct UniqueJsonVisitor;

impl<'de> Visitor<'de> for UniqueJsonVisitor {
    type Value = UniqueJson;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, value: bool) -> std::result::Result<Self::Value, E> {
        Ok(UniqueJson(Value::Bool(value)))
    }

    fn visit_i64<E>(self, value: i64) -> std::result::Result<Self::Value, E> {
        Ok(UniqueJson(Value::Number(Number::from(value))))
    }

    fn visit_u64<E>(self, value: u64) -> std::result::Result<Self::Value, E> {
        Ok(UniqueJson(Value::Number(Number::from(value))))
    }

    fn visit_f64<E>(self, value: f64) -> std::result::Result<Self::Value, E>
    where
        E: de::Error,
    {
        Number::from_f64(value)
            .map(|number| UniqueJson(Value::Number(number)))
            .ok_or_else(|| E::custom("invalid JSON number"))
    }

    fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E> {
        Ok(UniqueJson(Value::String(value.to_string())))
    }

    fn visit_string<E>(self, value: String) -> std::result::Result<Self::Value, E> {
        Ok(UniqueJson(Value::String(value)))
    }

    fn visit_unit<E>(self) -> std::result::Result<Self::Value, E> {
        Ok(UniqueJson(Value::Null))
    }

    fn visit_none<E>(self) -> std::result::Result<Self::Value, E> {
        Ok(UniqueJson(Value::Null))
    }

    fn visit_seq<A>(self, mut seq: A) -> std::result::Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element::<UniqueJson>()? {
            values.push(value.0);
        }
        Ok(UniqueJson(Value::Array(values)))
    }

    fn visit_map<A>(self, mut map: A) -> std::result::Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut object = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if object.contains_key(&key) {
                return Err(de::Error::custom("duplicate_field"));
            }
            let value = map.next_value::<UniqueJson>()?;
            object.insert(key, value.0);
        }
        Ok(UniqueJson(Value::Object(object)))
    }
}

fn parse_unique_json(bytes: &[u8], invalid_code: &'static str) -> Result<Value> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let parsed = UniqueJson::deserialize(&mut deserializer).map_err(|error| {
        if error.to_string().starts_with("duplicate_field") {
            anyhow!("duplicate_field: JSON input contains duplicate fields")
        } else {
            anyhow!("{invalid_code}: input is not valid JSON")
        }
    })?;
    deserializer
        .end()
        .map_err(|_| anyhow!("{invalid_code}: input is not valid JSON"))?;
    Ok(parsed.0)
}

fn normalized_object_map(object: &Map<String, Value>) -> Result<HashMap<String, &Value>> {
    let mut map = HashMap::new();
    for (key, value) in object {
        let name = normalized_field(key);
        if is_forbidden_pii_field(&name) {
            bail!("forbidden_pii_field: JSON input contains a forbidden field");
        }
        if map.insert(name, value).is_some() {
            bail!("duplicate_field: JSON object contains duplicate fields");
        }
    }
    Ok(map)
}

fn parse_json_row(value: &Value) -> RowResult<CoverageStatRow> {
    let Some(object) = value.as_object() else {
        return Err(("invalid_row", "coverage row must be a JSON object"));
    };
    let mut map = HashMap::new();
    for (key, value) in object {
        let name = normalized_field(key);
        if is_forbidden_pii_field(&name) {
            return Err((
                "forbidden_pii_field",
                "JSON input contains a forbidden field",
            ));
        }
        if !CSV_COLUMNS.contains(&name.as_str()) {
            return Err((
                "unexpected_field",
                "coverage row contains a field outside the contract",
            ));
        }
        if map.insert(name, value).is_some() {
            return Err(("duplicate_field", "coverage row contains duplicate fields"));
        }
    }
    let scalar = |name: &str| -> Option<String> {
        map.get(name).and_then(|value| json_scalar_to_string(value))
    };
    let required = |name: &str| -> RowResult<String> {
        scalar(name).ok_or((
            "invalid_row",
            "coverage row is missing a required field or has an invalid type",
        ))
    };
    let unit_code = required("unit_code")?;
    let unit_name = required("unit_name")?;
    let level = required("level")?;
    let technology = required("technology")?;
    let metric = required("metric")?;
    let value = required("value")?;
    let unit = required("unit")?;
    let period_date = required("period_date")?;
    let geography_type = match map.get("geography_type") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.trim().to_string()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(_) => {
            return Err((
                "invalid_geography_type",
                "geography_type must be PREMISES, OUTDOOR, or INDOOR",
            ));
        }
    };
    build_row(
        &unit_code,
        &unit_name,
        &level,
        &technology,
        &metric,
        &value,
        &unit,
        &period_date,
        geography_type.as_deref(),
    )
}

pub fn parse_coverage_json(bytes: &[u8]) -> Result<(Vec<CoverageStatRow>, Vec<ImportIssue>)> {
    let value = parse_unique_json(bytes, "invalid_coverage_json")?;
    let root = value
        .as_object()
        .ok_or_else(|| anyhow!("invalid_coverage_json: root must be an object"))?;
    let root_map = normalized_object_map(root)?;
    for key in root_map.keys() {
        if key != "rows" {
            bail!("unexpected_field: coverage JSON root contains a field outside the contract");
        }
    }
    let rows_value = root_map
        .get("rows")
        .and_then(|value| value.as_array())
        .ok_or_else(|| anyhow!("invalid_coverage_json: rows must be an array"))?;

    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in rows_value.iter().enumerate() {
        let row_number = index + 1;
        match parse_json_row(value) {
            Ok(row) => rows.push(row),
            Err((code, message)) if code == "forbidden_pii_field" || code == "unexpected_field" => {
                bail!("{code}: {message}");
            }
            Err((code, message)) => {
                if code == "duplicate_field" {
                    bail!("{code}: {message}");
                }
                issues.push(issue(Some(row_number), code, message));
            }
        }
    }
    Ok((rows, issues))
}

fn text_property(map: &HashMap<String, &Value>, key: &str) -> Option<String> {
    match map.get(key) {
        Some(Value::String(text)) => Some(text.trim().to_string()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

fn normalize_polygon_rings(coordinates: &Value) -> std::result::Result<Vec<Value>, &'static str> {
    let rings = coordinates
        .as_array()
        .ok_or("Polygon coordinates must be an array")?;
    if rings.is_empty() {
        return Err("Polygon must have at least one ring");
    }
    let mut normalized_rings = Vec::with_capacity(rings.len());
    for ring in rings {
        let positions = ring.as_array().ok_or("ring must be an array")?;
        if positions.len() < 4 {
            return Err("ring must have at least four positions");
        }
        let mut normalized_positions = Vec::with_capacity(positions.len());
        let mut first: Option<(f64, f64)> = None;
        let mut last: Option<(f64, f64)> = None;
        for position in positions {
            let pair = position.as_array().ok_or("position must be an array")?;
            if pair.len() < 2 {
                return Err("position must contain longitude and latitude");
            }
            let longitude = pair[0].as_f64().ok_or("longitude must be a number")?;
            let latitude = pair[1].as_f64().ok_or("latitude must be a number")?;
            if !longitude.is_finite()
                || !(-180.0..=180.0).contains(&longitude)
                || !latitude.is_finite()
                || !(-90.0..=90.0).contains(&latitude)
            {
                return Err("geometry coordinates must be finite and within range");
            }
            first.get_or_insert((longitude, latitude));
            last = Some((longitude, latitude));
            normalized_positions.push(json!([longitude, latitude]));
        }
        if first != last {
            return Err("ring must be closed");
        }
        normalized_rings.push(Value::Array(normalized_positions));
    }
    Ok(normalized_rings)
}

fn normalize_polygon_geometry(value: &Value) -> std::result::Result<Value, &'static str> {
    let object = value
        .as_object()
        .ok_or("geometry must be an object with Polygon or MultiPolygon type")?;
    let geometry_type = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or("geometry type missing")?;
    let coordinates = object
        .get("coordinates")
        .ok_or("geometry coordinates missing")?;
    match geometry_type {
        "Polygon" => {
            let rings = normalize_polygon_rings(coordinates)?;
            Ok(json!({"type": "Polygon", "coordinates": rings}))
        }
        "MultiPolygon" => {
            let polygons = coordinates
                .as_array()
                .ok_or("MultiPolygon coordinates must be an array")?;
            if polygons.is_empty() {
                return Err("MultiPolygon must have at least one polygon");
            }
            let mut normalized = Vec::with_capacity(polygons.len());
            for polygon in polygons {
                normalized.push(Value::Array(normalize_polygon_rings(polygon)?));
            }
            Ok(json!({"type": "MultiPolygon", "coordinates": normalized}))
        }
        _ => Err("geometry must be Polygon or MultiPolygon"),
    }
}

fn area_properties_map(properties: &Map<String, Value>) -> Result<HashMap<String, &Value>> {
    let mut map = HashMap::new();
    for (key, value) in properties {
        let name = normalized_field(key);
        if is_forbidden_pii_field(&name) {
            bail!("forbidden_pii_field: areas input contains a forbidden property");
        }
        map.insert(name, value);
    }
    Ok(map)
}

pub fn parse_coverage_areas_geojson(bytes: &[u8]) -> Result<Vec<(String, String, String, String)>> {
    let value = parse_unique_json(bytes, "invalid_geojson")?;
    let root = value
        .as_object()
        .ok_or_else(|| anyhow!("invalid_geojson: areas root must be an object"))?;
    if root.get("type").and_then(Value::as_str) != Some("FeatureCollection") {
        bail!("invalid_geojson: areas root must be a FeatureCollection");
    }
    let features = root
        .get("features")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("invalid_geojson: features must be an array"))?;
    let mut areas = Vec::with_capacity(features.len());
    for (index, feature) in features.iter().enumerate() {
        let feature_object = feature
            .as_object()
            .ok_or_else(|| anyhow!("invalid_geojson: feature {} must be an object", index + 1))?;
        let properties = feature_object
            .get("properties")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                anyhow!(
                    "invalid_geojson: feature {} properties must be an object",
                    index + 1
                )
            })?;
        let props = area_properties_map(properties)?;
        let unit_code = match text_property(&props, "unit_code") {
            Some(code) => normalize_unit_code(&code).map_err(|(_, message)| {
                anyhow!("invalid_unit_code: feature {}: {message}", index + 1)
            })?,
            None => bail!("missing_unit_code: feature properties must include unit_code"),
        };
        let unit_name = match text_property(&props, "unit_name") {
            Some(name) => normalize_unit_name(&name).map_err(|(_, message)| {
                anyhow!("invalid_unit_name: feature {}: {message}", index + 1)
            })?,
            None => bail!("missing_unit_name: feature properties must include unit_name"),
        };
        let level = match text_property(&props, "level") {
            Some(level) => normalize_level(&level).map_err(|(_, message)| {
                anyhow!("invalid_level: feature {}: {message}", index + 1)
            })?,
            None => bail!("invalid_level: feature properties must include level"),
        };
        let geometry = feature_object
            .get("geometry")
            .ok_or_else(|| anyhow!("invalid_geometry: feature {} geometry missing", index + 1))?;
        let normalized = normalize_polygon_geometry(geometry)
            .map_err(|message| anyhow!("invalid_geometry: {message}"))?;
        let geojson = serde_json::to_string(&normalized)
            .map_err(|_| anyhow!("invalid_geometry: cannot serialize geometry"))?;
        areas.push((unit_code, unit_name, level, geojson));
    }
    Ok(areas)
}

pub async fn check_coverage_source_gate(
    pool: &PgPool,
    source_key: &str,
) -> Result<SourceGateState> {
    check_source_gate_state(pool, source_key).await
}

/// Checks that the source exists and, for writes, is approved+enabled(+consent).
/// Dry runs allow existing pending/disabled sources but still reject missing ones.
pub async fn check_coverage_import_source(
    pool: &PgPool,
    source_key: &str,
    dry_run: bool,
) -> Result<SourceGateState> {
    let gate = check_coverage_source_gate(pool, source_key).await?;
    if gate == SourceGateState::Missing {
        bail!("source not found: {source_key}");
    }
    if !dry_run && gate != SourceGateState::Approved {
        bail!("source gate blocked: {source_key}");
    }
    Ok(gate)
}

fn source_country_code(source_key: &str) -> Result<&'static str> {
    match source_key {
        "ARCEP_COVERAGE" => Ok("FR"),
        "OFCOM_CONNECTED_NATIONS" => Ok("GB"),
        "RTR_BROADBAND_ATLAS" => Ok("AT"),
        "ANACOM_COVERAGE" => Ok("PT"),
        _ => bail!("unsupported coverage source: {source_key}"),
    }
}

async fn validate_area_geometries(
    conn: &mut PgConnection,
    areas: &[(String, String, String, String)],
) -> Result<()> {
    for (_, _, _, geojson) in areas {
        let value: Value = serde_json::from_str(geojson)
            .map_err(|_| anyhow!("invalid_geometry: area geometry is not valid JSON"))?;
        let normalized = normalize_polygon_geometry(&value)
            .map_err(|message| anyhow!("invalid_geometry: {message}"))?;
        let normalized_geojson = serde_json::to_string(&normalized)
            .map_err(|_| anyhow!("invalid_geometry: cannot serialize geometry"))?;
        let valid: Option<bool> = sqlx::query_scalar(
            "SELECT COALESCE(
                 ST_IsValid(g)
                 AND GeometryType(g) IN ('POLYGON', 'MULTIPOLYGON')
                 AND ST_SRID(g) = 4326,
                 false
             )
             FROM (SELECT ST_GeomFromGeoJSON($1::text) AS g) AS parsed",
        )
        .bind(&normalized_geojson)
        .fetch_one(&mut *conn)
        .await
        .context("validate coverage area geometry")?;
        if valid != Some(true) {
            bail!("invalid_geometry: area geometry must be a valid Polygon or MultiPolygon");
        }
    }
    Ok(())
}

fn area_map(areas: &[(String, String, String, String)]) -> HashMap<(String, String), &str> {
    let mut map = HashMap::new();
    for (unit_code, _unit_name, level, geojson) in areas {
        map.insert(
            (
                unit_code.trim().to_string(),
                level.trim().to_ascii_uppercase(),
            ),
            geojson.as_str(),
        );
    }
    map
}

/// Dry-run validation entry point preserving the original public signature.
/// Writes require explicit source bytes via `import_coverage_with_source_bytes`
/// so `network_import_runs.file_sha256` is always `sha256(bytes)` of the primary
/// CSV/JSON source file (never a synthetic or remembered side-channel hash).
pub async fn import_coverage(
    pool: &PgPool,
    options: CoverageImportOptions<'_>,
    rows: &[CoverageStatRow],
    areas: &[(String, String, String, String)],
) -> Result<ImportSummary> {
    import_coverage_internal(pool, options, rows, areas, None).await
}

/// Imports coverage rows and records `file_sha256 = sha256(bytes)` of the exact
/// primary CSV/JSON source file bytes passed by the caller. Optional `areas`
/// GeoJSON bytes are never included in this audit hash.
pub async fn import_coverage_with_source_bytes(
    pool: &PgPool,
    options: CoverageImportOptions<'_>,
    rows: &[CoverageStatRow],
    areas: &[(String, String, String, String)],
    bytes: &[u8],
) -> Result<ImportSummary> {
    let file_sha256 = sha256_hex(bytes);
    import_coverage_internal(pool, options, rows, areas, Some(&file_sha256)).await
}

async fn import_coverage_internal(
    pool: &PgPool,
    options: CoverageImportOptions<'_>,
    rows: &[CoverageStatRow],
    areas: &[(String, String, String, String)],
    file_sha256: Option<&str>,
) -> Result<ImportSummary> {
    if options.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    check_coverage_import_source(pool, options.source_key, options.dry_run).await?;
    let country_code = if options.dry_run {
        None
    } else {
        Some(source_country_code(options.source_key)?)
    };

    let mut normalized_rows = Vec::with_capacity(rows.len());
    let mut validation_issues = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        match validate_typed_row(row) {
            Ok(row) => normalized_rows.push(row),
            Err((code, message)) => validation_issues.push(issue(Some(index + 1), code, message)),
        }
    }

    type StatKey = (String, String, String, String, NaiveDate, String);
    let mut seen: HashSet<StatKey> = HashSet::new();
    let mut accepted: Vec<CoverageStatRow> = Vec::with_capacity(normalized_rows.len());
    let mut skipped = 0_usize;
    for row in normalized_rows {
        let key = (
            row.unit_code.clone(),
            row.level.clone(),
            row.technology.clone(),
            row.metric.clone(),
            row.period_date,
            row.geography_type.clone(),
        );
        if !seen.insert(key) {
            skipped += 1;
            continue;
        }
        accepted.push(row);
    }

    if !validation_issues.is_empty() {
        if options.dry_run {
            return Ok(ImportSummary {
                accepted: accepted.len(),
                rejected: validation_issues.len(),
                skipped,
                errors: validation_issues,
                ..Default::default()
            });
        }
        let details = validation_issues
            .iter()
            .map(|issue| format!("{}: {}", issue.code, issue.message))
            .collect::<Vec<_>>()
            .join("; ");
        bail!("coverage validation failed: {details}");
    }
    if accepted.is_empty() {
        bail!("coverage import has no rows");
    }

    let mut conn = pool.acquire().await?;
    validate_area_geometries(&mut conn, areas).await?;
    drop(conn);

    if options.dry_run {
        return Ok(ImportSummary {
            accepted: accepted.len(),
            rejected: 0,
            skipped,
            ..Default::default()
        });
    }

    let country_code = country_code.expect("write branch resolves country code");
    let file_sha256 = file_sha256
        .ok_or_else(|| anyhow!("source bytes required: use import_coverage_with_source_bytes"))?;

    let mut tx = pool.begin().await?;
    let run_started_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT GREATEST(
             now(),
             COALESCE(
                 (SELECT max(fetched_at) FROM network_coverage_units WHERE source_key = $1),
                 now()
             ),
             COALESCE(
                 (SELECT max(fetched_at) FROM network_coverage_stats WHERE source_key = $1),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(options.source_key)
    .fetch_one(&mut *tx)
    .await?;

    let geometries = area_map(areas);
    let mut unit_order: Vec<(String, String, String)> = Vec::new();
    let mut unit_index: HashMap<(String, String), usize> = HashMap::new();
    for row in &accepted {
        let key = (row.unit_code.clone(), row.level.clone());
        if let std::collections::hash_map::Entry::Vacant(entry) = unit_index.entry(key) {
            entry.insert(unit_order.len());
            unit_order.push((
                row.unit_code.clone(),
                row.level.clone(),
                row.unit_name.clone(),
            ));
        }
    }

    let mut unit_ids: HashMap<(String, String), i64> = HashMap::new();
    for (unit_code, level, unit_name) in &unit_order {
        let key = (unit_code.clone(), level.clone());
        let geometry = geometries.get(&key).copied();
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO network_coverage_units
                 (source_key, country_code, unit_code, unit_name, level, geom,
                  fetched_at, active)
             VALUES (
                 $1, $2::char(2), $3, $4, $5,
                 CASE WHEN $6::text IS NULL THEN NULL
                      ELSE ST_Multi(ST_MakeValid(ST_GeomFromGeoJSON($6::text)))
                 END,
                 $7, true
             )
             ON CONFLICT (source_key, unit_code, level) DO UPDATE SET
                 country_code = EXCLUDED.country_code,
                 unit_name = EXCLUDED.unit_name,
                 geom = COALESCE(EXCLUDED.geom, network_coverage_units.geom),
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()
             RETURNING id",
        )
        .bind(options.source_key)
        .bind(country_code)
        .bind(unit_code)
        .bind(unit_name)
        .bind(level)
        .bind(geometry)
        .bind(run_started_at)
        .fetch_one(&mut *tx)
        .await?;
        unit_ids.insert(key, id);
    }

    for row in &accepted {
        let key = (row.unit_code.clone(), row.level.clone());
        let unit_id = *unit_ids
            .get(&key)
            .ok_or_else(|| anyhow!("coverage unit was not resolved"))?;
        sqlx::query(
            "INSERT INTO network_coverage_stats
                 (unit_id, source_key, technology, metric, value, unit,
                  period_date, geography_type, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true)
             ON CONFLICT ON CONSTRAINT network_coverage_stats_uq DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(unit_id)
        .bind(options.source_key)
        .bind(&row.technology)
        .bind(&row.metric)
        .bind(row.value)
        .bind(&row.unit)
        .bind(row.period_date)
        .bind(&row.geography_type)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }

    let stats_deactivated = sqlx::query(
        "UPDATE network_coverage_stats
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(options.source_key)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let units_deactivated = sqlx::query(
        "UPDATE network_coverage_units
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(options.source_key)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let deactivated = (stats_deactivated + units_deactivated) as usize;

    let summary = ImportSummary {
        accepted: accepted.len(),
        rejected: 0,
        skipped,
        deactivated,
        ..Default::default()
    };
    let record_counts = json!({
        "accepted": summary.accepted,
        "rejected": summary.rejected,
        "skipped": summary.skipped,
        "units": unit_order.len(),
        "stats": summary.accepted,
        "deactivated": summary.deactivated,
    });
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'COVERAGE', $2, $3, $4::char(64), $5, 'SUCCEEDED', $6,
                 GREATEST(clock_timestamp(), $6))",
    )
    .bind(options.source_key)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(file_sha256)
    .bind(&record_counts)
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(summary)
}
