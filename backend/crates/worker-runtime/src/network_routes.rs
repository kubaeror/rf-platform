use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value};

use crate::network_refs::ImportIssue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum RouteImportFormat {
    #[value(name = "json")]
    Json,
    #[value(name = "geojson")]
    GeoJson,
    #[value(name = "csv-dir")]
    CsvDir,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RouteImportManifest {
    pub dataset_version: Option<String>,
    pub landing_points: Vec<ParsedLandingPoint>,
    pub routes: Vec<ParsedRoute>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLandingPoint {
    pub external_id: String,
    pub name: String,
    pub scope: String,
    pub country_code: Option<String>,
    pub external_country_code: Option<String>,
    pub external_country_name: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub precision: String,
    pub city_ref: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedRoute {
    pub external_id: String,
    pub name: String,
    pub route_type: String,
    pub status: String,
    pub cross_border: Option<bool>,
    pub owners: Vec<String>,
    pub length_km: Option<f64>,
    pub capacity_gbps: Option<f64>,
    pub fiber_pairs: Option<i16>,
    pub rfs_year: Option<i16>,
    pub confidence: String,
    pub landings: Vec<String>,
    pub segments: Vec<ParsedSegment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointKind {
    City,
    Landing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointRef {
    pub kind: EndpointKind,
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSegment {
    pub external_id: Option<String>,
    pub from: EndpointRef,
    pub to: EndpointRef,
    pub geometry: Option<Vec<(f64, f64)>>,
    pub geometry_kind: Option<String>,
    pub is_approximate: Option<bool>,
    pub confidence: String,
}

const SCOPES: &[&str] = &["EUROPE", "EXTERNAL"];
const PRECISIONS: &[&str] = &["EXACT_PUBLIC", "APPROXIMATE", "CITY", "UNKNOWN"];
const STATUSES: &[&str] = &[
    "ACTIVE",
    "PLANNED",
    "UNDER_CONSTRUCTION",
    "DECOMMISSIONED",
    "UNKNOWN",
];
const ROUTE_TYPES: &[&str] = &["TERRESTRIAL_FIBER", "SUBMARINE_CABLE"];
const CONFIDENCES: &[&str] = &["HIGH", "MEDIUM", "LOW", "UNKNOWN"];
const GEOMETRY_KINDS: &[&str] = &[
    "SOURCE_GEOMETRY",
    "SIMPLIFIED_GEOMETRY",
    "STRAIGHT_APPROX",
    "CURVED_APPROX",
];

fn is_supported_country(value: &str) -> bool {
    crate::network_sources::is_supported_country_code(value)
}

fn valid_country_shape(value: &str) -> bool {
    value.len() == 2
        && value
            .chars()
            .all(|character| character.is_ascii_alphabetic())
}

/// Reads an optional string field. Missing or null values yield `None`; string
/// values are trimmed, and a whitespace-only string is normalized to `None`
/// rather than rejected. Non-string JSON values are rejected.
fn optional_string(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<String>> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(_) => bail!("{context}: field {key} must be a string"),
    }
}

fn required_string(object: &Map<String, Value>, key: &str, context: &str) -> Result<String> {
    match object.get(key) {
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                bail!("{context}: missing required field {key}");
            }
            Ok(trimmed.to_string())
        }
        Some(Value::Null) | None => bail!("{context}: missing required field {key}"),
        Some(_) => bail!("{context}: field {key} must be a string"),
    }
}

fn optional_bool(object: &Map<String, Value>, key: &str, context: &str) -> Result<Option<bool>> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => bail!("{context}: field {key} must be a boolean"),
    }
}

fn optional_nonnegative_number(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<f64>> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            let value = number
                .as_f64()
                .ok_or_else(|| anyhow!("{context}: field {key} must be a number"))?;
            if !value.is_finite() || value < 0.0 {
                bail!("{context}: field {key} is out of range");
            }
            Ok(Some(value))
        }
        Some(_) => bail!("{context}: field {key} must be a number"),
    }
}

fn optional_integer(object: &Map<String, Value>, key: &str, context: &str) -> Result<Option<i64>> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    match value {
        Value::Null => Ok(None),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                return Ok(Some(integer));
            }
            if let Some(integer) = number.as_u64() {
                let converted = i64::try_from(integer)
                    .map_err(|_| anyhow!("{context}: field {key} is out of range"))?;
                return Ok(Some(converted));
            }
            if let Some(float) = number.as_f64()
                && float.is_finite()
                && float.fract() == 0.0
                && float >= i64::MIN as f64
                && float <= i64::MAX as f64
            {
                return Ok(Some(float as i64));
            }
            bail!("{context}: field {key} must be an integer")
        }
        _ => bail!("{context}: field {key} must be an integer"),
    }
}

fn optional_fiber_pairs(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<i16>> {
    match optional_integer(object, key, context)? {
        None => Ok(None),
        Some(value) if (1..=32767).contains(&value) => Ok(Some(value as i16)),
        Some(_) => bail!("{context}: field {key} is out of range"),
    }
}

fn optional_rfs_year(object: &Map<String, Value>, key: &str, context: &str) -> Result<Option<i16>> {
    match optional_integer(object, key, context)? {
        None => Ok(None),
        Some(value) if (1950..=2100).contains(&value) => Ok(Some(value as i16)),
        Some(_) => bail!("{context}: field {key} is out of range"),
    }
}

fn validate_coordinate_pair(lon: f64, lat: f64, column: &str, context: &str) -> Result<()> {
    if crate::network_geo::validate_longitude(lon).is_err() {
        bail!("{context}: invalid {column} longitude");
    }
    if crate::network_geo::validate_latitude(lat).is_err() {
        bail!("{context}: invalid {column} latitude");
    }
    Ok(())
}

fn parse_coordinate_pair(value: &Value, context: &str) -> Result<(f64, f64)> {
    let pair = value
        .as_array()
        .ok_or_else(|| anyhow!("{context}: coordinate must be an array"))?;
    if pair.len() < 2 {
        bail!("{context}: coordinate needs longitude and latitude");
    }
    let lon = pair[0]
        .as_f64()
        .ok_or_else(|| anyhow!("{context}: longitude must be a number"))?;
    let lat = pair[1]
        .as_f64()
        .ok_or_else(|| anyhow!("{context}: latitude must be a number"))?;
    validate_coordinate_pair(lon, lat, "geometry", context)?;
    Ok((lon, lat))
}

fn parse_line_coordinates(value: &Value, context: &str) -> Result<Vec<(f64, f64)>> {
    let positions = value
        .as_array()
        .ok_or_else(|| anyhow!("{context}: LineString coordinates must be an array"))?;
    if positions.is_empty() {
        bail!("{context}: LineString coordinates must not be empty");
    }
    let mut points = Vec::with_capacity(positions.len());
    for position in positions {
        points.push(parse_coordinate_pair(position, context)?);
    }
    if points.len() < 2 {
        bail!("{context}: LineString requires at least 2 points");
    }
    Ok(points)
}

type ParsedGeometryLines = (String, Vec<Vec<(f64, f64)>>);

fn parse_geometry_lines(geometry: &Value, context: &str) -> Result<ParsedGeometryLines> {
    let object = geometry
        .as_object()
        .ok_or_else(|| anyhow!("{context}: geometry must be an object"))?;
    let geometry_type = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("{context}: geometry type missing"))?;
    let coordinates = object
        .get("coordinates")
        .ok_or_else(|| anyhow!("{context}: geometry coordinates missing"))?;
    match geometry_type {
        "LineString" => Ok((
            "LineString".to_string(),
            vec![parse_line_coordinates(coordinates, context)?],
        )),
        "MultiLineString" => {
            let lines = coordinates.as_array().ok_or_else(|| {
                anyhow!("{context}: MultiLineString coordinates must be an array")
            })?;
            if lines.is_empty() {
                bail!("{context}: MultiLineString must not be empty");
            }
            let mut parsed = Vec::with_capacity(lines.len());
            for line in lines {
                parsed.push(parse_line_coordinates(line, context)?);
            }
            Ok(("MultiLineString".to_string(), parsed))
        }
        _ => bail!("{context}: geometry type must be LineString or MultiLineString"),
    }
}

fn parse_manifest_geometry(
    object: &Map<String, Value>,
    context: &str,
) -> Result<Option<Vec<(f64, f64)>>> {
    let Some(value) = object.get("geometry") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let geometry = value
        .as_object()
        .ok_or_else(|| anyhow!("{context}: geometry must be an object"))?;
    if geometry.get("type").and_then(Value::as_str) != Some("LineString") {
        bail!("{context}: geometry must be a single LineString");
    }
    let coordinates = geometry
        .get("coordinates")
        .ok_or_else(|| anyhow!("{context}: geometry coordinates missing"))?;
    Ok(Some(parse_line_coordinates(coordinates, context)?))
}

fn parse_endpoint_ref(value: Option<&Value>, context: &str) -> Result<EndpointRef> {
    let object = value
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("{context}: endpoint must be an object"))?;
    let kind_raw = required_string(object, "kind", context)?;
    let kind = match kind_raw.to_ascii_lowercase().as_str() {
        "city" => EndpointKind::City,
        "landing" => EndpointKind::Landing,
        _ => bail!("{context}: endpoint kind must be city or landing"),
    };
    let reference = required_string(object, "ref", context)?;
    Ok(EndpointRef { kind, reference })
}

fn parse_manifest_segment(object: &Map<String, Value>, context: &str) -> Result<ParsedSegment> {
    let external_id = optional_string(object, "external_id", context)?;
    let from = parse_endpoint_ref(object.get("from"), &format!("{context}.from"))?;
    let to = parse_endpoint_ref(object.get("to"), &format!("{context}.to"))?;
    let geometry = parse_manifest_geometry(object, context)?;
    let geometry_kind =
        optional_string(object, "geometry_kind", context)?.map(|value| value.to_ascii_uppercase());
    if let Some(kind) = geometry_kind.as_deref()
        && !GEOMETRY_KINDS.contains(&kind)
    {
        bail!("{context}: geometry_kind is not allowlisted");
    }
    let is_approximate = optional_bool(object, "is_approximate", context)?;
    let (geometry_kind, is_approximate) = match &geometry {
        Some(_) => {
            let kind = geometry_kind.as_deref().ok_or_else(|| {
                anyhow!("{context}: geometry_kind is required when geometry is present")
            })?;
            if !matches!(kind, "SOURCE_GEOMETRY" | "SIMPLIFIED_GEOMETRY") {
                bail!("{context}: geometry_kind must be SOURCE_GEOMETRY or SIMPLIFIED_GEOMETRY");
            }
            if is_approximate == Some(true) {
                bail!("{context}: is_approximate must be false when geometry is present");
            }
            (Some(kind.to_string()), is_approximate)
        }
        None => {
            let kind = geometry_kind.as_deref().ok_or_else(|| {
                anyhow!("{context}: geometry_kind is required when geometry is missing")
            })?;
            if !matches!(kind, "STRAIGHT_APPROX" | "CURVED_APPROX") {
                bail!("{context}: geometry is required for SOURCE_GEOMETRY/SIMPLIFIED_GEOMETRY");
            }
            if is_approximate != Some(true) {
                bail!("{context}: is_approximate must be true when geometry is missing");
            }
            (Some(kind.to_string()), Some(true))
        }
    };
    let confidence = required_string(object, "confidence", context)?.to_ascii_uppercase();
    if !CONFIDENCES.contains(&confidence.as_str()) {
        bail!("{context}: confidence is not allowlisted");
    }
    Ok(ParsedSegment {
        external_id,
        from,
        to,
        geometry,
        geometry_kind,
        is_approximate,
        confidence,
    })
}

