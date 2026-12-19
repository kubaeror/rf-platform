//! Offline import of network reference data (cities, boundaries, facilities).
//!
//! The CLI runs offline against local files: no HTTP is performed. Source
//! provenance is still gated through `source_catalog`, and a dry run parses,
//! validates, and reports without writing anything.
//!
//! Only allowlisted public fields are parsed into the record structs. Contact
//! properties (`email`, `phone`, `contact`, `contact:*`) and other unknown
//! GeoJSON/CSV properties are ignored and never stored or included in issues.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum RefImportKind {
    Cities,
    Boundaries,
    Facilities,
}

impl RefImportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cities => "CITIES",
            Self::Boundaries => "BOUNDARIES",
            Self::Facilities => "FACILITIES",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum RefImportFormat {
    #[value(name = "geojson")]
    GeoJson,
    #[value(name = "csv")]
    Csv,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportIssue {
    pub row: Option<usize>,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub accepted: usize,
    pub rejected: usize,
    pub skipped: usize,
    pub deactivated: usize,
    pub errors: Vec<ImportIssue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedBoundary {
    pub external_id: String,
    pub name: String,
    pub boundary_type: String,
    pub country_code: String,
    pub admin_code: Option<String>,
    pub nuts_code: Option<String>,
    pub lau_code: Option<String>,
    pub teryt_code: Option<String>,
    pub population: Option<i32>,
    pub city_ref: Option<String>,
    pub geometry_geojson: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedFacility {
    pub external_id: String,
    pub name: String,
    pub operator_name: Option<String>,
    pub operator_type: Option<String>,
    pub facility_type: String,
    pub status: String,
    pub country_code: String,
    pub city_ref: Option<String>,
    pub city_name: Option<String>,
    pub location_precision: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedCity {
    pub external_id: String,
    pub name: String,
    pub country_code: String,
    pub latitude: f64,
    pub longitude: f64,
    pub population: Option<i32>,
    pub population_year: Option<i16>,
    pub timezone: Option<String>,
    pub city_ref: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceGate {
    Approved,
    Pending,
    Disabled,
    Rejected,
    NotFound,
}

/// Closed set of countries seeded in `geo_countries` (migration 0061).
const SUPPORTED_COUNTRIES: &[&str] = &[
    "AD", "AL", "AT", "AX", "BA", "BE", "BG", "BY", "CH", "CY", "CZ", "DE", "DK", "EE", "ES", "FI",
    "FO", "FR", "GB", "GG", "GI", "GR", "HR", "HU", "IE", "IM", "IS", "IT", "JE", "LI", "LT", "LU",
    "LV", "MC", "MD", "ME", "MK", "MT", "NL", "NO", "PL", "PT", "RO", "RS", "SE", "SI", "SK", "SM",
    "UA", "VA",
];

const BOUNDARY_TYPES: &[&str] = &["ADMIN", "URBAN_AREA", "METRO", "MUNICIPALITY"];
const FACILITY_TYPES: &[&str] = &["DATACENTER", "COLOCATION", "IXP_FACILITY", "OTHER"];
const FACILITY_STATUSES: &[&str] = &["ACTIVE", "PLANNED", "DECOMMISSIONED", "UNKNOWN"];
const LOCATION_PRECISIONS: &[&str] = &["EXACT_PUBLIC", "CITY", "UNKNOWN"];
const OPERATOR_TYPES: &[&str] = &[
    "NETWORK",
    "ISP",
    "IXP",
    "FACILITY_OPERATOR",
    "CARRIER",
    "OTHER",
];

const CSV_REQUIRED_COLUMNS: &[&str] = &[
    "external_id",
    "name",
    "country_code",
    "latitude",
    "longitude",
    "population",
    "population_year",
    "timezone",
];

type RowResult<T> = std::result::Result<T, (&'static str, &'static str)>;

fn issue(row: Option<usize>, code: &str, message: &str) -> ImportIssue {
    ImportIssue {
        row,
        code: code.to_string(),
        message: message.to_string(),
    }
}

fn text_prop(object: &Map<String, Value>, key: &str) -> Option<String> {
    let value = object.get(key)?.as_str()?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn required_text(
    object: &Map<String, Value>,
    key: &str,
    missing_code: &'static str,
) -> RowResult<String> {
    text_prop(object, key).ok_or((missing_code, "missing required field"))
}

fn parse_country_code(raw: Option<&str>) -> RowResult<String> {
    let value = raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_uppercase)
        .ok_or(("invalid_country_code", "missing country_code"))?;
    if !SUPPORTED_COUNTRIES.contains(&value.as_str()) {
        return Err((
            "invalid_country_code",
            "country_code is not in geo_countries",
        ));
    }
    Ok(value)
}

fn parse_population_value(value: Option<&Value>) -> RowResult<Option<i32>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => parse_population_str(raw.trim()),
        Some(Value::Number(number)) => {
            if let Some(value) = number.as_i64() {
                if (0..=i64::from(i32::MAX)).contains(&value) {
                    Ok(Some(value as i32))
                } else {
                    Err((
                        "invalid_population",
                        "population must be a non-negative integer",
                    ))
                }
            } else if let Some(value) = number.as_f64() {
                if value.is_finite()
                    && value.fract() == 0.0
                    && value >= 0.0
                    && value <= f64::from(i32::MAX)
                {
                    Ok(Some(value as i32))
                } else {
                    Err((
                        "invalid_population",
                        "population must be a non-negative integer",
                    ))
                }
            } else {
                Err((
                    "invalid_population",
                    "population must be a non-negative integer",
                ))
            }
        }
        Some(_) => Err((
            "invalid_population",
            "population must be a non-negative integer",
        )),
    }
}

fn parse_population_str(raw: &str) -> RowResult<Option<i32>> {
    if raw.is_empty() {
        return Ok(None);
    }
    let value: i64 = raw.parse().map_err(|_| {
        (
            "invalid_population",
            "population must be a non-negative integer",
        )
    })?;
    if !(0..=i64::from(i32::MAX)).contains(&value) {
        return Err((
            "invalid_population",
            "population must be a non-negative integer",
        ));
    }
    Ok(Some(value as i32))
}

fn parse_population_year_value(value: Option<&Value>) -> RowResult<Option<i16>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => parse_population_year_str(raw.trim()),
        Some(Value::Number(number)) => {
            if let Some(value) = number.as_i64() {
                parse_population_year_i64(value)
            } else if let Some(value) = number.as_f64() {
                if value.is_finite() && value.fract() == 0.0 {
                    parse_population_year_i64(value as i64)
                } else {
                    Err((
                        "invalid_population_year",
                        "population_year must be between 1800 and 2100",
                    ))
                }
            } else {
                Err((
                    "invalid_population_year",
                    "population_year must be between 1800 and 2100",
                ))
            }
        }
        Some(_) => Err((
            "invalid_population_year",
            "population_year must be between 1800 and 2100",
        )),
    }
}

fn parse_population_year_str(raw: &str) -> RowResult<Option<i16>> {
    if raw.is_empty() {
        return Ok(None);
    }
    let value: i64 = raw.parse().map_err(|_| {
        (
            "invalid_population_year",
            "population_year must be between 1800 and 2100",
        )
    })?;
    parse_population_year_i64(value)
}

fn parse_population_year_i64(value: i64) -> RowResult<Option<i16>> {
    if !(1800..=2100).contains(&value) {
        return Err((
            "invalid_population_year",
            "population_year must be between 1800 and 2100",
        ));
    }
    Ok(Some(value as i16))
}

fn valid_coord(value: f64, limit: f64) -> bool {
    value.is_finite() && value.abs() <= limit
}

fn parse_required_coord_str(raw: &str, limit: f64) -> RowResult<f64> {
    let value: f64 = raw
        .parse()
        .map_err(|_| ("invalid_coordinates", "invalid or missing coordinates"))?;
    if !valid_coord(value, limit) {
        return Err(("invalid_coordinates", "coordinates out of range"));
    }
    Ok(value)
}

fn parse_feature_collection(bytes: &[u8]) -> Result<Vec<Value>> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| anyhow!("invalid geojson input"))?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("geojson root must be an object"))?;
    if object.get("type").and_then(Value::as_str) != Some("FeatureCollection") {
        bail!("geojson root must be a FeatureCollection");
    }
    let features = object
        .get("features")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("geojson features must be an array"))?;
    Ok(features.clone())
}

fn normalize_point_geometry(value: Option<&Value>) -> RowResult<Option<(f64, f64)>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let object = value
        .as_object()
        .ok_or(("invalid_geometry", "geometry must be an object"))?;
    if object.get("type").and_then(Value::as_str) != Some("Point") {
        return Err(("invalid_geometry", "geometry must be a Point"));
    }
    let coordinates = object
        .get("coordinates")
        .and_then(Value::as_array)
        .ok_or(("invalid_geometry", "Point coordinates missing"))?;
    if coordinates.len() < 2 {
        return Err(("invalid_coordinates", "Point needs longitude and latitude"));
    }
    let longitude = coordinates[0]
        .as_f64()
        .ok_or(("invalid_coordinates", "longitude must be a number"))?;
    let latitude = coordinates[1]
        .as_f64()
        .ok_or(("invalid_coordinates", "latitude must be a number"))?;
    if !valid_coord(longitude, 180.0) || !valid_coord(latitude, 90.0) {
        return Err(("invalid_coordinates", "coordinates out of range"));
    }
    Ok(Some((longitude, latitude)))
}

fn normalize_polygon_rings(coordinates: &Value) -> RowResult<Value> {
    let rings = coordinates
        .as_array()
        .ok_or(("invalid_geometry", "Polygon coordinates must be an array"))?;
    if rings.is_empty() {
        return Err(("invalid_geometry", "Polygon must have at least one ring"));
    }
    let mut normalized_rings = Vec::with_capacity(rings.len());
    for ring in rings {
        let positions = ring
            .as_array()
            .ok_or(("invalid_geometry", "ring must be an array"))?;
        if positions.len() < 4 {
            return Err(("invalid_geometry", "ring must have at least four positions"));
        }
        let mut normalized_positions = Vec::with_capacity(positions.len());
        let mut first: Option<(f64, f64)> = None;
        let mut last: Option<(f64, f64)> = None;
        for position in positions {
            let pair = position
                .as_array()
                .ok_or(("invalid_geometry", "position must be an array"))?;
            if pair.len() < 2 {
                return Err((
                    "invalid_geometry",
                    "position must have longitude and latitude",
                ));
            }
            let longitude = pair[0]
                .as_f64()
                .ok_or(("invalid_geometry", "longitude must be a number"))?;
            let latitude = pair[1]
                .as_f64()
                .ok_or(("invalid_geometry", "latitude must be a number"))?;
            if !valid_coord(longitude, 180.0) || !valid_coord(latitude, 90.0) {
                return Err(("invalid_geometry", "geometry coordinates out of range"));
            }
            first.get_or_insert((longitude, latitude));
            last = Some((longitude, latitude));
            normalized_positions.push(json!([longitude, latitude]));
        }
        if first != last {
            return Err(("invalid_geometry", "ring must be closed"));
        }
        normalized_rings.push(Value::Array(normalized_positions));
    }
    Ok(Value::Array(normalized_rings))
}

fn normalize_boundary_geometry(value: Option<&Value>) -> RowResult<Value> {
    let value = value.ok_or(("invalid_geometry", "missing geometry"))?;
    let object = value
        .as_object()
        .ok_or(("invalid_geometry", "geometry must be an object"))?;
    let geometry_type = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or(("invalid_geometry", "geometry type missing"))?;
    let coordinates = object
        .get("coordinates")
        .ok_or(("invalid_geometry", "geometry coordinates missing"))?;
    match geometry_type {
        "Polygon" => {
            let polygon = normalize_polygon_rings(coordinates)?;
            Ok(json!({"type": "MultiPolygon", "coordinates": [polygon]}))
        }
        "MultiPolygon" => {
            let polygons = coordinates.as_array().ok_or((
                "invalid_geometry",
                "MultiPolygon coordinates must be an array",
            ))?;
            if polygons.is_empty() {
                return Err((
                    "invalid_geometry",
                    "MultiPolygon must have at least one polygon",
                ));
            }
            let mut normalized = Vec::with_capacity(polygons.len());
            for polygon in polygons {
                normalized.push(normalize_polygon_rings(polygon)?);
            }
            Ok(json!({"type": "MultiPolygon", "coordinates": normalized}))
        }
        _ => Err((
            "invalid_geometry",
            "geometry must be Polygon or MultiPolygon",
        )),
    }
}

fn feature_properties(feature: &Value) -> Option<&Map<String, Value>> {
    feature.as_object()?.get("properties")?.as_object()
}

fn parse_boundary_feature(feature: &Value) -> RowResult<ParsedBoundary> {
    let empty = Map::new();
    let properties = feature_properties(feature).unwrap_or(&empty);
    let external_id = required_text(properties, "external_id", "missing_external_id")?;
    let name = required_text(properties, "name", "missing_name")?;
    let boundary_type = text_prop(properties, "boundary_type")
        .ok_or(("invalid_boundary_type", "missing boundary_type"))?
        .to_ascii_uppercase();
    if !BOUNDARY_TYPES.contains(&boundary_type.as_str()) {
        return Err(("invalid_boundary_type", "boundary_type is not allowlisted"));
    }
    let country_code = parse_country_code(text_prop(properties, "country_code").as_deref())?;
    let population = parse_population_value(properties.get("population"))?;
    let geometry_geojson = normalize_boundary_geometry(
        feature
            .as_object()
            .and_then(|object| object.get("geometry")),
    )?;
    Ok(ParsedBoundary {
        external_id,
        name,
        boundary_type,
        country_code,
        admin_code: text_prop(properties, "admin_code"),
        nuts_code: text_prop(properties, "nuts_code"),
        lau_code: text_prop(properties, "lau_code"),
        teryt_code: text_prop(properties, "teryt_code"),
        population,
        city_ref: text_prop(properties, "city_ref"),
        geometry_geojson,
    })
}

pub fn parse_boundaries_geojson(bytes: &[u8]) -> Result<(Vec<ParsedBoundary>, Vec<ImportIssue>)> {
    let features = parse_feature_collection(bytes)?;
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, feature) in features.iter().enumerate() {
        match parse_boundary_feature(feature) {
            Ok(boundary) => rows.push(boundary),
            Err((code, message)) => issues.push(issue(Some(index + 1), code, message)),
        }
    }
    Ok((rows, issues))
}