fn parse_manifest_landing(value: &Value, context: &str) -> Result<ParsedLandingPoint> {
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("{context}: landing point must be an object"))?;
    let external_id = required_string(object, "external_id", context)?;
    let name = required_string(object, "name", context)?;
    let scope = optional_string(object, "scope", context)?
        .unwrap_or_else(|| "EUROPE".to_string())
        .to_ascii_uppercase();
    if !SCOPES.contains(&scope.as_str()) {
        bail!("{context}: landing scope is not allowlisted");
    }
    let country_code =
        optional_string(object, "country_code", context)?.map(|value| value.to_ascii_uppercase());
    let external_country_code = optional_string(object, "external_country_code", context)?
        .map(|value| value.to_ascii_uppercase());
    let external_country_name = optional_string(object, "external_country_name", context)?;
    match scope.as_str() {
        "EUROPE" => {
            let Some(country) = country_code.as_deref() else {
                bail!("{context}: EUROPE landing requires country_code");
            };
            if !valid_country_shape(country) || !is_supported_country(country) {
                bail!("{context}: country_code is not in geo_countries");
            }
            if external_country_code.is_some() || external_country_name.is_some() {
                bail!("{context}: EUROPE landing must not have external country fields");
            }
        }
        "EXTERNAL" => {
            if country_code.is_some() {
                bail!("{context}: EXTERNAL landing must not have country_code");
            }
            let Some(country) = external_country_code.as_deref() else {
                bail!("{context}: EXTERNAL landing requires external_country_code");
            };
            if !valid_country_shape(country) {
                bail!("{context}: external_country_code must be a two-letter code");
            }
            if external_country_name.is_none() {
                bail!("{context}: EXTERNAL landing requires external_country_name");
            }
        }
        _ => unreachable!("scope allowlist checked above"),
    }
    let precision = required_string(object, "precision", context)?.to_ascii_uppercase();
    if !PRECISIONS.contains(&precision.as_str()) {
        bail!("{context}: precision is not allowlisted");
    }
    let latitude = match object.get("lat") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(
            number
                .as_f64()
                .ok_or_else(|| anyhow!("{context}: lat must be a number"))?,
        ),
        Some(_) => bail!("{context}: lat must be a number"),
    };
    let longitude = match object.get("lon") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(
            number
                .as_f64()
                .ok_or_else(|| anyhow!("{context}: lon must be a number"))?,
        ),
        Some(_) => bail!("{context}: lon must be a number"),
    };
    if let Some(lat) = latitude
        && crate::network_geo::validate_latitude(lat).is_err()
    {
        bail!("{context}: invalid landing latitude");
    }
    if let Some(lon) = longitude
        && crate::network_geo::validate_longitude(lon).is_err()
    {
        bail!("{context}: invalid landing longitude");
    }
    match precision.as_str() {
        "EXACT_PUBLIC" | "APPROXIMATE" => {
            if latitude.is_none() || longitude.is_none() {
                bail!("{context}: precision requires latitude and longitude");
            }
        }
        "CITY" | "UNKNOWN" => {
            if latitude.is_some() || longitude.is_some() {
                bail!("{context}: precision must not include coordinates");
            }
        }
        _ => unreachable!("precision allowlist checked above"),
    }
    let city_ref = optional_string(object, "city_ref", context)?;
    if scope == "EXTERNAL" && city_ref.is_some() {
        bail!("{context}: EXTERNAL landing must not have city_ref");
    }
    let status = required_string(object, "status", context)?.to_ascii_uppercase();
    if !STATUSES.contains(&status.as_str()) {
        bail!("{context}: status is not allowlisted");
    }
    Ok(ParsedLandingPoint {
        external_id,
        name,
        scope,
        country_code,
        external_country_code,
        external_country_name,
        latitude,
        longitude,
        precision,
        city_ref,
        status,
    })
}

fn parse_manifest_owners(object: &Map<String, Value>, context: &str) -> Result<Vec<String>> {
    let value = object
        .get("owners")
        .ok_or_else(|| anyhow!("{context}: missing required field owners"))?;
    let array = value
        .as_array()
        .ok_or_else(|| anyhow!("{context}: owners must be an array of strings"))?;
    let mut raw = Vec::with_capacity(array.len());
    for item in array {
        let owner = item
            .as_str()
            .ok_or_else(|| anyhow!("{context}: owners must be an array of strings"))?;
        raw.push(owner.to_string());
    }
    normalize_owners(raw).map_err(|error| anyhow!("{context}: {error}"))
}

fn parse_manifest_route(value: &Value, context: &str) -> Result<ParsedRoute> {
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("{context}: route must be an object"))?;
    let external_id = required_string(object, "external_id", context)?;
    let name = required_string(object, "name", context)?;
    let route_type = required_string(object, "route_type", context)?.to_ascii_uppercase();
    if !ROUTE_TYPES.contains(&route_type.as_str()) {
        bail!("{context}: route_type is not allowlisted");
    }
    let status = required_string(object, "status", context)?.to_ascii_uppercase();
    if !STATUSES.contains(&status.as_str()) {
        bail!("{context}: status is not allowlisted");
    }
    let cross_border = optional_bool(object, "cross_border", context)?;
    let owners = parse_manifest_owners(object, context)?;
    let length_km = optional_nonnegative_number(object, "length_km", context)?;
    let capacity_gbps = optional_nonnegative_number(object, "capacity_gbps", context)?;
    let fiber_pairs = optional_fiber_pairs(object, "fiber_pairs", context)?;
    let rfs_year = optional_rfs_year(object, "rfs_year", context)?;
    let confidence = required_string(object, "confidence", context)?.to_ascii_uppercase();
    if !CONFIDENCES.contains(&confidence.as_str()) {
        bail!("{context}: confidence is not allowlisted");
    }
    let landings_value = object
        .get("landings")
        .ok_or_else(|| anyhow!("{context}: missing required field landings"))?;
    let landings_array = landings_value
        .as_array()
        .ok_or_else(|| anyhow!("{context}: landings must be an array of strings"))?;
    let mut landings = Vec::with_capacity(landings_array.len());
    for item in landings_array {
        let landing = item
            .as_str()
            .ok_or_else(|| anyhow!("{context}: landings must be an array of strings"))?
            .trim();
        if landing.is_empty() {
            bail!("{context}: landing reference must not be empty");
        }
        landings.push(landing.to_string());
    }
    let segments_value = object
        .get("segments")
        .ok_or_else(|| anyhow!("{context}: missing required field segments"))?;
    let segments_array = segments_value
        .as_array()
        .ok_or_else(|| anyhow!("{context}: segments must be an array"))?;
    let mut segments = Vec::with_capacity(segments_array.len());
    for (index, item) in segments_array.iter().enumerate() {
        let segment_context = format!("{context}.segments[{index}]");
        segments.push(parse_manifest_segment(
            item.as_object()
                .ok_or_else(|| anyhow!("{segment_context}: segment must be an object"))?,
            &segment_context,
        )?);
    }
    Ok(ParsedRoute {
        external_id,
        name,
        route_type,
        status,
        cross_border,
        owners,
        length_km,
        capacity_gbps,
        fiber_pairs,
        rfs_year,
        confidence,
        landings,
        segments,
    })
}

pub fn parse_manifest_json(bytes: &[u8]) -> Result<RouteImportManifest> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| anyhow!("invalid route manifest json"))?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("route manifest root must be an object"))?;
    let dataset_version = optional_string(object, "dataset_version", "manifest")?;
    let landing_points_value = object
        .get("landing_points")
        .ok_or_else(|| anyhow!("manifest: missing required field landing_points"))?;
    let landing_points_array = landing_points_value
        .as_array()
        .ok_or_else(|| anyhow!("manifest: landing_points must be an array"))?;
    let mut landing_points = Vec::with_capacity(landing_points_array.len());
    for (index, item) in landing_points_array.iter().enumerate() {
        let context = format!("landing_points[{index}]");
        landing_points.push(parse_manifest_landing(item, &context)?);
    }
    let routes_value = object
        .get("routes")
        .ok_or_else(|| anyhow!("manifest: missing required field routes"))?;
    let routes_array = routes_value
        .as_array()
        .ok_or_else(|| anyhow!("manifest: routes must be an array"))?;
    let mut routes = Vec::with_capacity(routes_array.len());
    for (index, item) in routes_array.iter().enumerate() {
        let context = format!("routes[{index}]");
        routes.push(parse_manifest_route(item, &context)?);
    }
    Ok(RouteImportManifest {
        dataset_version,
        landing_points,
        routes,
    })
}

fn parse_geojson_owners(properties: &Map<String, Value>, context: &str) -> Result<Vec<String>> {
    match properties.get("owners") {
        None | Some(Value::Null) => normalize_owners(Vec::new()),
        Some(Value::Array(items)) => {
            let mut raw = Vec::with_capacity(items.len());
            for item in items {
                let owner = item
                    .as_str()
                    .ok_or_else(|| anyhow!("{context}: owners must contain only strings"))?;
                raw.push(owner.to_string());
            }
            normalize_owners(raw).map_err(|error| anyhow!("{context}: {error}"))
        }
        Some(Value::String(raw)) => normalize_owners(raw.split(';').map(str::to_string).collect())
            .map_err(|error| anyhow!("{context}: {error}")),
        Some(_) => {
            bail!("{context}: owners must be an array of strings or a semicolon-separated string")
        }
    }
}

fn parse_geojson_landings(properties: &Map<String, Value>, context: &str) -> Result<Vec<String>> {
    match properties.get("landings") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut landings = Vec::with_capacity(items.len());
            for item in items {
                let landing = item
                    .as_str()
                    .ok_or_else(|| anyhow!("{context}: landings must be an array of strings"))?
                    .trim();
                if landing.is_empty() {
                    bail!("{context}: landing reference must not be empty");
                }
                landings.push(landing.to_string());
            }
            Ok(landings)
        }
        Some(_) => bail!("{context}: landings must be an array of strings"),
    }
}

fn parse_route_feature(feature: &Value, feature_number: usize) -> Result<ParsedRoute> {
    let context = format!("feature {feature_number}");
    let feature_object = feature
        .as_object()
        .ok_or_else(|| anyhow!("{context}: feature must be an object"))?;
    if feature_object.get("type").and_then(Value::as_str) != Some("Feature") {
        bail!("{context}: feature type must be \"Feature\"");
    }
    let empty = Map::new();
    let properties = match feature_object.get("properties") {
        Some(Value::Object(object)) => object,
        Some(Value::Null) | None => &empty,
        Some(_) => bail!("{context}: properties must be an object"),
    };
    let geometry = feature_object
        .get("geometry")
        .ok_or_else(|| anyhow!("{context}: geometry is required"))?;
    let (geometry_type, lines) = parse_geometry_lines(geometry, &context)?;
    let external_id = required_string(properties, "external_id", &context)?;
    let name = required_string(properties, "name", &context)?;
    let route_type = required_string(properties, "route_type", &context)?.to_ascii_uppercase();
    if !ROUTE_TYPES.contains(&route_type.as_str()) {
        bail!("{context}: route_type is not allowlisted");
    }
    let status = match optional_string(properties, "status", &context)? {
        Some(raw) => {
            let value = raw.to_ascii_uppercase();
            if !STATUSES.contains(&value.as_str()) {
                bail!("{context}: status is not allowlisted");
            }
            value
        }
        None => "UNKNOWN".to_string(),
    };
    let cross_border = optional_bool(properties, "cross_border", &context)?;
    let owners = parse_geojson_owners(properties, &context)?;
    let length_km = optional_nonnegative_number(properties, "length_km", &context)?;
    let capacity_gbps = optional_nonnegative_number(properties, "capacity_gbps", &context)?;
    let fiber_pairs = optional_fiber_pairs(properties, "fiber_pairs", &context)?;
    let rfs_year = optional_rfs_year(properties, "rfs_year", &context)?;
    let confidence = match optional_string(properties, "confidence", &context)? {
        Some(raw) => {
            let value = raw.to_ascii_uppercase();
            if !CONFIDENCES.contains(&value.as_str()) {
                bail!("{context}: confidence is not allowlisted");
            }
            value
        }
        None => "UNKNOWN".to_string(),
    };
    let landings = parse_geojson_landings(properties, &context)?;
    let from_reference = required_string(properties, "from_city", &context)?;
    let to_reference = required_string(properties, "to_city", &context)?;
    let geometry_kind = match optional_string(properties, "geometry_kind", &context)? {
        Some(raw) => {
            let value = raw.to_ascii_uppercase();
            if !matches!(value.as_str(), "SOURCE_GEOMETRY" | "SIMPLIFIED_GEOMETRY") {
                bail!("{context}: geometry_kind must be SOURCE_GEOMETRY or SIMPLIFIED_GEOMETRY");
            }
            value
        }
        None => "SOURCE_GEOMETRY".to_string(),
    };
    if optional_bool(properties, "is_approximate", &context)? == Some(true) {
        bail!("{context}: is_approximate must be false for GeoJSON geometry");
    }
    let is_approximate = optional_bool(properties, "is_approximate", &context)?;
    let is_multi = geometry_type == "MultiLineString";
    let mut segments = Vec::with_capacity(lines.len());
    for (index, line) in lines.into_iter().enumerate() {
        let segment_external_id = is_multi.then(|| format!("{external_id}:{index}"));
        segments.push(ParsedSegment {
            external_id: segment_external_id,
            from: EndpointRef {
                kind: EndpointKind::City,
                reference: from_reference.clone(),
            },
            to: EndpointRef {
                kind: EndpointKind::City,
                reference: to_reference.clone(),
            },
            geometry: Some(line),
            geometry_kind: Some(geometry_kind.clone()),
            is_approximate,
            confidence: confidence.clone(),
        });
    }
    Ok(ParsedRoute {
        external_id,
        name,
        route_type,
        status,
        cross_border,
        owners,
        length_km,
        capacity_gbps,
        fiber_pairs,
        rfs_year,
        confidence,
        landings,
        segments,
    })
}