fn facility_type_from_properties(properties: &Map<String, Value>) -> RowResult<String> {
    if let Some(raw) = text_prop(properties, "facility_type") {
        let value = raw.to_ascii_uppercase();
        if !FACILITY_TYPES.contains(&value.as_str()) {
            return Err(("invalid_facility_type", "facility_type is not allowlisted"));
        }
        return Ok(value);
    }
    let building = text_prop(properties, "building").or_else(|| {
        properties
            .get("tags")
            .and_then(Value::as_object)
            .and_then(|tags| text_prop(tags, "building"))
    });
    let mapped = match building.map(|value| value.to_ascii_lowercase()).as_deref() {
        Some("data_center" | "data_centre" | "datacenter") => "DATACENTER",
        Some("colocation" | "colo") => "COLOCATION",
        Some("ixp") => "IXP_FACILITY",
        _ => "OTHER",
    };
    Ok(mapped.to_string())
}

fn parse_facility_feature(feature: &Value) -> RowResult<ParsedFacility> {
    let empty = Map::new();
    let properties = feature_properties(feature).unwrap_or(&empty);
    let external_id = required_text(properties, "external_id", "missing_external_id")?;
    let name = required_text(properties, "name", "missing_name")?;
    let country_code = parse_country_code(text_prop(properties, "country_code").as_deref())?;
    let facility_type = facility_type_from_properties(properties)?;
    let status = match text_prop(properties, "status") {
        Some(raw) => {
            let value = raw.to_ascii_uppercase();
            if !FACILITY_STATUSES.contains(&value.as_str()) {
                return Err(("invalid_status", "status is not allowlisted"));
            }
            value
        }
        None => "UNKNOWN".to_string(),
    };
    let operator_name = text_prop(properties, "operator_name");
    let operator_type = match text_prop(properties, "operator_type") {
        Some(raw) => {
            let value = raw.to_ascii_uppercase();
            if !OPERATOR_TYPES.contains(&value.as_str()) {
                return Err(("invalid_operator_type", "operator_type is not allowlisted"));
            }
            operator_name.as_ref().map(|_| value)
        }
        None => operator_name.as_ref().map(|_| "OTHER".to_string()),
    };
    let city_ref = text_prop(properties, "city_ref");
    let city_name = text_prop(properties, "city_name");
    let point = normalize_point_geometry(
        feature
            .as_object()
            .and_then(|object| object.get("geometry")),
    )?;
    let (longitude, latitude) = match point {
        Some((longitude, latitude)) => (Some(longitude), Some(latitude)),
        None => (None, None),
    };
    let location_precision = match text_prop(properties, "location_precision") {
        Some(raw) => {
            let value = raw.to_ascii_uppercase();
            if !LOCATION_PRECISIONS.contains(&value.as_str()) {
                return Err((
                    "invalid_location_precision",
                    "location_precision is not allowlisted",
                ));
            }
            value
        }
        None => {
            if latitude.is_some() {
                "EXACT_PUBLIC".to_string()
            } else if city_name.is_some() || city_ref.is_some() {
                "CITY".to_string()
            } else {
                "UNKNOWN".to_string()
            }
        }
    };
    Ok(ParsedFacility {
        external_id,
        name,
        operator_name,
        operator_type,
        facility_type,
        status,
        country_code,
        city_ref,
        city_name,
        location_precision,
        latitude,
        longitude,
    })
}

pub fn parse_facilities_geojson(bytes: &[u8]) -> Result<(Vec<ParsedFacility>, Vec<ImportIssue>)> {
    let features = parse_feature_collection(bytes)?;
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, feature) in features.iter().enumerate() {
        match parse_facility_feature(feature) {
            Ok(facility) => rows.push(facility),
            Err((code, message)) => issues.push(issue(Some(index + 1), code, message)),
        }
    }
    Ok((rows, issues))
}

fn parse_city_feature(feature: &Value) -> RowResult<ParsedCity> {
    let empty = Map::new();
    let properties = feature_properties(feature).unwrap_or(&empty);
    let external_id = required_text(properties, "external_id", "missing_external_id")?;
    let name = required_text(properties, "name", "missing_name")?;
    let country_code = parse_country_code(text_prop(properties, "country_code").as_deref())?;
    let point = normalize_point_geometry(
        feature
            .as_object()
            .and_then(|object| object.get("geometry")),
    )?
    .ok_or(("invalid_geometry", "city geometry is required"))?;
    let (longitude, latitude) = point;
    if !valid_coord(longitude, 180.0) || !valid_coord(latitude, 90.0) {
        return Err(("invalid_coordinates", "coordinates out of range"));
    }
    Ok(ParsedCity {
        external_id,
        name,
        country_code,
        latitude,
        longitude,
        population: parse_population_value(properties.get("population"))?,
        population_year: parse_population_year_value(properties.get("population_year"))?,
        timezone: text_prop(properties, "timezone"),
        city_ref: text_prop(properties, "city_ref"),
    })
}

pub fn parse_cities_geojson(bytes: &[u8]) -> Result<(Vec<ParsedCity>, Vec<ImportIssue>)> {
    let features = parse_feature_collection(bytes)?;
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, feature) in features.iter().enumerate() {
        match parse_city_feature(feature) {
            Ok(city) => rows.push(city),
            Err((code, message)) => issues.push(issue(Some(index + 1), code, message)),
        }
    }
    Ok((rows, issues))
}

fn csv_field<'a>(
    columns: &HashMap<String, usize>,
    record: &'a csv::StringRecord,
    name: &str,
) -> &'a str {
    columns
        .get(name)
        .and_then(|index| record.get(*index))
        .map(str::trim)
        .unwrap_or("")
}

fn parse_city_csv_record(
    columns: &HashMap<String, usize>,
    record: &csv::StringRecord,
) -> RowResult<ParsedCity> {
    let external_id = csv_field(columns, record, "external_id");
    if external_id.is_empty() {
        return Err(("missing_external_id", "missing required external_id"));
    }
    let name = csv_field(columns, record, "name");
    if name.is_empty() {
        return Err(("missing_name", "missing required name"));
    }
    let country_code = parse_country_code(Some(csv_field(columns, record, "country_code")))?;
    let latitude = parse_required_coord_str(csv_field(columns, record, "latitude"), 90.0)?;
    let longitude = parse_required_coord_str(csv_field(columns, record, "longitude"), 180.0)?;
    let population = parse_population_str(csv_field(columns, record, "population"))?;
    let population_year = parse_population_year_str(csv_field(columns, record, "population_year"))?;
    let timezone_raw = csv_field(columns, record, "timezone");
    let timezone = (!timezone_raw.is_empty()).then(|| timezone_raw.to_string());
    let city_ref_raw = csv_field(columns, record, "city_ref");
    let city_ref = (!city_ref_raw.is_empty()).then(|| city_ref_raw.to_string());
    Ok(ParsedCity {
        external_id: external_id.to_string(),
        name: name.to_string(),
        country_code,
        latitude,
        longitude,
        population,
        population_year,
        timezone,
        city_ref,
    })
}