pub fn parse_routes_geojson(bytes: &[u8]) -> Result<RouteImportManifest> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| anyhow!("invalid route geojson input"))?;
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
    let mut routes = Vec::with_capacity(features.len());
    for (index, feature) in features.iter().enumerate() {
        routes.push(parse_route_feature(feature, index + 1)?);
    }
    Ok(RouteImportManifest {
        dataset_version: None,
        landing_points: Vec::new(),
        routes,
    })
}

pub fn normalize_owners(owners: Vec<String>) -> Result<Vec<String>> {
    let mut normalized = Vec::new();
    let mut seen = HashSet::new();
    for owner in owners {
        let trimmed = owner.trim();
        if trimmed.is_empty() {
            continue;
        }
        let char_count = trimmed.chars().count();
        if !(1..=200).contains(&char_count) {
            bail!("owner must be 1-200 characters");
        }
        if trimmed.contains('@') {
            bail!("owner must not contain @");
        }
        if trimmed.chars().any(char::is_control) {
            bail!("owner must not contain control characters");
        }
        if seen.insert(trimmed.to_string()) {
            normalized.push(trimmed.to_string());
        }
    }
    if normalized.len() > 20 {
        bail!("too many owners (max 20)");
    }
    Ok(normalized)
}

fn csv_error(file: &str, row: usize, column: &str, code: &str) -> anyhow::Error {
    anyhow!("{file}: row {row} column {column}: {code}")
}

fn read_csv_rows(
    path: &Path,
    file: &str,
    expected_headers: &[&str],
) -> Result<Vec<(usize, Vec<String>)>> {
    let bytes = std::fs::read(path).map_err(|_| anyhow!("missing required csv file {file}"))?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .from_reader(bytes.as_slice());
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("{file}: row 1: invalid csv header"),
        None => bail!("{file}: row 1: empty csv input"),
    };
    let header_fields: Vec<&str> = header.iter().map(str::trim).collect();
    for (index, expected) in expected_headers.iter().enumerate() {
        if header_fields.get(index) != Some(expected) {
            bail!("{file}: row 1 column {expected}: missing or invalid column header");
        }
    }
    if header_fields.len() != expected_headers.len() {
        bail!("{file}: row 1: unexpected column count in header");
    }
    let mut rows = Vec::new();
    for (index, record) in records.enumerate() {
        let row = index + 2;
        match record {
            Ok(record) => {
                if record.len() != expected_headers.len() {
                    bail!("{file}: row {row}: unexpected column count");
                }
                rows.push((
                    row,
                    record
                        .iter()
                        .map(|field| field.trim().to_string())
                        .collect(),
                ));
            }
            Err(_) => bail!("{file}: row {row}: malformed csv record"),
        }
    }
    Ok(rows)
}

fn parse_csv_optional_float(raw: &str) -> std::result::Result<Option<f64>, ()> {
    if raw.is_empty() {
        return Ok(None);
    }
    let value: f64 = raw.parse().map_err(|_| ())?;
    if !value.is_finite() {
        return Err(());
    }
    Ok(Some(value))
}

fn parse_csv_optional_i64(raw: &str) -> std::result::Result<Option<i64>, ()> {
    if raw.is_empty() {
        return Ok(None);
    }
    let value: i64 = raw.parse().map_err(|_| ())?;
    Ok(Some(value))
}

fn parse_csv_bool(raw: &str) -> std::result::Result<Option<bool>, ()> {
    if raw.is_empty() {
        return Ok(None);
    }
    match raw.to_ascii_lowercase().as_str() {
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        _ => Err(()),
    }
}

fn parse_csv_landing_row(row: usize, fields: &[String]) -> Result<ParsedLandingPoint> {
    let file = "landing_points.csv";
    let external_id = fields[0].as_str();
    if external_id.is_empty() {
        return Err(csv_error(file, row, "external_id", "missing_external_id"));
    }
    let name = fields[1].as_str();
    if name.is_empty() {
        return Err(csv_error(file, row, "name", "missing_name"));
    }
    let country_code = fields[2].to_ascii_uppercase();
    if !valid_country_shape(&country_code) || !is_supported_country(&country_code) {
        return Err(csv_error(file, row, "country_code", "invalid_country_code"));
    }
    let precision = fields[5].to_ascii_uppercase();
    if !PRECISIONS.contains(&precision.as_str()) {
        return Err(csv_error(file, row, "precision", "invalid_precision"));
    }
    let latitude = parse_csv_optional_float(&fields[3])
        .map_err(|_| csv_error(file, row, "latitude", "invalid_coordinates"))?;
    let longitude = parse_csv_optional_float(&fields[4])
        .map_err(|_| csv_error(file, row, "longitude", "invalid_coordinates"))?;
    if let Some(lat) = latitude
        && !crate::network_geo::valid_latitude(lat)
    {
        return Err(csv_error(file, row, "latitude", "invalid_coordinates"));
    }
    if let Some(lon) = longitude
        && !crate::network_geo::valid_longitude(lon)
    {
        return Err(csv_error(file, row, "longitude", "invalid_coordinates"));
    }
    match precision.as_str() {
        "EXACT_PUBLIC" | "APPROXIMATE" => {
            if latitude.is_none() || longitude.is_none() {
                return Err(csv_error(file, row, "precision", "missing_coordinates"));
            }
        }
        "CITY" | "UNKNOWN" => {
            if latitude.is_some() || longitude.is_some() {
                return Err(csv_error(file, row, "precision", "unexpected_coordinates"));
            }
        }
        _ => unreachable!("precision allowlist checked above"),
    }
    let city_ref = (!fields[6].is_empty()).then(|| fields[6].clone());
    let status_raw = fields[7].to_ascii_uppercase();
    let status = if status_raw.is_empty() {
        "UNKNOWN".to_string()
    } else if STATUSES.contains(&status_raw.as_str()) {
        status_raw
    } else {
        return Err(csv_error(file, row, "status", "invalid_status"));
    };
    Ok(ParsedLandingPoint {
        external_id: external_id.to_string(),
        name: name.to_string(),
        scope: "EUROPE".to_string(),
        country_code: Some(country_code),
        external_country_code: None,
        external_country_name: None,
        latitude,
        longitude,
        precision,
        city_ref,
        status,
    })
}

fn parse_csv_route_row(row: usize, fields: &[String]) -> Result<ParsedRoute> {
    let file = "routes.csv";
    let external_id = fields[0].as_str();
    if external_id.is_empty() {
        return Err(csv_error(file, row, "external_id", "missing_external_id"));
    }
    let name = fields[1].as_str();
    if name.is_empty() {
        return Err(csv_error(file, row, "name", "missing_name"));
    }
    let route_type = fields[2].to_ascii_uppercase();
    if !ROUTE_TYPES.contains(&route_type.as_str()) {
        return Err(csv_error(file, row, "route_type", "invalid_route_type"));
    }
    let status_raw = fields[3].to_ascii_uppercase();
    let status = if status_raw.is_empty() {
        "UNKNOWN".to_string()
    } else if STATUSES.contains(&status_raw.as_str()) {
        status_raw
    } else {
        return Err(csv_error(file, row, "status", "invalid_status"));
    };
    let cross_border = parse_csv_bool(&fields[4])
        .map_err(|_| csv_error(file, row, "cross_border", "invalid_cross_border"))?;
    let owners = normalize_owners(fields[5].split(';').map(str::to_string).collect())
        .map_err(|_| csv_error(file, row, "owners", "invalid_owners"))?;
    let length_km = parse_csv_optional_float(&fields[6])
        .map_err(|_| csv_error(file, row, "length_km", "invalid_length"))?;
    if length_km.is_some_and(|value| value < 0.0) {
        return Err(csv_error(file, row, "length_km", "invalid_length"));
    }
    let capacity_gbps = parse_csv_optional_float(&fields[7])
        .map_err(|_| csv_error(file, row, "capacity_gbps", "invalid_capacity"))?;
    if capacity_gbps.is_some_and(|value| value < 0.0) {
        return Err(csv_error(file, row, "capacity_gbps", "invalid_capacity"));
    }
    let fiber_pairs = match parse_csv_optional_i64(&fields[8])
        .map_err(|_| csv_error(file, row, "fiber_pairs", "invalid_fiber_pairs"))?
    {
        None => None,
        Some(value) if (1..=32767).contains(&value) => Some(value as i16),
        Some(_) => {
            return Err(csv_error(file, row, "fiber_pairs", "invalid_fiber_pairs"));
        }
    };
    let rfs_year = match parse_csv_optional_i64(&fields[9])
        .map_err(|_| csv_error(file, row, "rfs_year", "invalid_rfs_year"))?
    {
        None => None,
        Some(value) if (1950..=2100).contains(&value) => Some(value as i16),
        Some(_) => return Err(csv_error(file, row, "rfs_year", "invalid_rfs_year")),
    };
    let confidence_raw = fields[10].to_ascii_uppercase();
    let confidence = if confidence_raw.is_empty() {
        "UNKNOWN".to_string()
    } else if CONFIDENCES.contains(&confidence_raw.as_str()) {
        confidence_raw
    } else {
        return Err(csv_error(file, row, "confidence", "invalid_confidence"));
    };
    let landings = fields[11]
        .split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect();
    Ok(ParsedRoute {
        external_id: external_id.to_string(),
        name: name.to_string(),
        route_type,
        status,
        cross_border,
        owners,
        length_km,
        capacity_gbps,
        fiber_pairs,
        rfs_year,
        confidence,
        landings,
        segments: Vec::new(),
    })
}

fn parse_csv_endpoint_kind(raw: &str, row: usize, column: &str) -> Result<EndpointKind> {
    match raw.to_ascii_lowercase().as_str() {
        "city" => Ok(EndpointKind::City),
        "landing" => Ok(EndpointKind::Landing),
        _ => Err(csv_error(
            "segments.csv",
            row,
            column,
            "invalid_endpoint_kind",
        )),
    }
}

fn parse_csv_segment_row(row: usize, fields: &[String]) -> Result<(String, ParsedSegment)> {
    let file = "segments.csv";
    let route_external_id = fields[0].trim();
    if route_external_id.is_empty() {
        return Err(csv_error(
            file,
            row,
            "route_external_id",
            "missing_route_reference",
        ));
    }
    let external_id = (!fields[1].is_empty()).then(|| fields[1].clone());
    let from_kind = parse_csv_endpoint_kind(&fields[2], row, "from_kind")?;
    if fields[3].is_empty() {
        return Err(csv_error(
            file,
            row,
            "from_ref",
            "missing_endpoint_reference",
        ));
    }
    let to_kind = parse_csv_endpoint_kind(&fields[4], row, "to_kind")?;
    if fields[5].is_empty() {
        return Err(csv_error(file, row, "to_ref", "missing_endpoint_reference"));
    }
    let geometry = if fields[7].is_empty() {
        None
    } else {
        let value: Value = serde_json::from_str(&fields[7])
            .map_err(|_| csv_error(file, row, "geometry_json", "invalid_geometry_json"))?;
        let geometry_object = value
            .as_object()
            .ok_or_else(|| csv_error(file, row, "geometry_json", "invalid_geometry_json"))?;
        if geometry_object.get("type").and_then(Value::as_str) != Some("LineString") {
            return Err(csv_error(
                file,
                row,
                "geometry_json",
                "invalid_geometry_type",
            ));
        }
        let coordinates = geometry_object
            .get("coordinates")
            .ok_or_else(|| csv_error(file, row, "geometry_json", "missing_coordinates"))?;
        Some(
            parse_line_coordinates(coordinates, "segments.csv")
                .map_err(|_| csv_error(file, row, "geometry_json", "invalid_geometry"))?,
        )
    };
    let geometry_kind_raw = fields[6].to_ascii_uppercase();
    let geometry_kind = if geometry_kind_raw.is_empty() {
        None
    } else if GEOMETRY_KINDS.contains(&geometry_kind_raw.as_str()) {
        Some(geometry_kind_raw)
    } else {
        return Err(csv_error(
            file,
            row,
            "geometry_kind",
            "invalid_geometry_kind",
        ));
    };
    let is_approximate = parse_csv_bool(&fields[8])
        .map_err(|_| csv_error(file, row, "is_approximate", "invalid_approximate_flag"))?;
    let geometry_kind = match geometry.as_ref() {
        Some(_) => {
            let kind = geometry_kind
                .as_deref()
                .ok_or_else(|| csv_error(file, row, "geometry_kind", "missing_geometry_kind"))?;
            if !matches!(kind, "SOURCE_GEOMETRY" | "SIMPLIFIED_GEOMETRY") {
                return Err(csv_error(
                    file,
                    row,
                    "geometry_kind",
                    "invalid_geometry_kind",
                ));
            }
            if is_approximate == Some(true) {
                return Err(csv_error(
                    file,
                    row,
                    "is_approximate",
                    "invalid_approximate_flag",
                ));
            }
            Some(kind.to_string())
        }
        None => {
            let kind = geometry_kind
                .as_deref()
                .ok_or_else(|| csv_error(file, row, "geometry_kind", "missing_geometry"))?;
            if !matches!(kind, "STRAIGHT_APPROX" | "CURVED_APPROX") {
                return Err(csv_error(file, row, "geometry_kind", "missing_geometry"));
            }
            if is_approximate != Some(true) {
                return Err(csv_error(
                    file,
                    row,
                    "is_approximate",
                    "invalid_approximate_flag",
                ));
            }
            Some(kind.to_string())
        }
    };
    let confidence_raw = fields[9].to_ascii_uppercase();
    let confidence = if confidence_raw.is_empty() {
        "UNKNOWN".to_string()
    } else if CONFIDENCES.contains(&confidence_raw.as_str()) {
        confidence_raw
    } else {
        return Err(csv_error(file, row, "confidence", "invalid_confidence"));
    };
    Ok((
        route_external_id.to_string(),
        ParsedSegment {
            external_id,
            from: EndpointRef {
                kind: from_kind,
                reference: fields[3].clone(),
            },
            to: EndpointRef {
                kind: to_kind,
                reference: fields[5].clone(),
            },
            geometry,
            geometry_kind,
            is_approximate,
            confidence,
        },
    ))
}

pub fn parse_csv_dir(dir: &Path) -> Result<RouteImportManifest> {
    const LANDING_HEADERS: &[&str] = &[
        "external_id",
        "name",
        "country_code",
        "latitude",
        "longitude",
        "precision",
        "city_ref",
        "status",
    ];
    const ROUTE_HEADERS: &[&str] = &[
        "external_id",
        "name",
        "route_type",
        "status",
        "cross_border",
        "owners",
        "length_km",
        "capacity_gbps",
        "fiber_pairs",
        "rfs_year",
        "confidence",
        "landings",
    ];
    const SEGMENT_HEADERS: &[&str] = &[
        "route_external_id",
        "external_id",
        "from_kind",
        "from_ref",
        "to_kind",
        "to_ref",
        "geometry_kind",
        "geometry_json",
        "is_approximate",
        "confidence",
    ];

    let landing_rows = read_csv_rows(
        &dir.join("landing_points.csv"),
        "landing_points.csv",
        LANDING_HEADERS,
    )?;
    let route_rows = read_csv_rows(&dir.join("routes.csv"), "routes.csv", ROUTE_HEADERS)?;
    let segment_rows = read_csv_rows(&dir.join("segments.csv"), "segments.csv", SEGMENT_HEADERS)?;

    let mut landing_points = Vec::with_capacity(landing_rows.len());
    for (row, fields) in landing_rows {
        landing_points.push(parse_csv_landing_row(row, &fields)?);
    }
    let mut routes = Vec::with_capacity(route_rows.len());
    let mut route_indices: HashMap<String, Vec<usize>> = HashMap::new();
    for (row, fields) in route_rows {
        let route = parse_csv_route_row(row, &fields)?;
        let index = routes.len();
        route_indices
            .entry(route.external_id.clone())
            .or_default()
            .push(index);
        routes.push(route);
    }
    for (row, fields) in segment_rows {
        let (route_external_id, segment) = parse_csv_segment_row(row, &fields)?;
        let Some(indices) = route_indices.get(&route_external_id) else {
            return Err(csv_error(
                "segments.csv",
                row,
                "route_external_id",
                "unknown_route_reference",
            ));
        };
        for index in indices {
            routes[*index].segments.push(segment.clone());
        }
    }
    Ok(RouteImportManifest {
        dataset_version: None,
        landing_points,
        routes,
    })
}

fn push_issue(issues: &mut Vec<ImportIssue>, row: Option<usize>, code: &str, message: &str) {
    issues.push(ImportIssue {
        row,
        code: code.to_string(),
        message: message.to_string(),
    });
}

fn coordinates_valid(points: &[(f64, f64)]) -> bool {
    points.len() >= 2
        && points.iter().all(|(lon, lat)| {
            crate::network_geo::valid_longitude(*lon) && crate::network_geo::valid_latitude(*lat)
        })
}