pub fn parse_cities_csv(bytes: &[u8]) -> Result<(Vec<ParsedCity>, Vec<ImportIssue>)> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(bytes);
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("invalid csv header"),
        None => bail!("empty csv input"),
    };
    let mut columns = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = field.trim().to_ascii_lowercase();
        if CSV_REQUIRED_COLUMNS.contains(&name.as_str()) || name == "city_ref" {
            columns.entry(name).or_insert(index);
        }
    }
    for required in CSV_REQUIRED_COLUMNS {
        if !columns.contains_key(*required) {
            bail!("missing required csv column {required}");
        }
    }
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for (index, record) in records.enumerate() {
        let row = index + 2;
        match record {
            Ok(record) => match parse_city_csv_record(&columns, &record) {
                Ok(city) => rows.push(city),
                Err((code, message)) => issues.push(issue(Some(row), code, message)),
            },
            Err(_) => issues.push(issue(Some(row), "invalid_csv_row", "malformed csv record")),
        }
    }
    Ok((rows, issues))
}

type SourceGateRow = (
    bool,
    String,
    bool,
    Option<String>,
    Option<chrono::NaiveDate>,
);

pub async fn check_source_gate(pool: &PgPool, source_key: &str) -> Result<SourceGate> {
    let row: Option<SourceGateRow> = sqlx::query_as(
        "SELECT enabled, license_status, consent_required, consent_reference, consent_date
             FROM source_catalog
             WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?;
    let Some((enabled, license_status, consent_required, consent_reference, consent_date)) = row
    else {
        return Ok(SourceGate::NotFound);
    };
    if !enabled {
        return Ok(SourceGate::Disabled);
    }
    match license_status.as_str() {
        "approved" => {}
        "rejected" => return Ok(SourceGate::Rejected),
        _ => return Ok(SourceGate::Pending),
    }
    if consent_required {
        let has_reference = consent_reference
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        if !has_reference || consent_date.is_none() {
            return Ok(SourceGate::Pending);
        }
    }
    Ok(SourceGate::Approved)
}

pub fn gate_error_message(source_key: &str, _gate: SourceGate) -> String {
    format!("source gate blocked: {source_key}")
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn sanitize_error(raw: &str) -> String {
    raw.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(500)
        .collect()
}

fn slugify(value: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for character in value.trim().chars() {
        if character.is_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            for lower in character.to_lowercase() {
                slug.push(lower);
            }
        } else if !slug.is_empty() {
            pending_dash = true;
        }
    }
    if slug.is_empty() {
        "operator".to_string()
    } else {
        slug
    }
}

async fn geometry_is_valid(conn: &mut PgConnection, geojson: &str) -> Result<bool> {
    let valid: Option<bool> = sqlx::query_scalar("SELECT ST_IsValid(ST_GeomFromGeoJSON($1))")
        .bind(geojson)
        .fetch_one(&mut *conn)
        .await?;
    Ok(valid.unwrap_or(false))
}

async fn match_city_ref(conn: &mut PgConnection, city_ref: &str) -> Result<Option<i64>> {
    let id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM (
             SELECT r.city_id AS id, 0 AS priority
             FROM network_city_external_refs r
             JOIN network_cities c ON c.id = r.city_id AND c.active
             WHERE r.external_id = $1 AND r.active
             UNION ALL
             SELECT c.id AS id, 1 AS priority
             FROM network_cities c
             WHERE c.city_key = $1 AND c.active
         ) matches
         ORDER BY priority ASC, id ASC
         LIMIT 1",
    )
    .bind(city_ref)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(id)
}

async fn resolve_boundary_city(
    conn: &mut PgConnection,
    boundary: &ParsedBoundary,
) -> Result<Option<i64>> {
    if let Some(city_ref) = boundary.city_ref.as_deref()
        && let Some(id) = match_city_ref(&mut *conn, city_ref).await?
    {
        return Ok(Some(id));
    }
    let geojson = serde_json::to_string(&boundary.geometry_geojson)?;
    let id: Option<i64> = sqlx::query_scalar(
        "SELECT c.id
         FROM network_cities c
         WHERE c.active
           AND c.country_code = $2::char(2)
           AND c.normalized_name = rf_unaccent(lower($1))
           AND ST_DWithin(
               c.location,
               ST_Centroid(ST_SetSRID(ST_Multi(ST_GeomFromGeoJSON($3)), 4326))::geography,
               25000
           )
         ORDER BY ST_Distance(
               c.location,
               ST_Centroid(ST_SetSRID(ST_Multi(ST_GeomFromGeoJSON($3)), 4326))::geography
           ) ASC, c.id ASC
         LIMIT 1",
    )
    .bind(boundary.name.as_str())
    .bind(boundary.country_code.as_str())
    .bind(geojson)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(id)
}

async fn resolve_facility_city(
    conn: &mut PgConnection,
    facility: &ParsedFacility,
) -> Result<Option<i64>> {
    if let Some(city_ref) = facility.city_ref.as_deref()
        && let Some(id) = match_city_ref(&mut *conn, city_ref).await?
    {
        return Ok(Some(id));
    }
    let Some(city_name) = facility.city_name.as_deref() else {
        return Ok(None);
    };
    let id: Option<i64> = match (facility.latitude, facility.longitude) {
        (Some(latitude), Some(longitude)) => {
            sqlx::query_scalar(
                "SELECT c.id
                 FROM network_cities c
                 WHERE c.active
                   AND c.country_code = $2::char(2)
                   AND c.normalized_name = rf_unaccent(lower($1))
                   AND ST_DWithin(
                       c.location,
                       ST_SetSRID(ST_MakePoint($3, $4), 4326)::geography,
                       25000
                   )
                 ORDER BY ST_Distance(
                       c.location,
                       ST_SetSRID(ST_MakePoint($3, $4), 4326)::geography
                   ) ASC, c.id ASC
                 LIMIT 1",
            )
            .bind(city_name)
            .bind(facility.country_code.as_str())
            .bind(longitude)
            .bind(latitude)
            .fetch_optional(&mut *conn)
            .await?
        }
        _ => {
            sqlx::query_scalar(
                "SELECT c.id
                 FROM network_cities c
                 WHERE c.active
                   AND c.country_code = $2::char(2)
                   AND c.normalized_name = rf_unaccent(lower($1))
                 ORDER BY c.id ASC
                 LIMIT 1",
            )
            .bind(city_name)
            .bind(facility.country_code.as_str())
            .fetch_optional(&mut *conn)
            .await?
        }
    };
    Ok(id)
}