pub fn validate_manifest(manifest: &RouteImportManifest) -> Vec<ImportIssue> {
    let mut issues = Vec::new();
    let mut landing_ids = HashSet::new();
    let mut landing_scopes: HashMap<&str, &str> = HashMap::new();

    for (index, landing) in manifest.landing_points.iter().enumerate() {
        let row = Some(index + 1);
        let label = format!("landing point {}", index + 1);
        if landing.external_id.trim().is_empty() {
            push_issue(
                &mut issues,
                row,
                "missing_external_id",
                &format!("{label}: missing external_id"),
            );
        } else {
            if !landing_ids.insert(landing.external_id.as_str()) {
                push_issue(
                    &mut issues,
                    row,
                    "duplicate_landing_id",
                    &format!("{label}: duplicate external_id"),
                );
            }
            landing_scopes.insert(landing.external_id.as_str(), landing.scope.as_str());
        }
        if landing.name.trim().is_empty() {
            push_issue(
                &mut issues,
                row,
                "missing_name",
                &format!("{label}: missing name"),
            );
        }
        if !PRECISIONS.contains(&landing.precision.as_str()) {
            push_issue(
                &mut issues,
                row,
                "invalid_precision",
                &format!("{label}: precision is not allowlisted"),
            );
        }
        if !STATUSES.contains(&landing.status.as_str()) {
            push_issue(
                &mut issues,
                row,
                "invalid_status",
                &format!("{label}: status is not allowlisted"),
            );
        }
        match landing.scope.as_str() {
            "EUROPE" => {
                let valid_country = landing
                    .country_code
                    .as_deref()
                    .is_some_and(|code| valid_country_shape(code) && is_supported_country(code));
                if !valid_country {
                    push_issue(
                        &mut issues,
                        row,
                        "invalid_country_code",
                        &format!("{label}: EUROPE landing requires supported country_code"),
                    );
                }
                if landing.external_country_code.is_some()
                    || landing.external_country_name.is_some()
                {
                    push_issue(
                        &mut issues,
                        row,
                        "invalid_scope",
                        &format!("{label}: EUROPE landing must not have external country fields"),
                    );
                }
            }
            "EXTERNAL" => {
                if landing.country_code.is_some() {
                    push_issue(
                        &mut issues,
                        row,
                        "invalid_scope",
                        &format!("{label}: EXTERNAL landing must not have country_code"),
                    );
                }
                let valid_external_code = landing
                    .external_country_code
                    .as_deref()
                    .is_some_and(valid_country_shape);
                if !valid_external_code {
                    push_issue(
                        &mut issues,
                        row,
                        "invalid_scope",
                        &format!("{label}: EXTERNAL landing requires external_country_code"),
                    );
                }
                let valid_external_name = landing
                    .external_country_name
                    .as_deref()
                    .is_some_and(|name| !name.trim().is_empty());
                if !valid_external_name {
                    push_issue(
                        &mut issues,
                        row,
                        "invalid_scope",
                        &format!("{label}: EXTERNAL landing requires external_country_name"),
                    );
                }
                if landing.city_ref.is_some() {
                    push_issue(
                        &mut issues,
                        row,
                        "invalid_scope",
                        &format!("{label}: EXTERNAL landing must not have city_ref"),
                    );
                }
            }
            _ => push_issue(
                &mut issues,
                row,
                "invalid_scope",
                &format!("{label}: scope is not allowlisted"),
            ),
        }
        if let Some(lon) = landing.longitude
            && !crate::network_geo::valid_longitude(lon)
        {
            push_issue(
                &mut issues,
                row,
                "invalid_coordinates",
                &format!("{label}: longitude out of range"),
            );
        }
        if let Some(lat) = landing.latitude
            && !crate::network_geo::valid_latitude(lat)
        {
            push_issue(
                &mut issues,
                row,
                "invalid_coordinates",
                &format!("{label}: latitude out of range"),
            );
        }
        match landing.precision.as_str() {
            "EXACT_PUBLIC" | "APPROXIMATE"
                if landing.latitude.is_none() || landing.longitude.is_none() =>
            {
                push_issue(
                    &mut issues,
                    row,
                    "invalid_precision",
                    &format!("{label}: precision requires latitude and longitude"),
                );
            }
            "CITY" | "UNKNOWN" if landing.latitude.is_some() || landing.longitude.is_some() => {
                push_issue(
                    &mut issues,
                    row,
                    "invalid_precision",
                    &format!("{label}: precision must not include coordinates"),
                );
            }
            _ => {}
        }
    }

    let mut route_ids = HashSet::new();
    for (index, route) in manifest.routes.iter().enumerate() {
        let row = Some(index + 1);
        let label = format!("route {}", index + 1);
        if route.external_id.trim().is_empty() {
            push_issue(
                &mut issues,
                row,
                "missing_external_id",
                &format!("{label}: missing external_id"),
            );
        } else if !route_ids.insert(route.external_id.as_str()) {
            push_issue(
                &mut issues,
                row,
                "duplicate_route_id",
                &format!("{label}: duplicate external_id"),
            );
        }
        if route.name.trim().is_empty() {
            push_issue(
                &mut issues,
                row,
                "missing_name",
                &format!("{label}: missing name"),
            );
        }
        if !ROUTE_TYPES.contains(&route.route_type.as_str()) {
            push_issue(
                &mut issues,
                row,
                "invalid_route_type",
                &format!("{label}: route_type is not allowlisted"),
            );
        }
        if !STATUSES.contains(&route.status.as_str()) {
            push_issue(
                &mut issues,
                row,
                "invalid_status",
                &format!("{label}: status is not allowlisted"),
            );
        }
        if !CONFIDENCES.contains(&route.confidence.as_str()) {
            push_issue(
                &mut issues,
                row,
                "invalid_confidence",
                &format!("{label}: confidence is not allowlisted"),
            );
        }
        match normalize_owners(route.owners.clone()) {
            Ok(normalized) if normalized == route.owners => {}
            _ => push_issue(
                &mut issues,
                row,
                "invalid_owners",
                &format!("{label}: owners are invalid or not normalized"),
            ),
        }
        if let Some(length) = route.length_km
            && (!length.is_finite() || length < 0.0)
        {
            push_issue(
                &mut issues,
                row,
                "invalid_length",
                &format!("{label}: length_km is out of range"),
            );
        }
        if let Some(capacity) = route.capacity_gbps
            && (!capacity.is_finite() || capacity < 0.0)
        {
            push_issue(
                &mut issues,
                row,
                "invalid_capacity",
                &format!("{label}: capacity_gbps is out of range"),
            );
        }
        if let Some(fiber_pairs) = route.fiber_pairs
            && !(1..=32767).contains(&fiber_pairs)
        {
            push_issue(
                &mut issues,
                row,
                "invalid_fiber_pairs",
                &format!("{label}: fiber_pairs is out of range"),
            );
        }
        if let Some(rfs_year) = route.rfs_year
            && !(1950..=2100).contains(&rfs_year)
        {
            push_issue(
                &mut issues,
                row,
                "invalid_rfs_year",
                &format!("{label}: rfs_year is out of range"),
            );
        }

        let mut references_external = false;
        let mut has_europe_endpoint = false;
        for landing_id in &route.landings {
            if landing_id.trim().is_empty() {
                push_issue(
                    &mut issues,
                    row,
                    "unknown_landing",
                    &format!("{label}: empty landing reference"),
                );
                continue;
            }
            match landing_scopes.get(landing_id.as_str()).copied() {
                Some(scope) => {
                    if scope == "EXTERNAL" {
                        references_external = true;
                    }
                    if scope == "EUROPE" {
                        has_europe_endpoint = true;
                    }
                }
                None => push_issue(
                    &mut issues,
                    row,
                    "unknown_landing",
                    &format!("{label}: landing reference not found in manifest"),
                ),
            }
        }

        if route.segments.is_empty() && route.landings.is_empty() {
            push_issue(
                &mut issues,
                row,
                "empty_route",
                &format!("{label}: route requires at least one segment or landing"),
            );
        }

        let mut segment_ids = HashSet::new();
        for (segment_index, segment) in route.segments.iter().enumerate() {
            let segment_label = format!("{label} segment {}", segment_index + 1);
            if let Some(external_id) = segment.external_id.as_deref() {
                let trimmed = external_id.trim();
                if trimmed.is_empty() {
                    push_issue(
                        &mut issues,
                        row,
                        "invalid_segment_external_id",
                        &format!("{segment_label}: empty external_id"),
                    );
                } else if !segment_ids.insert(trimmed.to_string()) {
                    push_issue(
                        &mut issues,
                        row,
                        "duplicate_segment_id",
                        &format!("{segment_label}: duplicate external_id"),
                    );
                }
            }
            if segment.from.reference.trim().is_empty() || segment.to.reference.trim().is_empty() {
                push_issue(
                    &mut issues,
                    row,
                    "invalid_endpoint",
                    &format!("{segment_label}: endpoint reference is empty"),
                );
            }
            if segment.from == segment.to {
                push_issue(
                    &mut issues,
                    row,
                    "same_endpoint",
                    &format!("{segment_label}: from and to endpoints are identical"),
                );
            }
            if segment.from.kind == EndpointKind::City && !segment.from.reference.trim().is_empty()
            {
                has_europe_endpoint = true;
            }
            if segment.to.kind == EndpointKind::City && !segment.to.reference.trim().is_empty() {
                has_europe_endpoint = true;
            }
            for endpoint in [&segment.from, &segment.to] {
                if endpoint.kind == EndpointKind::Landing {
                    let reference = endpoint.reference.as_str();
                    if reference.trim().is_empty() {
                        continue;
                    }
                    match landing_scopes.get(reference).copied() {
                        Some(scope) => {
                            if scope == "EXTERNAL" {
                                references_external = true;
                            }
                            if scope == "EUROPE" {
                                has_europe_endpoint = true;
                            }
                        }
                        None => push_issue(
                            &mut issues,
                            row,
                            "unknown_landing",
                            &format!("{segment_label}: landing endpoint not found in manifest"),
                        ),
                    }
                }
            }
            match segment.geometry.as_deref() {
                Some(points) => {
                    if !coordinates_valid(points) {
                        push_issue(
                            &mut issues,
                            row,
                            "invalid_coordinates",
                            &format!("{segment_label}: line coordinates are invalid"),
                        );
                    }
                    match segment.geometry_kind.as_deref() {
                        Some("SOURCE_GEOMETRY" | "SIMPLIFIED_GEOMETRY") => {}
                        _ => push_issue(
                            &mut issues,
                            row,
                            "invalid_geometry_kind",
                            &format!("{segment_label}: geometry_kind is invalid for geometry"),
                        ),
                    }
                    if segment.is_approximate == Some(true) {
                        push_issue(
                            &mut issues,
                            row,
                            "invalid_approximate_flag",
                            &format!("{segment_label}: geometry present must not be approximate"),
                        );
                    }
                }
                None => {
                    match segment.geometry_kind.as_deref() {
                        Some("STRAIGHT_APPROX" | "CURVED_APPROX") => {}
                        _ => push_issue(
                            &mut issues,
                            row,
                            "invalid_geometry_kind",
                            &format!(
                                "{segment_label}: missing geometry requires approximation kind"
                            ),
                        ),
                    }
                    if segment.is_approximate != Some(true) {
                        push_issue(
                            &mut issues,
                            row,
                            "invalid_approximate_flag",
                            &format!(
                                "{segment_label}: missing geometry requires is_approximate=true"
                            ),
                        );
                    }
                }
            }
            if !CONFIDENCES.contains(&segment.confidence.as_str()) {
                push_issue(
                    &mut issues,
                    row,
                    "invalid_confidence",
                    &format!("{segment_label}: confidence is not allowlisted"),
                );
            }
        }

        if references_external {
            if route.route_type != "SUBMARINE_CABLE" {
                push_issue(
                    &mut issues,
                    row,
                    "external_landing_route_type",
                    &format!("{label}: external landing is only allowed for SUBMARINE_CABLE"),
                );
            }
            if !has_europe_endpoint {
                push_issue(
                    &mut issues,
                    row,
                    "external_landing_no_europe",
                    &format!(
                        "{label}: external landing route requires a Europe endpoint or landing"
                    ),
                );
            }
        }
    }

    issues
}