async fn upsert_city(
    conn: &mut PgConnection,
    source_key: &str,
    city: &ParsedCity,
    fetched_at: DateTime<Utc>,
) -> Result<()> {
    let city_key = format!("{}:{}", source_key.to_ascii_lowercase(), city.external_id);
    let city_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_cities
             (country_code, city_key, name, normalized_name, location,
              population, population_year, timezone, source_key, external_id,
              fetched_at, active)
         VALUES ($1::char(2), $2, $3, rf_unaccent(lower($3)),
                 ST_SetSRID(ST_MakePoint($5, $4), 4326)::geography,
                 $6, $7, $8, $9, $10, $11, true)
         ON CONFLICT (source_key, external_id) DO UPDATE SET
             country_code = EXCLUDED.country_code,
             city_key = EXCLUDED.city_key,
             name = EXCLUDED.name,
             normalized_name = EXCLUDED.normalized_name,
             location = EXCLUDED.location,
             population = EXCLUDED.population,
             population_year = EXCLUDED.population_year,
             timezone = EXCLUDED.timezone,
             fetched_at = EXCLUDED.fetched_at,
             active = true
         RETURNING id",
    )
    .bind(city.country_code.as_str())
    .bind(city_key)
    .bind(city.name.as_str())
    .bind(city.latitude)
    .bind(city.longitude)
    .bind(city.population)
    .bind(city.population_year)
    .bind(city.timezone.as_deref())
    .bind(source_key)
    .bind(city.external_id.as_str())
    .bind(fetched_at)
    .fetch_one(&mut *conn)
    .await?;

    sqlx::query(
        "INSERT INTO network_city_external_refs
             (source_key, ref_type, external_id, city_id, source_name,
              matched_by, confidence, fetched_at, active)
         VALUES ($1, 'CITY', $2, $3, $4, 'PRIMARY', 'HIGH', $5, true)
         ON CONFLICT (source_key, ref_type, external_id) DO UPDATE SET
             city_id = EXCLUDED.city_id,
             source_name = EXCLUDED.source_name,
             matched_by = 'PRIMARY',
             confidence = 'HIGH',
             fetched_at = EXCLUDED.fetched_at,
             active = true",
    )
    .bind(source_key)
    .bind(city.external_id.as_str())
    .bind(city_id)
    .bind(source_key)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn upsert_boundary(
    conn: &mut PgConnection,
    source_key: &str,
    boundary: &ParsedBoundary,
    city_id: Option<i64>,
    fetched_at: DateTime<Utc>,
) -> Result<()> {
    let geojson = serde_json::to_string(&boundary.geometry_geojson)?;
    sqlx::query(
        "INSERT INTO network_city_boundaries
             (city_id, source_key, external_id, boundary_type, name, country_code,
              admin_code, nuts_code, lau_code, teryt_code, population, area_km2,
              geom, fetched_at, active)
         VALUES ($1, $2, $3, $4, $5, $6::char(2), $7, $8, $9, $10, $11,
                 (ST_Area(
                      ST_SetSRID(ST_Multi(ST_GeomFromGeoJSON($12)), 4326)::geography
                  ) / 1000000.0)::numeric(12, 2),
                 ST_SetSRID(ST_Multi(ST_GeomFromGeoJSON($12)), 4326)::geometry(MultiPolygon, 4326),
                 $13, true)
         ON CONFLICT (source_key, external_id, boundary_type) DO UPDATE SET
             city_id = EXCLUDED.city_id,
             name = EXCLUDED.name,
             country_code = EXCLUDED.country_code,
             admin_code = EXCLUDED.admin_code,
             nuts_code = EXCLUDED.nuts_code,
             lau_code = EXCLUDED.lau_code,
             teryt_code = EXCLUDED.teryt_code,
             population = EXCLUDED.population,
             area_km2 = EXCLUDED.area_km2,
             geom = EXCLUDED.geom,
             fetched_at = EXCLUDED.fetched_at,
             active = true",
    )
    .bind(city_id)
    .bind(source_key)
    .bind(boundary.external_id.as_str())
    .bind(boundary.boundary_type.as_str())
    .bind(boundary.name.as_str())
    .bind(boundary.country_code.as_str())
    .bind(boundary.admin_code.as_deref())
    .bind(boundary.nuts_code.as_deref())
    .bind(boundary.lau_code.as_deref())
    .bind(boundary.teryt_code.as_deref())
    .bind(boundary.population)
    .bind(geojson)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn upsert_facility(
    conn: &mut PgConnection,
    source_key: &str,
    facility: &ParsedFacility,
    city_id: Option<i64>,
    fetched_at: DateTime<Utc>,
) -> Result<()> {
    let operator_id: Option<i64> = if let Some(operator_name) = facility.operator_name.as_deref() {
        let external_id = format!("name:{}", slugify(operator_name));
        let operator_type = facility.operator_type.as_deref().unwrap_or("OTHER");
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO network_operators
                 (source_key, external_id, name, normalized_name, operator_type,
                  country_code, fetched_at, active)
             VALUES ($1, $2, $3, rf_unaccent(lower($3)), $4, $5::char(2), $6, true)
             ON CONFLICT (source_key, external_id) DO UPDATE SET
                 name = EXCLUDED.name,
                 normalized_name = EXCLUDED.normalized_name,
                 operator_type = EXCLUDED.operator_type,
                 country_code = EXCLUDED.country_code,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true
             RETURNING id",
        )
        .bind(source_key)
        .bind(external_id)
        .bind(operator_name)
        .bind(operator_type)
        .bind(facility.country_code.as_str())
        .bind(fetched_at)
        .fetch_one(&mut *conn)
        .await?;
        Some(id)
    } else {
        None
    };

    let facility_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_facilities
             (source_key, external_id, name, operator_id, city_id, city_name,
              country_code, facility_type, location, location_precision, status,
              fetched_at, active)
         VALUES ($1, $2, $3, $4, $5, $6, $7::char(2), $8,
                 CASE
                     WHEN $9::double precision IS NOT NULL
                          AND $10::double precision IS NOT NULL
                     THEN ST_SetSRID(ST_MakePoint($10, $9), 4326)::geography
                     ELSE NULL
                 END,
                 $11, $12, $13, true)
         ON CONFLICT (source_key, external_id) DO UPDATE SET
             name = EXCLUDED.name,
             operator_id = EXCLUDED.operator_id,
             city_id = EXCLUDED.city_id,
             city_name = EXCLUDED.city_name,
             country_code = EXCLUDED.country_code,
             facility_type = EXCLUDED.facility_type,
             location = EXCLUDED.location,
             location_precision = EXCLUDED.location_precision,
             status = EXCLUDED.status,
             fetched_at = EXCLUDED.fetched_at,
             active = true
         RETURNING id",
    )
    .bind(source_key)
    .bind(facility.external_id.as_str())
    .bind(facility.name.as_str())
    .bind(operator_id)
    .bind(city_id)
    .bind(facility.city_name.as_deref())
    .bind(facility.country_code.as_str())
    .bind(facility.facility_type.as_str())
    .bind(facility.latitude)
    .bind(facility.longitude)
    .bind(facility.location_precision.as_str())
    .bind(facility.status.as_str())
    .bind(fetched_at)
    .fetch_one(&mut *conn)
    .await?;

    sqlx::query(
        "UPDATE network_facility_operators
         SET active = false
         WHERE facility_id = $1 AND source_key = $2 AND role = 'NETWORK'",
    )
    .bind(facility_id)
    .bind(source_key)
    .execute(&mut *conn)
    .await?;
    if let Some(operator_id) = operator_id {
        sqlx::query(
            "INSERT INTO network_facility_operators
                 (facility_id, operator_id, role, source_key, fetched_at, active)
             VALUES ($1, $2, 'NETWORK', $3, $4, true)
             ON CONFLICT (facility_id, operator_id, role, source_key) DO UPDATE SET
                 fetched_at = EXCLUDED.fetched_at,
                 active = true",
        )
        .bind(facility_id)
        .bind(operator_id)
        .bind(source_key)
        .bind(fetched_at)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

fn push_boundary_geometry_issue(issues: &mut Vec<ImportIssue>, row: usize) {
    issues.push(issue(
        Some(row),
        "invalid_geometry",
        "geometry failed ST_IsValid validation",
    ));
}

#[allow(clippy::too_many_arguments)]
pub async fn import_refs(
    pool: &PgPool,
    source_key: &str,
    kind: RefImportKind,
    format: RefImportFormat,
    bytes: &[u8],
    dataset_name: &str,
    dataset_version: Option<&str>,
    dry_run: bool,
) -> Result<ImportSummary> {
    if dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    let gate = check_source_gate(pool, source_key).await?;
    if gate == SourceGate::NotFound {
        bail!("source not found: {source_key}");
    }
    if !dry_run && gate != SourceGate::Approved {
        bail!(gate_error_message(source_key, gate));
    }

    enum Parsed {
        Cities(Vec<ParsedCity>, Vec<ImportIssue>),
        Boundaries(Vec<ParsedBoundary>, Vec<ImportIssue>),
        Facilities(Vec<ParsedFacility>, Vec<ImportIssue>),
    }

    let parsed = match (kind, format) {
        (RefImportKind::Cities, RefImportFormat::GeoJson) => {
            let (rows, issues) = parse_cities_geojson(bytes)?;
            Parsed::Cities(rows, issues)
        }
        (RefImportKind::Cities, RefImportFormat::Csv) => {
            let (rows, issues) = parse_cities_csv(bytes)?;
            Parsed::Cities(rows, issues)
        }
        (RefImportKind::Boundaries, RefImportFormat::GeoJson) => {
            let (rows, issues) = parse_boundaries_geojson(bytes)?;
            Parsed::Boundaries(rows, issues)
        }
        (RefImportKind::Boundaries, RefImportFormat::Csv) => {
            bail!("boundaries import requires geojson format")
        }
        (RefImportKind::Facilities, RefImportFormat::GeoJson) => {
            let (rows, issues) = parse_facilities_geojson(bytes)?;
            Parsed::Facilities(rows, issues)
        }
        (RefImportKind::Facilities, RefImportFormat::Csv) => {
            bail!("facilities import requires geojson format")
        }
    };

    if dry_run {
        let mut summary = ImportSummary::default();
        match parsed {
            Parsed::Cities(rows, issues) => {
                let mut seen = HashSet::new();
                for city in rows {
                    if !seen.insert(city.external_id.clone()) {
                        summary.skipped += 1;
                        continue;
                    }
                    summary.accepted += 1;
                }
                summary.errors = issues;
            }
            Parsed::Boundaries(rows, issues) => {
                let mut conn = pool.acquire().await?;
                let mut seen = HashSet::new();
                for (index, boundary) in rows.into_iter().enumerate() {
                    let key = format!("{}\u{0}{}", boundary.external_id, boundary.boundary_type);
                    if !seen.insert(key) {
                        summary.skipped += 1;
                        continue;
                    }
                    let geojson = serde_json::to_string(&boundary.geometry_geojson)?;
                    if !geometry_is_valid(&mut conn, &geojson).await? {
                        push_boundary_geometry_issue(&mut summary.errors, index + 1);
                        continue;
                    }
                    summary.accepted += 1;
                }
                summary.errors.extend(issues);
            }
            Parsed::Facilities(rows, issues) => {
                let mut seen = HashSet::new();
                for facility in rows {
                    if !seen.insert(facility.external_id.clone()) {
                        summary.skipped += 1;
                        continue;
                    }
                    summary.accepted += 1;
                }
                summary.errors = issues;
            }
        }
        summary.rejected = summary.errors.len();
        return Ok(summary);
    }

    let mut tx = pool.begin().await?;
    let run_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at)
         VALUES ($1, $2, $3, $4, $5, '{}'::jsonb, 'RUNNING', now())
         RETURNING id",
    )
    .bind(source_key)
    .bind(kind.as_str())
    .bind(dataset_name)
    .bind(dataset_version)
    .bind(sha256_hex(bytes))
    .fetch_one(&mut *tx)
    .await?;

    let mut summary = ImportSummary::default();
    match parsed {
        Parsed::Cities(rows, issues) => {
            summary.errors = issues;
            let fetched_at: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
                .fetch_one(&mut *tx)
                .await?;
            let mut seen = HashSet::new();
            for city in rows {
                if !seen.insert(city.external_id.clone()) {
                    summary.skipped += 1;
                    continue;
                }
                upsert_city(&mut tx, source_key, &city, fetched_at).await?;
                summary.accepted += 1;
            }
        }
        Parsed::Boundaries(rows, issues) => {
            summary.errors = issues;
            let fetched_at: DateTime<Utc> = sqlx::query_scalar(
                "SELECT GREATEST(
                     now(),
                     COALESCE(
                         (SELECT max(fetched_at) FROM network_city_boundaries
                          WHERE source_key = $1),
                         now()
                     ) + interval '1 microsecond'
                 )",
            )
            .bind(source_key)
            .fetch_one(&mut *tx)
            .await?;
            let mut seen = HashSet::new();
            for (index, boundary) in rows.into_iter().enumerate() {
                let key = format!("{}\u{0}{}", boundary.external_id, boundary.boundary_type);
                if !seen.insert(key) {
                    summary.skipped += 1;
                    continue;
                }
                let geojson = serde_json::to_string(&boundary.geometry_geojson)?;
                if !geometry_is_valid(&mut tx, &geojson).await? {
                    push_boundary_geometry_issue(&mut summary.errors, index + 1);
                    continue;
                }
                let city_id = resolve_boundary_city(&mut tx, &boundary).await?;
                upsert_boundary(&mut tx, source_key, &boundary, city_id, fetched_at).await?;
                summary.accepted += 1;
            }
            let deactivated = sqlx::query(
                "UPDATE network_city_boundaries
                 SET active = false
                 WHERE source_key = $1 AND active AND fetched_at < $2",
            )
            .bind(source_key)
            .bind(fetched_at)
            .execute(&mut *tx)
            .await?
            .rows_affected() as usize;
            summary.deactivated = deactivated;
        }
        Parsed::Facilities(rows, issues) => {
            summary.errors = issues;
            let fetched_at: DateTime<Utc> = sqlx::query_scalar(
                "SELECT GREATEST(
                     now(),
                     COALESCE(
                         (SELECT max(fetched_at) FROM network_facilities
                          WHERE source_key = $1),
                         now()
                     ) + interval '1 microsecond'
                 )",
            )
            .bind(source_key)
            .fetch_one(&mut *tx)
            .await?;
            let mut seen = HashSet::new();
            for facility in rows {
                if !seen.insert(facility.external_id.clone()) {
                    summary.skipped += 1;
                    continue;
                }
                let city_id = resolve_facility_city(&mut tx, &facility).await?;
                upsert_facility(&mut tx, source_key, &facility, city_id, fetched_at).await?;
                summary.accepted += 1;
            }
            let deactivated = sqlx::query(
                "UPDATE network_facilities
                 SET active = false
                 WHERE source_key = $1 AND active AND fetched_at < $2",
            )
            .bind(source_key)
            .bind(fetched_at)
            .execute(&mut *tx)
            .await?
            .rows_affected() as usize;
            summary.deactivated = deactivated;
        }
    }
    summary.rejected = summary.errors.len();

    let record_counts = json!({
        "accepted": summary.accepted,
        "rejected": summary.rejected,
        "skipped": summary.skipped,
        "deactivated": summary.deactivated,
    });
    sqlx::query(
        "UPDATE network_import_runs
         SET status = 'SUCCEEDED', record_counts = $2, finished_at = now()
         WHERE id = $1",
    )
    .bind(run_id)
    .bind(record_counts)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(summary)
}

#[allow(clippy::too_many_arguments)]
pub async fn record_failed_run(
    pool: &PgPool,
    source_key: &str,
    kind: RefImportKind,
    bytes: &[u8],
    dataset_name: &str,
    dataset_version: Option<&str>,
    error: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, error, started_at, finished_at)
         VALUES ($1, $2, $3, $4, $5, '{}'::jsonb, 'FAILED', $6, now(), now())",
    )
    .bind(source_key)
    .bind(kind.as_str())
    .bind(dataset_name)
    .bind(dataset_version)
    .bind(sha256_hex(bytes))
    .bind(sanitize_error(error))
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BOUNDARIES: &[u8] = include_bytes!("../tests/fixtures/network/boundaries.geojson");
    const FACILITIES: &[u8] = include_bytes!("../tests/fixtures/network/facilities.geojson");
    const CITIES: &[u8] = include_bytes!("../tests/fixtures/network/cities.geojson");

    fn collection(features: Vec<Value>) -> Vec<u8> {
        serde_json::to_vec(&json!({"type": "FeatureCollection", "features": features})).unwrap()
    }

    fn valid_polygon() -> Value {
        json!({
            "type": "Polygon",
            "coordinates": [[[21.0, 52.2], [21.1, 52.2], [21.1, 52.3], [21.0, 52.3], [21.0, 52.2]]]
        })
    }

    fn codes(issues: &[ImportIssue]) -> Vec<&str> {
        issues.iter().map(|issue| issue.code.as_str()).collect()
    }

    #[test]
    fn boundary_fixture_parses_normalizes_geometry_and_drops_contacts() {
        let (rows, issues) = parse_boundaries_geojson(BOUNDARIES).expect("fixture parses");
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(rows.len(), 2);

        let first = &rows[0];
        assert_eq!(first.external_id, "osm-boundary-1");
        assert_eq!(first.name, "Warszawa Testowa");
        assert_eq!(first.boundary_type, "ADMIN");
        assert_eq!(first.country_code, "PL");
        assert_eq!(first.admin_code.as_deref(), Some("PL-TST"));
        assert_eq!(first.nuts_code.as_deref(), Some("PL91"));
        assert_eq!(first.lau_code.as_deref(), Some("PL-TST-1"));
        assert_eq!(first.teryt_code.as_deref(), Some("9999991"));
        assert_eq!(first.population, Some(100000));
        assert_eq!(first.city_ref.as_deref(), Some("city-warszawa-test"));
        assert_eq!(first.geometry_geojson["type"], "MultiPolygon");
        assert_eq!(first.geometry_geojson["coordinates"][0][0][0][0], 21.0);

        let second = &rows[1];
        assert_eq!(second.external_id, "osm-boundary-2");
        assert_eq!(second.boundary_type, "URBAN_AREA");
        assert_eq!(second.geometry_geojson["type"], "MultiPolygon");
        assert!(second.city_ref.is_none());

        let debug = format!("{rows:?}");
        for forbidden in [
            "leak@example.invalid",
            "+48 000 000 000",
            "Forbidden Person",
            "person@example.invalid",
            "forbidden@example.invalid",
            "phone",
            "email",
            "contact",
        ] {
            assert!(
                !debug.contains(forbidden),
                "raw contact leaked: {forbidden}"
            );
        }
    }

    #[test]
    fn boundaries_reject_invalid_geometry_country_ids_and_types() {
        let bytes = collection(vec![
            json!({
                "type": "Feature",
                "geometry": valid_polygon(),
                "properties": {
                    "name": "No Id",
                    "boundary_type": "ADMIN",
                    "country_code": "PL"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": valid_polygon(),
                "properties": {
                    "external_id": "b-2",
                    "name": "Unknown Country",
                    "boundary_type": "ADMIN",
                    "country_code": "ZZ"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": {"type": "Point", "coordinates": [21.0, 52.2]},
                "properties": {
                    "external_id": "b-3",
                    "name": "Bad Geometry",
                    "boundary_type": "ADMIN",
                    "country_code": "PL"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": valid_polygon(),
                "properties": {
                    "external_id": "b-4",
                    "name": "Bad Type",
                    "boundary_type": "REGION",
                    "country_code": "PL"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": valid_polygon(),
                "properties": {
                    "external_id": "b-5",
                    "boundary_type": "ADMIN",
                    "country_code": "PL"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[[200.0, 52.2], [21.1, 52.2], [21.1, 52.3], [200.0, 52.2]]]
                },
                "properties": {
                    "external_id": "b-6",
                    "name": "Out Of Range",
                    "boundary_type": "ADMIN",
                    "country_code": "PL"
                }
            }),
        ]);

        let (rows, issues) = parse_boundaries_geojson(&bytes).expect("valid feature collection");
        assert!(rows.is_empty());
        assert_eq!(
            codes(&issues),
            vec![
                "missing_external_id",
                "invalid_country_code",
                "invalid_geometry",
                "invalid_boundary_type",
                "missing_name",
                "invalid_geometry",
            ]
        );
        assert_eq!(
            issues.iter().map(|issue| issue.row).collect::<Vec<_>>(),
            vec![Some(1), Some(2), Some(3), Some(4), Some(5), Some(6)]
        );

        assert!(parse_boundaries_geojson(b"{not json").is_err());
        assert!(parse_boundaries_geojson(b"[]").is_err());
    }

    #[test]
    fn facility_fixture_maps_osm_building_tags_and_drops_contacts() {
        let (rows, issues) = parse_facilities_geojson(FACILITIES).expect("fixture parses");
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(rows.len(), 2);

        let first = &rows[0];
        assert_eq!(first.external_id, "osm-fac-1");
        assert_eq!(first.name, "Test Data Center One");
        assert_eq!(first.operator_name.as_deref(), Some("TestNet Operator"));
        assert_eq!(first.operator_type.as_deref(), Some("OTHER"));
        assert_eq!(first.facility_type, "DATACENTER");
        assert_eq!(first.status, "ACTIVE");
        assert_eq!(first.country_code, "PL");
        assert_eq!(first.location_precision, "EXACT_PUBLIC");
        assert_eq!(first.city_ref.as_deref(), Some("city-warszawa-test"));
        assert_eq!(first.city_name.as_deref(), Some("Warszawa Testowa"));
        assert_eq!(first.latitude, Some(52.24));
        assert_eq!(first.longitude, Some(21.03));

        let second = &rows[1];
        assert_eq!(second.external_id, "osm-fac-2");
        assert_eq!(second.facility_type, "DATACENTER");
        assert_eq!(second.status, "PLANNED");
        assert_eq!(second.operator_type.as_deref(), Some("FACILITY_OPERATOR"));
        assert_eq!(second.location_precision, "CITY");
        assert_eq!(second.city_name.as_deref(), Some("Kraków Testowy"));
        assert!(second.latitude.is_none());
        assert!(second.longitude.is_none());

        let debug = format!("{rows:?}");
        for forbidden in [
            "leak@example.invalid",
            "+48 000 000 000",
            "Forbidden Person",
            "person@example.invalid",
            "forbidden@example.invalid",
            "phone",
            "email",
            "contact",
        ] {
            assert!(
                !debug.contains(forbidden),
                "raw contact leaked: {forbidden}"
            );
        }
    }

    #[test]
    fn facilities_reject_invalid_types_status_precision_operator_and_coords() {
        let point = |lon: f64, lat: f64| json!({"type": "Point", "coordinates": [lon, lat]});
        let bytes = collection(vec![
            json!({
                "type": "Feature",
                "geometry": point(21.0, 52.2),
                "properties": {
                    "external_id": "f-1",
                    "name": "Bad Facility Type",
                    "country_code": "PL",
                    "facility_type": "NUCLEAR",
                    "status": "ACTIVE",
                    "location_precision": "UNKNOWN"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": point(21.0, 52.2),
                "properties": {
                    "external_id": "f-2",
                    "name": "Bad Status",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "OPEN",
                    "location_precision": "UNKNOWN"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": point(21.0, 52.2),
                "properties": {
                    "external_id": "f-3",
                    "name": "Bad Precision",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "ROOFTOP"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": point(21.0, 52.2),
                "properties": {
                    "external_id": "f-4",
                    "name": "Bad Operator Type",
                    "operator_name": "Operator",
                    "operator_type": "PERSON",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "UNKNOWN"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": point(200.0, 52.2),
                "properties": {
                    "external_id": "f-5",
                    "name": "Bad Coords",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "EXACT_PUBLIC"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": point(21.0, 52.2),
                "properties": {
                    "name": "Missing Id",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "UNKNOWN"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": point(21.0, 52.2),
                "properties": {
                    "external_id": "f-7",
                    "country_code": "PL",
                    "facility_type": "OTHER",
                    "status": "ACTIVE",
                    "location_precision": "UNKNOWN"
                }
            }),
        ]);

        let (rows, issues) = parse_facilities_geojson(&bytes).expect("valid feature collection");
        assert!(rows.is_empty());
        assert_eq!(
            codes(&issues),
            vec![
                "invalid_facility_type",
                "invalid_status",
                "invalid_location_precision",
                "invalid_operator_type",
                "invalid_coordinates",
                "missing_external_id",
                "missing_name",
            ]
        );
    }

    #[test]
    fn cities_geojson_fixture_parses_and_rejects_invalid_rows() {
        let (rows, issues) = parse_cities_geojson(CITIES).expect("fixture parses");
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].external_id, "city-warszawa-test");
        assert_eq!(rows[0].name, "Warszawa Testowa");
        assert_eq!(rows[0].country_code, "PL");
        assert_eq!(rows[0].latitude, 52.25);
        assert_eq!(rows[0].longitude, 21.05);
        assert_eq!(rows[0].population, Some(100000));
        assert_eq!(rows[0].population_year, Some(2024));
        assert_eq!(rows[0].timezone.as_deref(), Some("Europe/Warsaw"));
        assert_eq!(rows[1].name, "Kraków Testowy");

        let debug = format!("{rows:?}");
        for forbidden in [
            "leak@example.invalid",
            "+48 000 000 000",
            "Forbidden Person",
            "person@example.invalid",
            "forbidden@example.invalid",
            "phone",
            "email",
            "contact",
        ] {
            assert!(
                !debug.contains(forbidden),
                "raw contact leaked: {forbidden}"
            );
        }

        let bytes = collection(vec![
            json!({
                "type": "Feature",
                "geometry": {"type": "Point", "coordinates": [21.05, 52.25]},
                "properties": {
                    "external_id": "c-bad-country",
                    "name": "Bad Country",
                    "country_code": "ZZ"
                }
            }),
            json!({
                "type": "Feature",
                "geometry": {"type": "Point", "coordinates": [21.05, 95.0]},
                "properties": {
                    "external_id": "c-bad-coords",
                    "name": "Bad Coords",
                    "country_code": "PL"
                }
            }),
        ]);
        let (_, issues) = parse_cities_geojson(&bytes).expect("feature collection");
        assert_eq!(
            codes(&issues),
            vec!["invalid_country_code", "invalid_coordinates"]
        );
    }

    #[test]
    fn cities_csv_parses_allowlisted_columns_and_ignores_contact_columns() {
        let csv = concat!(
            "external_id,name,country_code,latitude,longitude,population,population_year,timezone,email,phone,contact\n",
            "city-csv-1,Kraków Testowy,PL,50.05,19.95,50000,2023,Europe/Warsaw,leak@example.invalid,+48 000,secret-contact\n",
            "city-csv-2,Warszawa Testowa,PL,52.25,21.05,,,,,,\n",
            "city-bad-1,Bad Country,ZZ,50.0,20.0,1,2020,,,,\n",
            "city-bad-2,,PL,50.0,20.0,,,,,\n",
            "city-bad-3,Bad Coords,PL,95.0,20.0,,,,,\n",
            "city-bad-4,Bad Year,PL,50.0,20.0,10,1700,,,,\n",
            "city-bad-5,Bad Population,PL,50.0,20.0,-1,2020,,,,\n"
        );

        let (rows, issues) = parse_cities_csv(csv.as_bytes()).expect("csv parses");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].external_id, "city-csv-1");
        assert_eq!(rows[0].name, "Kraków Testowy");
        assert_eq!(rows[0].country_code, "PL");
        assert_eq!(rows[0].latitude, 50.05);
        assert_eq!(rows[0].longitude, 19.95);
        assert_eq!(rows[0].population, Some(50000));
        assert_eq!(rows[0].population_year, Some(2023));
        assert_eq!(rows[0].timezone.as_deref(), Some("Europe/Warsaw"));
        assert!(rows[0].city_ref.is_none());
        assert_eq!(rows[1].external_id, "city-csv-2");
        assert!(rows[1].population.is_none());
        assert!(rows[1].population_year.is_none());
        assert!(rows[1].timezone.is_none());

        assert_eq!(
            codes(&issues),
            vec![
                "invalid_country_code",
                "missing_name",
                "invalid_coordinates",
                "invalid_population_year",
                "invalid_population",
            ]
        );
        assert_eq!(
            issues.iter().map(|issue| issue.row).collect::<Vec<_>>(),
            vec![Some(4), Some(5), Some(6), Some(7), Some(8)]
        );
        let debug = format!("{rows:?} {issues:?}");
        for forbidden in [
            "leak@example.invalid",
            "+48 000",
            "secret-contact",
            "email",
            "phone",
            "contact",
        ] {
            assert!(
                !debug.contains(forbidden),
                "raw contact leaked: {forbidden}"
            );
        }

        assert!(parse_cities_csv(b"external_id,name,country_code,latitude\nx,y,PL,50\n").is_err());
        assert!(parse_cities_csv(b"").is_err());
    }

    #[test]
    fn gate_error_message_is_exact_blocked_key() {
        assert_eq!(
            gate_error_message("TEST_PENDING", SourceGate::Pending),
            "source gate blocked: TEST_PENDING"
        );
        assert_eq!(
            gate_error_message("OSM", SourceGate::Disabled),
            "source gate blocked: OSM"
        );
    }
}