/// Maps OFDS 0.4 span fields that are present in the source to manifest units.
///
/// `span.capacity` [Gbit/s] maps to `capacity_gbps`; `span.fibreCount` maps to
/// `fiber_pairs`. Missing, malformed, or out-of-range values remain `None` so
/// capacity or fiber counts are never fabricated. `fibreLength` is intentionally
/// not mapped because its unit has to be confirmed per dataset.
pub fn map_ofds_span_fields(span: &Value) -> (Option<f64>, Option<i16>) {
    let capacity = span
        .get("capacity")
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value >= 0.0);
    let fiber_pairs = span.get("fibreCount").and_then(|value| {
        if let Some(integer) = value.as_i64() {
            return ((1..=32767).contains(&integer)).then_some(integer as i16);
        }
        if let Some(integer) = value.as_u64() {
            return i64::try_from(integer)
                .ok()
                .filter(|value| (1..=32767).contains(value))
                .map(|value| value as i16);
        }
        value.as_f64().and_then(|float| {
            (float.is_finite() && float.fract() == 0.0 && (1.0..=32767.0).contains(&float))
                .then_some(float as i16)
        })
    });
    (capacity, fiber_pairs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use serde_json::json;

    fn fixture_path(relative: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/network")
            .join(relative)
    }

    fn base_manifest() -> Value {
        json!({
            "dataset_version": "test-v1",
            "landing_points": [{
                "external_id": "LP-1",
                "name": "Synthetic Landing",
                "country_code": "PL",
                "lat": 21.0,
                "lon": 52.2,
                "precision": "EXACT_PUBLIC",
                "status": "ACTIVE"
            }],
            "routes": [{
                "external_id": "R-1",
                "name": "Synthetic Route",
                "route_type": "TERRESTRIAL_FIBER",
                "status": "ACTIVE",
                "owners": ["Owner A"],
                "confidence": "HIGH",
                "landings": ["LP-1"],
                "segments": [{
                    "external_id": "S-1",
                    "from": {"kind": "city", "ref": "city:warsaw"},
                    "to": {"kind": "landing", "ref": "LP-1"},
                    "geometry": {
                        "type": "LineString",
                        "coordinates": [[21.0, 52.2], [20.0, 52.0]]
                    },
                    "geometry_kind": "SOURCE_GEOMETRY",
                    "is_approximate": false,
                    "confidence": "HIGH"
                }]
            }]
        })
    }

    fn parse_value(value: &Value) -> Result<RouteImportManifest> {
        parse_manifest_json(&serde_json::to_vec(value)?)
    }

    fn issue_codes(issues: &[ImportIssue]) -> HashSet<&str> {
        issues.iter().map(|issue| issue.code.as_str()).collect()
    }

    #[test]
    fn json_manifest_fixture_parses_and_validates() {
        let bytes = std::fs::read(fixture_path("routes_manifest.json")).unwrap();
        let manifest = parse_manifest_json(&bytes).unwrap();

        assert_eq!(
            manifest.dataset_version.as_deref(),
            Some("synthetic-wave7-2026-12")
        );
        assert_eq!(manifest.landing_points.len(), 2);
        assert_eq!(manifest.routes.len(), 1);
        let landing = &manifest.landing_points[0];
        assert_eq!(landing.external_id, "LP-WAW");
        assert_eq!(landing.scope, "EUROPE");
        assert_eq!(landing.country_code.as_deref(), Some("PL"));
        assert_eq!(landing.precision, "EXACT_PUBLIC");
        assert_eq!(landing.latitude, Some(52.2297));
        assert_eq!(landing.longitude, Some(21.0122));
        assert_eq!(landing.status, "ACTIVE");

        let route = &manifest.routes[0];
        assert_eq!(route.external_id, "ROUTE-SYN-1");
        assert_eq!(route.route_type, "TERRESTRIAL_FIBER");
        assert_eq!(route.status, "ACTIVE");
        assert_eq!(route.cross_border, Some(true));
        assert_eq!(
            route.owners,
            vec!["Synthetic Fiber Co", "Synthetic Network Partner"]
        );
        assert_eq!(route.length_km, Some(120.5));
        assert_eq!(route.capacity_gbps, Some(400.0));
        assert_eq!(route.fiber_pairs, Some(96));
        assert_eq!(route.rfs_year, Some(2024));
        assert_eq!(route.confidence, "HIGH");
        assert_eq!(route.landings, vec!["LP-WAW", "LP-BER"]);
        assert_eq!(route.segments.len(), 2);
        assert_eq!(route.segments[0].external_id.as_deref(), Some("SEG-SYN-1"));
        assert_eq!(
            route.segments[0].from,
            EndpointRef {
                kind: EndpointKind::City,
                reference: "geonames:756135".to_string()
            }
        );
        assert_eq!(
            route.segments[0].geometry_kind.as_deref(),
            Some("SOURCE_GEOMETRY")
        );
        assert_eq!(route.segments[0].is_approximate, Some(false));
        assert_eq!(route.segments[0].geometry.as_ref().unwrap().len(), 3);
        assert_eq!(
            route.segments[1].geometry_kind.as_deref(),
            Some("SIMPLIFIED_GEOMETRY")
        );
        assert!(validate_manifest(&manifest).is_empty());

        let debug = format!("{:?}", manifest);
        assert!(!debug.contains("ignored@example.test"));
        assert!(!debug.contains("raw-secret-value"));
        assert!(!debug.contains("raw-segment"));
    }

    #[test]
    fn json_manifest_geometry_rules() {
        let mut multi = base_manifest();
        multi["routes"][0]["segments"][0]["geometry"] = json!({
            "type": "MultiLineString",
            "coordinates": [[[21.0, 52.2], [20.0, 52.0]]]
        });
        assert!(parse_value(&multi).is_err());

        let mut missing_ok = base_manifest();
        missing_ok["routes"][0]["segments"][0]
            .as_object_mut()
            .unwrap()
            .remove("geometry");
        missing_ok["routes"][0]["segments"][0]["geometry_kind"] = json!("STRAIGHT_APPROX");
        missing_ok["routes"][0]["segments"][0]["is_approximate"] = json!(true);
        let manifest = parse_value(&missing_ok).unwrap();
        assert!(manifest.routes[0].segments[0].geometry.is_none());
        assert!(validate_manifest(&manifest).is_empty());

        let mut missing_without_flag = base_manifest();
        missing_without_flag["routes"][0]["segments"][0]
            .as_object_mut()
            .unwrap()
            .remove("geometry");
        missing_without_flag["routes"][0]["segments"][0]["geometry_kind"] = json!("CURVED_APPROX");
        missing_without_flag["routes"][0]["segments"][0]["is_approximate"] = json!(false);
        assert!(parse_value(&missing_without_flag).is_err());

        let mut missing_without_kind = base_manifest();
        missing_without_kind["routes"][0]["segments"][0]
            .as_object_mut()
            .unwrap()
            .remove("geometry");
        missing_without_kind["routes"][0]["segments"][0]["is_approximate"] = json!(true);
        assert!(parse_value(&missing_without_kind).is_err());

        let mut approx_with_geometry = base_manifest();
        approx_with_geometry["routes"][0]["segments"][0]["geometry_kind"] = json!("CURVED_APPROX");
        assert!(parse_value(&approx_with_geometry).is_err());

        let mut approximate_true_with_geometry = base_manifest();
        approximate_true_with_geometry["routes"][0]["segments"][0]["is_approximate"] = json!(true);
        assert!(parse_value(&approximate_true_with_geometry).is_err());

        let mut missing_kind_with_geometry = base_manifest();
        missing_kind_with_geometry["routes"][0]["segments"][0]
            .as_object_mut()
            .unwrap()
            .remove("geometry_kind");
        assert!(parse_value(&missing_kind_with_geometry).is_err());

        let mut one_point = base_manifest();
        one_point["routes"][0]["segments"][0]["geometry"]["coordinates"] = json!([[21.0, 52.2]]);
        assert!(parse_value(&one_point).is_err());

        let mut bad_coordinate = base_manifest();
        bad_coordinate["routes"][0]["segments"][0]["geometry"]["coordinates"] =
            json!([[181.0, 52.2], [20.0, 52.0]]);
        assert!(parse_value(&bad_coordinate).is_err());
    }

    #[test]
    fn json_manifest_landing_scope_rules() {
        let mut europe_missing_country = base_manifest();
        europe_missing_country["landing_points"][0]
            .as_object_mut()
            .unwrap()
            .remove("country_code");
        assert!(parse_value(&europe_missing_country).is_err());

        let mut europe_unsupported_country = base_manifest();
        europe_unsupported_country["landing_points"][0]["country_code"] = json!("XX");
        assert!(parse_value(&europe_unsupported_country).is_err());

        let mut europe_with_external = base_manifest();
        europe_with_external["landing_points"][0]["external_country_code"] = json!("US");
        europe_with_external["landing_points"][0]["external_country_name"] = json!("United States");
        assert!(parse_value(&europe_with_external).is_err());

        let mut external_with_country = base_manifest();
        external_with_country["landing_points"][0]["scope"] = json!("EXTERNAL");
        external_with_country["landing_points"][0]["external_country_code"] = json!("US");
        external_with_country["landing_points"][0]["external_country_name"] =
            json!("United States");
        assert!(parse_value(&external_with_country).is_err());

        let mut external_missing_fields = base_manifest();
        external_missing_fields["landing_points"][0]["scope"] = json!("EXTERNAL");
        external_missing_fields["landing_points"][0]
            .as_object_mut()
            .unwrap()
            .remove("country_code");
        assert!(parse_value(&external_missing_fields).is_err());

        let mut external_with_city_ref = base_manifest();
        external_with_city_ref["landing_points"][0]["scope"] = json!("EXTERNAL");
        external_with_city_ref["landing_points"][0]["country_code"] = Value::Null;
        external_with_city_ref["landing_points"][0]["external_country_code"] = json!("US");
        external_with_city_ref["landing_points"][0]["external_country_name"] =
            json!("United States");
        external_with_city_ref["landing_points"][0]["city_ref"] = json!("geonames:1");
        assert!(parse_value(&external_with_city_ref).is_err());

        let mut external_ok = base_manifest();
        external_ok["landing_points"][0]["scope"] = json!("EXTERNAL");
        external_ok["landing_points"][0]["country_code"] = Value::Null;
        external_ok["landing_points"][0]["external_country_code"] = json!("US");
        external_ok["landing_points"][0]["external_country_name"] = json!("United States");
        external_ok["landing_points"][0]
            .as_object_mut()
            .unwrap()
            .remove("city_ref");
        let parsed = parse_value(&external_ok).unwrap();
        let landing = &parsed.landing_points[0];
        assert_eq!(landing.scope, "EXTERNAL");
        assert_eq!(landing.country_code, None);
        assert_eq!(landing.external_country_code.as_deref(), Some("US"));
        assert_eq!(
            landing.external_country_name.as_deref(),
            Some("United States")
        );
    }

    #[test]
    fn json_manifest_precision_coordinate_rules() {
        let mut exact_without_coords = base_manifest();
        exact_without_coords["landing_points"][0]
            .as_object_mut()
            .unwrap()
            .remove("lat");
        exact_without_coords["landing_points"][0]
            .as_object_mut()
            .unwrap()
            .remove("lon");
        assert!(parse_value(&exact_without_coords).is_err());

        let mut city_with_coords = base_manifest();
        city_with_coords["landing_points"][0]["precision"] = json!("CITY");
        assert!(parse_value(&city_with_coords).is_err());

        let mut city_without_coords = base_manifest();
        city_without_coords["landing_points"][0]["precision"] = json!("CITY");
        city_without_coords["landing_points"][0]
            .as_object_mut()
            .unwrap()
            .remove("lat");
        city_without_coords["landing_points"][0]
            .as_object_mut()
            .unwrap()
            .remove("lon");
        let parsed = parse_value(&city_without_coords).unwrap();
        assert_eq!(parsed.landing_points[0].latitude, None);
        assert!(validate_manifest(&parsed).is_empty());

        let mut bad_lat = base_manifest();
        bad_lat["landing_points"][0]["lat"] = json!(91.0);
        assert!(parse_value(&bad_lat).is_err());

        let mut bad_lon = base_manifest();
        bad_lon["landing_points"][0]["lon"] = json!(181.0);
        assert!(parse_value(&bad_lon).is_err());

        let mut bad_lon_without_lat = base_manifest();
        bad_lon_without_lat["landing_points"][0]
            .as_object_mut()
            .unwrap()
            .remove("lat");
        bad_lon_without_lat["landing_points"][0]["lon"] = json!(-181.0);
        assert!(
            parse_value(&bad_lon_without_lat).is_err(),
            "landing longitude is validated explicitly even without latitude"
        );

        let mut bad_precision = base_manifest();
        bad_precision["landing_points"][0]["precision"] = json!("ROOFTOP");
        assert!(parse_value(&bad_precision).is_err());
    }

    #[test]
    fn geojson_line_and_multiline_parse() {
        let bytes = std::fs::read(fixture_path("routes.geojson")).unwrap();
        let manifest = parse_routes_geojson(&bytes).unwrap();

        assert_eq!(manifest.dataset_version, None);
        assert!(manifest.landing_points.is_empty());
        assert_eq!(manifest.routes.len(), 2);

        let line = &manifest.routes[0];
        assert_eq!(line.external_id, "GEO-ROUTE-1");
        assert_eq!(line.route_type, "TERRESTRIAL_FIBER");
        assert_eq!(line.status, "ACTIVE");
        assert_eq!(line.cross_border, Some(false));
        assert_eq!(line.owners, vec!["Synthetic Owner A", "Synthetic Owner B"]);
        assert_eq!(line.length_km, Some(50.25));
        assert_eq!(line.capacity_gbps, Some(100.0));
        assert_eq!(line.fiber_pairs, Some(24));
        assert_eq!(line.rfs_year, Some(2023));
        assert_eq!(line.confidence, "HIGH");
        assert!(line.landings.is_empty());
        assert_eq!(line.segments.len(), 1);
        let segment = &line.segments[0];
        assert_eq!(segment.external_id, None);
        assert_eq!(
            segment.from,
            EndpointRef {
                kind: EndpointKind::City,
                reference: "geonames:756135".to_string()
            }
        );
        assert_eq!(
            segment.to,
            EndpointRef {
                kind: EndpointKind::City,
                reference: "geonames:3099434".to_string()
            }
        );
        assert_eq!(segment.geometry.as_ref().unwrap().len(), 3);
        assert_eq!(segment.geometry_kind.as_deref(), Some("SOURCE_GEOMETRY"));
        assert_eq!(segment.is_approximate, Some(false));
        assert_eq!(segment.confidence, "HIGH");

        let multi = &manifest.routes[1];
        assert_eq!(multi.external_id, "GEO-ROUTE-2");
        assert_eq!(multi.route_type, "SUBMARINE_CABLE");
        assert_eq!(multi.status, "PLANNED");
        assert_eq!(multi.cross_border, None);
        assert_eq!(multi.owners, vec!["Synthetic Owner C", "Synthetic Owner D"]);
        assert_eq!(multi.length_km, None);
        assert_eq!(multi.capacity_gbps, None);
        assert_eq!(multi.fiber_pairs, None);
        assert_eq!(multi.rfs_year, None);
        assert_eq!(multi.confidence, "UNKNOWN");
        assert_eq!(multi.segments.len(), 2);
        assert_eq!(
            multi.segments[0].external_id.as_deref(),
            Some("GEO-ROUTE-2:0")
        );
        assert_eq!(
            multi.segments[1].external_id.as_deref(),
            Some("GEO-ROUTE-2:1")
        );
        assert_eq!(multi.segments[0].geometry.as_ref().unwrap().len(), 2);
        assert_eq!(multi.segments[1].geometry.as_ref().unwrap().len(), 3);
        assert_eq!(
            multi.segments[0].geometry_kind.as_deref(),
            Some("SIMPLIFIED_GEOMETRY")
        );
        assert_eq!(multi.segments[0].is_approximate, Some(false));
        assert!(validate_manifest(&manifest).is_empty());

        let debug = format!("{:?}", manifest);
        assert!(!debug.contains("ignored@example.test"));
        assert!(!debug.contains("raw-secret-value"));
    }

    fn base_feature() -> Value {
        json!({
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "properties": {
                    "external_id": "GEO-1",
                    "name": "Synthetic Feature",
                    "route_type": "TERRESTRIAL_FIBER",
                    "from_city": "city:a",
                    "to_city": "city:b"
                },
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[21.0, 52.2], [20.0, 52.0]]
                }
            }]
        })
    }

    fn parse_feature(value: &Value) -> Result<RouteImportManifest> {
        parse_routes_geojson(&serde_json::to_vec(value)?)
    }

    #[test]
    fn geojson_defaults_and_rejects_invalid_values() {
        let parsed = parse_feature(&base_feature()).unwrap();
        let route = &parsed.routes[0];
        assert_eq!(route.status, "UNKNOWN");
        assert_eq!(route.confidence, "UNKNOWN");
        assert!(route.owners.is_empty());
        assert_eq!(
            route.segments[0].geometry_kind.as_deref(),
            Some("SOURCE_GEOMETRY")
        );
        assert_eq!(route.segments[0].is_approximate, None);
        assert!(route.capacity_gbps.is_none());
        assert!(route.fiber_pairs.is_none());
        assert!(validate_manifest(&parsed).is_empty());

        let mut bad_geometry = base_feature();
        bad_geometry["features"][0]["geometry"] = json!({
            "type": "Point",
            "coordinates": [21.0, 52.2]
        });
        assert!(parse_feature(&bad_geometry).is_err());

        let mut one_point = base_feature();
        one_point["features"][0]["geometry"]["coordinates"] = json!([[21.0, 52.2]]);
        assert!(parse_feature(&one_point).is_err());

        let mut empty_coordinates = base_feature();
        empty_coordinates["features"][0]["geometry"]["coordinates"] = json!([]);
        assert!(parse_feature(&empty_coordinates).is_err());

        let mut bad_lon = base_feature();
        bad_lon["features"][0]["geometry"]["coordinates"] = json!([[181.0, 52.2], [20.0, 52.0]]);
        assert!(parse_feature(&bad_lon).is_err());

        let mut bad_lat = base_feature();
        bad_lat["features"][0]["geometry"]["coordinates"] = json!([[21.0, -91.0], [20.0, 52.0]]);
        assert!(parse_feature(&bad_lat).is_err());

        let mut multiline_bad_part = base_feature();
        multiline_bad_part["features"][0]["geometry"] = json!({
            "type": "MultiLineString",
            "coordinates": [[[21.0, 52.2], [20.0, 52.0]], [[21.0, 52.2]]]
        });
        assert!(parse_feature(&multiline_bad_part).is_err());

        let mut empty_multiline = base_feature();
        empty_multiline["features"][0]["geometry"] = json!({
            "type": "MultiLineString",
            "coordinates": []
        });
        assert!(parse_feature(&empty_multiline).is_err());

        for (key, value) in [
            ("route_type", json!("COPPER")),
            ("route_type", json!("")),
            ("status", json!("BROKEN")),
            ("geometry_kind", json!("SOURCE_GEOMETRY_EXTRA")),
            ("is_approximate", json!(true)),
            ("fiber_pairs", json!(0)),
            ("fiber_pairs", json!(32768)),
            ("fiber_pairs", json!(2.5)),
            ("fiber_pairs", json!("24")),
            ("capacity_gbps", json!(-1.0)),
            ("capacity_gbps", json!("100")),
            ("length_km", json!(-0.1)),
            ("length_km", json!(-5)),
            ("rfs_year", json!(1949)),
            ("rfs_year", json!(2101)),
            ("rfs_year", json!(2024.5)),
            ("confidence", json!("CERTAIN")),
            ("owners", json!([1, 2])),
            ("owners", json!(42)),
            ("landings", json!("not-an-array")),
            ("landings", json!([1])),
            ("cross_border", json!("true")),
            ("from_city", json!(123)),
        ] {
            let mut invalid = base_feature();
            invalid["features"][0]["properties"][key] = value;
            assert!(parse_feature(&invalid).is_err(), "{key} should be rejected");
        }

        let mut bad_owner = base_feature();
        bad_owner["features"][0]["properties"]["owners"] = json!(["bad@example.test"]);
        assert!(parse_feature(&bad_owner).is_err());
    }

    #[test]
    fn geojson_requires_feature_type_nonempty_endpoints_and_normalizes_optional_strings() {
        let mut wrong_type = base_feature();
        wrong_type["features"][0]["type"] = json!("Geometry");
        let error = parse_feature(&wrong_type).unwrap_err();
        assert!(error.to_string().contains("Feature"), "{error}");

        let mut missing_from = base_feature();
        missing_from["features"][0]["properties"]
            .as_object_mut()
            .unwrap()
            .remove("from_city");
        assert!(parse_feature(&missing_from).is_err());

        let mut blank_to = base_feature();
        blank_to["features"][0]["properties"]["to_city"] = json!(" \t ");
        assert!(parse_feature(&blank_to).is_err());

        let mut whitespace = base_feature();
        whitespace["features"][0]["properties"]["status"] = json!("  \t ");
        whitespace["features"][0]["properties"]["from_city"] = json!("  city:a  ");
        let parsed = parse_feature(&whitespace).unwrap();
        assert_eq!(
            parsed.routes[0].status, "UNKNOWN",
            "whitespace-only optional status normalizes to None/default"
        );
        assert_eq!(
            parsed.routes[0].segments[0].from.reference, "city:a",
            "optional strings are trimmed"
        );
    }

    #[test]
    fn csv_dir_fixture_parses() {
        let manifest = parse_csv_dir(&fixture_path("csv")).unwrap();
        assert_eq!(manifest.dataset_version, None);
        assert_eq!(manifest.landing_points.len(), 2);
        assert_eq!(manifest.landing_points[0].external_id, "LP-WAW");
        assert_eq!(manifest.landing_points[0].scope, "EUROPE");
        assert_eq!(
            manifest.landing_points[0].country_code.as_deref(),
            Some("PL")
        );
        assert_eq!(manifest.landing_points[0].latitude, Some(52.2297));
        assert_eq!(manifest.landing_points[0].longitude, Some(21.0122));
        assert_eq!(
            manifest.landing_points[0].city_ref.as_deref(),
            Some("geonames:756135")
        );
        assert_eq!(manifest.routes.len(), 1);
        let route = &manifest.routes[0];
        assert_eq!(route.external_id, "ROUTE-CSV-1");
        assert_eq!(route.cross_border, Some(true));
        assert_eq!(route.owners, vec!["Synthetic Owner A", "Synthetic Owner B"]);
        assert_eq!(route.length_km, Some(120.5));
        assert_eq!(route.capacity_gbps, Some(400.0));
        assert_eq!(route.fiber_pairs, Some(96));
        assert_eq!(route.rfs_year, Some(2024));
        assert_eq!(route.landings, vec!["LP-WAW", "LP-BER"]);
        assert_eq!(route.segments.len(), 2);
        assert_eq!(route.segments[0].external_id.as_deref(), Some("SEG-CSV-1"));
        assert_eq!(route.segments[0].from.kind, EndpointKind::City);
        assert_eq!(route.segments[0].from.reference, "geonames:756135");
        assert_eq!(route.segments[0].to.kind, EndpointKind::Landing);
        assert_eq!(route.segments[0].to.reference, "LP-WAW");
        assert_eq!(route.segments[0].geometry.as_ref().unwrap().len(), 3);
        assert_eq!(route.segments[0].is_approximate, Some(false));
        assert_eq!(route.segments[1].confidence, "MEDIUM");
        assert!(validate_manifest(&manifest).is_empty());
    }

    #[test]
    fn csv_dir_requires_all_files_and_reports_row_without_raw_values() {
        let empty = tempfile::tempdir().unwrap();
        let error = parse_csv_dir(empty.path()).unwrap_err();
        assert!(error.to_string().contains("landing_points.csv"));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("landing_points.csv"),
            "external_id,name,country_code,latitude,longitude,precision,city_ref,status\nLP-1,Landing,PL,52.2,21.0,EXACT_PUBLIC,,ACTIVE\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("routes.csv"),
            "external_id,name,route_type,status,cross_border,owners,length_km,capacity_gbps,fiber_pairs,rfs_year,confidence,landings\nR-1,Route,TERRESTRIAL_FIBER,ACTIVE,,bad@example.test,,,,,,\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("segments.csv"),
            "route_external_id,external_id,from_kind,from_ref,to_kind,to_ref,geometry_kind,geometry_json,is_approximate,confidence\n",
        )
        .unwrap();
        let error = parse_csv_dir(dir.path()).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("routes.csv"));
        assert!(message.contains("row 2"));
        assert!(message.contains("owners"));
        assert!(!message.contains("bad@example.test"));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("landing_points.csv"),
            "external_id,name,country_code,latitude,longitude,precision,city_ref,status\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("routes.csv"),
            "external_id,name,route_type,wrong_header\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("segments.csv"),
            "route_external_id,external_id,from_kind,from_ref,to_kind,to_ref,geometry_kind,geometry_json,is_approximate,confidence\n",
        )
        .unwrap();
        let error = parse_csv_dir(dir.path()).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("routes.csv"));
        assert!(message.contains("row 1"));
        assert!(message.contains("status"));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("landing_points.csv"),
            "external_id,name,country_code,latitude,longitude,precision,city_ref,status\nLP-1,Landing,PL,52.2,21.0,EXACT_PUBLIC,,ACTIVE\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("routes.csv"),
            "external_id,name,route_type,status,cross_border,owners,length_km,capacity_gbps,fiber_pairs,rfs_year,confidence,landings\nR-1,Route,TERRESTRIAL_FIBER,ACTIVE,,Owner,,,,,,\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("segments.csv"),
            "route_external_id,external_id,from_kind,from_ref,to_kind,to_ref,geometry_kind,geometry_json,is_approximate,confidence\nR-1,S-1,city,city:a,city,city:b,SOURCE_GEOMETRY,\"{bad-json-secret}\",false,HIGH\n",
        )
        .unwrap();
        let error = parse_csv_dir(dir.path()).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("segments.csv"));
        assert!(message.contains("row 2"));
        assert!(message.contains("geometry_json"));
        assert!(!message.contains("bad-json-secret"));
    }

    #[test]
    fn csv_dir_unknown_route_and_approx_rules() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("landing_points.csv"),
            "external_id,name,country_code,latitude,longitude,precision,city_ref,status\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("routes.csv"),
            "external_id,name,route_type,status,cross_border,owners,length_km,capacity_gbps,fiber_pairs,rfs_year,confidence,landings\nR-1,Route,TERRESTRIAL_FIBER,ACTIVE,,Owner,,,,,,\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("segments.csv"),
            "route_external_id,external_id,from_kind,from_ref,to_kind,to_ref,geometry_kind,geometry_json,is_approximate,confidence\nR-MISSING,S-1,city,city:a,city,city:b,STRAIGHT_APPROX,,true,MEDIUM\n",
        )
        .unwrap();
        let error = parse_csv_dir(dir.path()).unwrap_err();
        assert!(error.to_string().contains("route_external_id"));
        assert!(!error.to_string().contains("R-MISSING"));

        std::fs::write(
            dir.path().join("segments.csv"),
            "route_external_id,external_id,from_kind,from_ref,to_kind,to_ref,geometry_kind,geometry_json,is_approximate,confidence\nR-1,S-1,city,city:a,city,city:b,STRAIGHT_APPROX,,true,MEDIUM\n",
        )
        .unwrap();
        let manifest = parse_csv_dir(dir.path()).unwrap();
        assert_eq!(manifest.routes[0].segments.len(), 1);
        let segment = &manifest.routes[0].segments[0];
        assert!(segment.geometry.is_none());
        assert_eq!(segment.geometry_kind.as_deref(), Some("STRAIGHT_APPROX"));
        assert_eq!(segment.is_approximate, Some(true));
        assert!(validate_manifest(&manifest).is_empty());

        std::fs::write(
            dir.path().join("segments.csv"),
            "route_external_id,external_id,from_kind,from_ref,to_kind,to_ref,geometry_kind,geometry_json,is_approximate,confidence\nR-1,S-1,city,city:a,city,city:b,STRAIGHT_APPROX,,false,MEDIUM\n",
        )
        .unwrap();
        assert!(parse_csv_dir(dir.path()).is_err());

        std::fs::write(
            dir.path().join("segments.csv"),
            "route_external_id,external_id,from_kind,from_ref,to_kind,to_ref,geometry_kind,geometry_json,is_approximate,confidence\nR-1,S-1,planet,city:a,city,city:b,STRAIGHT_APPROX,,true,MEDIUM\n",
        )
        .unwrap();
        let error = parse_csv_dir(dir.path()).unwrap_err();
        assert!(error.to_string().contains("from_kind"));
    }

    #[test]
    fn normalize_owners_rules() {
        let owners = normalize_owners(vec![
            "  Acme  ".to_string(),
            "".to_string(),
            "Beta".to_string(),
            "Acme".to_string(),
            "   ".to_string(),
        ])
        .unwrap();
        assert_eq!(owners, vec!["Acme", "Beta"]);

        assert_eq!(normalize_owners(vec![]).unwrap(), Vec::<String>::new());
        assert!(normalize_owners(vec!["bad@example.test".to_string()]).is_err());
        assert!(normalize_owners(vec!["line\nbreak".to_string()]).is_err());
        assert!(normalize_owners(vec!["a\u{0007}b".to_string()]).is_err());
        assert!(normalize_owners(vec!["x".repeat(201)]).is_err());
        assert_eq!(normalize_owners(vec!["x".repeat(200)]).unwrap().len(), 1);

        let twenty: Vec<String> = (0..20).map(|index| format!("owner-{index}")).collect();
        assert_eq!(normalize_owners(twenty.clone()).unwrap().len(), 20);
        let mut twenty_one = twenty;
        twenty_one.push("owner-20".to_string());
        assert!(normalize_owners(twenty_one).is_err());

        let duplicates: Vec<String> = vec!["dup".to_string(); 25];
        assert_eq!(normalize_owners(duplicates).unwrap(), vec!["dup"]);
    }

    #[test]
    fn validate_manifest_reports_semantic_issues() {
        let bytes = std::fs::read(fixture_path("routes_manifest.json")).unwrap();
        let base = parse_manifest_json(&bytes).unwrap();

        let mut manifest = base.clone();
        manifest.routes[0].route_type = "COPPER".to_string();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_route_type"));

        let mut manifest = base.clone();
        manifest.routes[0].status = "BROKEN".to_string();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_status"));

        let mut manifest = base.clone();
        manifest.landing_points[0].latitude = Some(91.0);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_coordinates"));

        let mut manifest = base.clone();
        manifest.landing_points[0].precision = "ROOFTOP".to_string();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_precision"));

        let mut manifest = base.clone();
        manifest.landing_points[0].status = "BROKEN".to_string();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_status"));

        let mut manifest = base.clone();
        manifest.routes[0].landings.push("UNKNOWN-LP".to_string());
        assert!(issue_codes(&validate_manifest(&manifest)).contains("unknown_landing"));

        let mut manifest = base.clone();
        manifest.routes[0].segments[0].to.reference = "UNKNOWN-LP".to_string();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("unknown_landing"));

        let mut manifest = base.clone();
        manifest.landing_points[1].external_id = manifest.landing_points[0].external_id.clone();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("duplicate_landing_id"));

        let mut manifest = base.clone();
        let route_copy = manifest.routes[0].clone();
        manifest.routes.push(route_copy);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("duplicate_route_id"));

        let mut manifest = base.clone();
        manifest.routes[0].segments[1].external_id =
            manifest.routes[0].segments[0].external_id.clone();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("duplicate_segment_id"));

        let mut manifest = base.clone();
        manifest.routes[0].segments[0].to = manifest.routes[0].segments[0].from.clone();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("same_endpoint"));

        let mut manifest = base.clone();
        manifest.routes[0].segments[0].geometry_kind = Some("STRAIGHT_APPROX".to_string());
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_geometry_kind"));

        let mut manifest = base.clone();
        manifest.routes[0].segments[0].is_approximate = Some(true);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_approximate_flag"));

        let mut manifest = base.clone();
        manifest.routes[0].segments[0].geometry = None;
        manifest.routes[0].segments[0].geometry_kind = Some("SOURCE_GEOMETRY".to_string());
        manifest.routes[0].segments[0].is_approximate = Some(false);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_geometry_kind"));

        let mut manifest = base.clone();
        manifest.routes[0].segments[0].geometry = None;
        manifest.routes[0].segments[0].geometry_kind = Some("STRAIGHT_APPROX".to_string());
        manifest.routes[0].segments[0].is_approximate = Some(false);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_approximate_flag"));

        let mut manifest = base.clone();
        manifest.routes[0].segments[0].geometry = Some(vec![(181.0, 52.0), (20.0, 52.0)]);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_coordinates"));

        let mut manifest = base.clone();
        manifest.routes[0].segments.clear();
        manifest.routes[0].landings.clear();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("empty_route"));

        let mut manifest = base.clone();
        manifest.routes[0].owners = vec!["bad@example.test".to_string()];
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_owners"));

        let mut manifest = base.clone();
        manifest.routes[0].length_km = Some(-1.0);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_length"));

        let mut manifest = base.clone();
        manifest.routes[0].capacity_gbps = Some(-1.0);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_capacity"));

        let mut manifest = base.clone();
        manifest.routes[0].fiber_pairs = Some(0);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_fiber_pairs"));

        let mut manifest = base.clone();
        manifest.routes[0].rfs_year = Some(1949);
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_rfs_year"));

        let mut manifest = base.clone();
        manifest.routes[0].confidence = "CERTAIN".to_string();
        assert!(issue_codes(&validate_manifest(&manifest)).contains("invalid_confidence"));
    }

    #[test]
    fn validate_manifest_global_external_landing_rule() {
        fn external_landing(
            id: &str,
            code: &str,
            name: &str,
            lat: f64,
            lon: f64,
        ) -> ParsedLandingPoint {
            ParsedLandingPoint {
                external_id: id.to_string(),
                name: format!("External Landing {id}"),
                scope: "EXTERNAL".to_string(),
                country_code: None,
                external_country_code: Some(code.to_string()),
                external_country_name: Some(name.to_string()),
                latitude: Some(lat),
                longitude: Some(lon),
                precision: "EXACT_PUBLIC".to_string(),
                city_ref: None,
                status: "ACTIVE".to_string(),
            }
        }

        fn external_manifest(
            route_type: &str,
            landings: &[&str],
            to_city: bool,
            include_europe_landing: bool,
        ) -> RouteImportManifest {
            let mut landing_points = vec![
                external_landing("EXT-1", "US", "United States", 40.0, -74.0),
                external_landing("EXT-2", "BR", "Brazil", -23.0, -46.0),
            ];
            if include_europe_landing {
                landing_points.push(ParsedLandingPoint {
                    external_id: "EU-1".to_string(),
                    name: "Europe Landing".to_string(),
                    scope: "EUROPE".to_string(),
                    country_code: Some("PL".to_string()),
                    external_country_code: None,
                    external_country_name: None,
                    latitude: Some(52.0),
                    longitude: Some(21.0),
                    precision: "EXACT_PUBLIC".to_string(),
                    city_ref: None,
                    status: "ACTIVE".to_string(),
                });
            }
            let to = if to_city {
                EndpointRef {
                    kind: EndpointKind::City,
                    reference: "city:london".to_string(),
                }
            } else {
                EndpointRef {
                    kind: EndpointKind::Landing,
                    reference: "EXT-2".to_string(),
                }
            };
            RouteImportManifest {
                dataset_version: None,
                landing_points,
                routes: vec![ParsedRoute {
                    external_id: "R-EXT".to_string(),
                    name: "External Route".to_string(),
                    route_type: route_type.to_string(),
                    status: "ACTIVE".to_string(),
                    cross_border: None,
                    owners: vec![],
                    length_km: None,
                    capacity_gbps: None,
                    fiber_pairs: None,
                    rfs_year: None,
                    confidence: "MEDIUM".to_string(),
                    landings: landings.iter().map(|id| (*id).to_string()).collect(),
                    segments: vec![ParsedSegment {
                        external_id: Some("S-1".to_string()),
                        from: EndpointRef {
                            kind: EndpointKind::Landing,
                            reference: "EXT-1".to_string(),
                        },
                        to,
                        geometry: Some(vec![(21.0, 52.0), (20.0, 52.0)]),
                        geometry_kind: Some("SOURCE_GEOMETRY".to_string()),
                        is_approximate: Some(false),
                        confidence: "MEDIUM".to_string(),
                    }],
                }],
            }
        }

        let terrestrial = external_manifest("TERRESTRIAL_FIBER", &["EXT-1"], true, false);
        assert!(
            issue_codes(&validate_manifest(&terrestrial)).contains("external_landing_route_type")
        );

        let submarine_only_external =
            external_manifest("SUBMARINE_CABLE", &["EXT-1"], false, false);
        let issues = validate_manifest(&submarine_only_external);
        let codes = issue_codes(&issues);
        assert!(codes.contains("external_landing_no_europe"));
        assert!(!codes.contains("external_landing_route_type"));

        let submarine_city_endpoint = external_manifest("SUBMARINE_CABLE", &["EXT-1"], true, false);
        assert!(validate_manifest(&submarine_city_endpoint).is_empty());

        let submarine_with_europe_landing =
            external_manifest("SUBMARINE_CABLE", &["EXT-1", "EU-1"], false, true);
        assert!(validate_manifest(&submarine_with_europe_landing).is_empty());

        let terrestrial_with_europe_landing =
            external_manifest("TERRESTRIAL_FIBER", &["EXT-1", "EU-1"], false, true);
        assert!(
            issue_codes(&validate_manifest(&terrestrial_with_europe_landing))
                .contains("external_landing_route_type")
        );
    }

    #[test]
    fn unknown_fields_are_ignored_and_absent_from_manifest() {
        let mut value = base_manifest();
        value["contact_email"] = json!("secret-root@example.test");
        value["landing_points"][0]["contact_email"] = json!("secret-landing@example.test");
        value["landing_points"][0]["phone"] = json!("+48111222333");
        value["landing_points"][0]["raw"] = json!({"contact": "secret-raw"});
        value["routes"][0]["contact_email"] = json!("secret-route@example.test");
        value["routes"][0]["raw"] = json!("secret-raw-route");
        value["routes"][0]["segments"][0]["contact_email"] = json!("secret-segment@example.test");
        let manifest = parse_value(&value).unwrap();
        assert!(validate_manifest(&manifest).is_empty());
        let debug = format!("{:?}", manifest);
        for secret in [
            "secret-root@example.test",
            "secret-landing@example.test",
            "+48111222333",
            "secret-raw",
            "secret-route@example.test",
            "secret-raw-route",
            "secret-segment@example.test",
        ] {
            assert!(!debug.contains(secret));
        }
    }

    #[test]
    fn ofds_span_mapping_uses_only_source_fields() {
        let span = json!({
            "capacity": 400.5,
            "fibreCount": 96,
            "fibreLength": 1234.5,
            "medium": "terrestrial"
        });
        assert_eq!(map_ofds_span_fields(&span), (Some(400.5), Some(96)));

        let missing = json!({"capacity": null});
        assert_eq!(map_ofds_span_fields(&missing), (None, None));

        let empty = json!({});
        assert_eq!(map_ofds_span_fields(&empty), (None, None));

        let out_of_range = json!({"capacity": -1.0, "fibreCount": 0});
        assert_eq!(map_ofds_span_fields(&out_of_range), (None, None));

        let wrong_types = json!({"capacity": "400", "fibreCount": 2.5});
        assert_eq!(map_ofds_span_fields(&wrong_types), (None, None));

        let float_integer = json!({"capacity": 10, "fibreCount": 12.0});
        assert_eq!(map_ofds_span_fields(&float_integer), (Some(10.0), Some(12)));
    }
}
