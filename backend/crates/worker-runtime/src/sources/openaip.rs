//! OpenAIP Poland exports (Phase C3), implemented behind a licence gate.
//!
//! OpenAIP is CC BY-NC 4.0. The source is seeded `enabled = false` and
//! `license_status = 'pending'`, so [`run`] refuses before any network request
//! until legal approval. The parser is exercised by unit tests only.
//!
//! Source conventions handled here:
//! * stable identity is `properties._id`, never the sequential `Feature.id`;
//! * coordinates are GeoJSON `[longitude, latitude]`;
//! * elevations and runway dimensions are metres;
//! * navaid `frequency.unit` is 1 = kHz, 2 = MHz;
//! * airspace limits are 0 = metres, 1 = feet, 6 = flight level;
//! * airport runways are directional entries and are paired into physical
//!   strips with LE/HE ends.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ETAG, LAST_MODIFIED, RETRY_AFTER, USER_AGENT};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;
use crate::sources::ourairports::parse_mhz_to_hz;

const SOURCE: &str = "OPENAIP";

/// Explicit per-run request cap (3).
pub const MAX_REQUESTS_PER_RUN: usize = 3;
const LICENSE: &str = "CC BY-NC 4.0";
const ATTRIBUTION: &str = "OpenAIP";
const CONFIDENCE: &str = "MEDIUM";
const USER_AGENT_VALUE: &str = "rf-platform-openaip/0.1";
const REQUEST_TIMEOUT_SECS: u64 = 120;
const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;
const BATCH_SIZE: usize = 500;

const DATASETS: [&str; 3] = ["pl_apt.geojson", "pl_nav.geojson", "pl_asp.geojson"];

/// One OpenAIP airport with its child frequencies and paired runways.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenAipAirport {
    pub external_id: String,
    pub ident: Option<String>,
    pub icao: Option<String>,
    pub iata: Option<String>,
    pub name: String,
    pub airport_type: Option<String>,
    pub country: Option<String>,
    pub elevation_m: Option<f64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub frequencies: Vec<OpenAipFrequency>,
    pub runways: Vec<OpenAipRunway>,
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpenAipFrequency {
    pub external_id: String,
    pub frequency_type: Option<String>,
    pub description: Option<String>,
    pub frequency_hz: i64,
    pub raw: Value,
}

/// A physical runway after pairing OpenAIP's directional entries.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenAipRunway {
    pub external_id: String,
    pub le_ident: Option<String>,
    pub le_heading: Option<f64>,
    pub he_ident: Option<String>,
    pub he_heading: Option<f64>,
    pub length_m: Option<f64>,
    pub width_m: Option<f64>,
    pub surface: Option<String>,
    pub lighted: Option<bool>,
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpenAipNavaid {
    pub external_id: String,
    pub ident: Option<String>,
    pub name: Option<String>,
    pub navaid_type: Option<String>,
    pub frequency_hz: i64,
    pub elevation_m: Option<f64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub country: Option<String>,
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpenAipAirspace {
    pub external_id: String,
    pub name: String,
    pub airspace_class: Option<String>,
    pub airspace_type: Option<String>,
    pub icao: Option<String>,
    pub country: Option<String>,
    pub lower_limit_m: Option<f64>,
    pub upper_limit_m: Option<f64>,
    pub lower_raw: Value,
    pub upper_raw: Value,
    pub geometry: Value,
    pub raw: Value,
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn number(object: &Map<String, Value>, key: &str) -> Option<f64> {
    object
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

fn integer(object: &Map<String, Value>, key: &str) -> Option<i64> {
    object.get(key).and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_u64().and_then(|value| i64::try_from(value).ok()))
    })
}

fn valid_icao(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 4 && value.bytes().all(|byte| byte.is_ascii_uppercase()))
        .then(|| value.to_string())
}

fn valid_iata(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase()))
        .then(|| value.to_string())
}

fn feature_collection(body: &str) -> Result<Vec<Value>> {
    let payload: Value =
        serde_json::from_str(body).context("OpenAIP response is not valid JSON")?;
    let features = payload
        .get("features")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("OpenAIP response has no features array"))?;
    Ok(features.clone())
}

fn point_coordinates(geometry: &Value) -> Option<(f64, f64)> {
    if geometry.get("type").and_then(Value::as_str) != Some("Point") {
        return None;
    }
    let coordinates = geometry.get("coordinates")?.as_array()?;
    let longitude = coordinates.first()?.as_f64()?;
    let latitude = coordinates.get(1)?.as_f64()?;
    Some((latitude, longitude))
}

fn has_polygon_geometry(geometry: &Value) -> bool {
    match geometry.get("type").and_then(Value::as_str) {
        Some("Polygon") => geometry
            .get("coordinates")
            .and_then(Value::as_array)
            .and_then(|rings| rings.first())
            .and_then(Value::as_array)
            .is_some_and(|ring| ring.len() >= 4),
        Some("MultiPolygon") => geometry
            .get("coordinates")
            .and_then(Value::as_array)
            .and_then(|polygons| polygons.first())
            .and_then(Value::as_array)
            .and_then(|rings| rings.first())
            .and_then(Value::as_array)
            .is_some_and(|ring| ring.len() >= 4),
        _ => false,
    }
}

fn airport_type_label(code: i64) -> Option<String> {
    Some(
        match code {
            0 => "Airport",
            1 => "Glider Site",
            2 => "Airfield Civil",
            3 => "International Airport",
            4 => "Heliport Military",
            5 => "Military Aerodrome",
            6 => "Ultra Light Flying Site",
            7 => "Heliport Civil",
            8 => "closed_airport",
            9 => "Airport/Airfield IFR",
            10 => "Airfield Water",
            11 => "Landing Strip",
            12 => "Agricultural Landing Strip",
            13 => "Altiport",
            _ => return None,
        }
        .to_string(),
    )
}

fn navaid_type_label(code: i64) -> Option<String> {
    Some(
        match code {
            0 => "DME",
            1 => "TACAN",
            2 => "NDB",
            3 => "VOR",
            4 => "VOR-DME",
            5 => "VORTAC",
            6 => "DVOR",
            7 => "DVOR-DME",
            8 => "DVORTAC",
            _ => return None,
        }
        .to_string(),
    )
}

fn frequency_type_label(code: i64) -> Option<String> {
    Some(
        match code {
            0 => "Approach",
            1 => "APRON",
            2 => "Arrival",
            3 => "Center",
            4 => "CTAF",
            5 => "Delivery",
            6 => "Departure",
            7 => "FIS",
            8 => "Gliding",
            9 => "Ground",
            10 => "Information",
            11 => "Multicom",
            12 => "Unicom",
            13 => "Radar",
            14 => "Tower",
            15 => "ATIS",
            16 => "Radio",
            17 => "Other",
            18 => "AIRMET",
            19 => "AWOS",
            20 => "Lights",
            21 => "VOLMET",
            22 => "AFIS",
            23 => "ASOS",
            24 => "AWIS",
            25 => "Emergency",
            26 => "Clearance Delivery",
            27 => "Remote Com Outlet",
            28 => "Ground Com Outlet",
            29 => "Flight Service Station",
            30 => "Class C",
            31 => "Class B",
            32 => "VFR Advisory",
            33 => "TRSA",
            _ => return None,
        }
        .to_string(),
    )
}

fn airspace_type_label(code: i64) -> Option<String> {
    Some(
        match code {
            0 => "Other",
            1 => "Restricted",
            2 => "Danger",
            3 => "Prohibited",
            4 => "CTR",
            5 => "TMZ",
            6 => "RMZ",
            7 => "TMA",
            8 => "TRA",
            9 => "TSA",
            10 => "FIR",
            11 => "UIR",
            12 => "ADIZ",
            13 => "ATZ",
            14 => "MATZ",
            15 => "Airway",
            16 => "MTR",
            17 => "Alert Area",
            18 => "Warning Area",
            19 => "Protected Area",
            20 => "HTZ",
            21 => "Gliding Sector",
            22 => "TRP",
            23 => "TIZ",
            24 => "TIA",
            25 => "MTA",
            26 => "CTA",
            27 => "ACC",
            28 => "Sporting/Recreational",
            29 => "Low Altitude Overflight Restriction",
            30 => "Military Route",
            31 => "TFR",
            32 => "VFR Sector",
            33 => "FIS Sector",
            34 => "LTA",
            35 => "UTA",
            36 => "MCTR",
            _ => return None,
        }
        .to_string(),
    )
}

fn airspace_class_label(code: i64) -> Option<String> {
    Some(
        match code {
            0 => "A",
            1 => "B",
            2 => "C",
            3 => "D",
            4 => "E",
            5 => "F",
            6 => "G",
            8 => "SUA",
            _ => return None,
        }
        .to_string(),
    )
}

fn surface_label(code: i64) -> Option<String> {
    Some(
        match code {
            0 => "Asphalt",
            1 => "Concrete",
            2 => "Grass",
            3 => "Sand",
            4 => "Water",
            5 => "Bituminous tar or asphalt",
            6 => "Brick",
            7 => "Macadam or tarmac",
            8 => "Stone",
            9 => "Coral",
            10 => "Clay",
            11 => "Laterite",
            12 => "Gravel",
            13 => "Earth",
            14 => "Ice",
            15 => "Snow",
            16 => "Protective laminate",
            17 => "Metal",
            18 => "Landing mat",
            19 => "Pierced steel planking",
            20 => "Wood",
            21 => "Non Bituminous mix",
            22 => "Unknown",
            _ => return None,
        }
        .to_string(),
    )
}

fn limit_metres(limit: Option<&Value>) -> Option<f64> {
    let limit = limit?.as_object()?;
    let value = limit.get("value").and_then(Value::as_f64)?;
    let unit = limit.get("unit").and_then(Value::as_i64).unwrap_or(0);
    let metres = match unit {
        0 => value,
        1 => value * 0.3048,
        6 => value * 30.48,
        _ => return None,
    };
    Some(metres)
}

fn metres_field(object: &Map<String, Value>, key: &str) -> Option<f64> {
    let field = object.get(key)?.as_object()?;
    let value = field.get("value")?.as_f64()?;
    let unit = field.get("unit").and_then(Value::as_i64).unwrap_or(0);
    // OpenAIP publishes metres for airport elevations and runway dimensions.
    (unit == 0).then_some(value)
}

fn surface_of(runway: &Map<String, Value>) -> Option<String> {
    let surface = runway.get("surface")?.as_object()?;
    if let Some(code) = surface.get("mainComposite").and_then(Value::as_i64) {
        return surface_label(code);
    }
    surface
        .get("composition")
        .and_then(Value::as_array)
        .and_then(|values| values.first())
        .and_then(Value::as_i64)
        .and_then(surface_label)
}

fn runway_lighted(runway: &Map<String, Value>) -> Option<bool> {
    if let Some(systems) = runway.get("lightingSystem").and_then(Value::as_array) {
        return Some(!systems.is_empty());
    }
    runway.get("pilotCtrlLighting").and_then(Value::as_bool)
}

fn designator_parts(designator: &str) -> Option<(i64, Option<char>)> {
    let normalized = designator.trim().to_ascii_uppercase();
    let digits: String = normalized
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let number = digits
        .parse::<i64>()
        .ok()
        .filter(|value| (1..=36).contains(value))?;
    let suffix = match normalized[digits.len()..].chars().next() {
        None => None,
        Some('L') => Some('L'),
        Some('C') => Some('C'),
        Some('R') => Some('R'),
        Some(_) => return None,
    };
    Some((number, suffix))
}

fn canonical_designator(number: i64, suffix: Option<char>) -> String {
    match suffix {
        Some(suffix) => format!("{number:02}{suffix}"),
        None => format!("{number:02}"),
    }
}

fn reciprocal_designator(designator: &str) -> Option<String> {
    let (number, suffix) = designator_parts(designator)?;
    let reciprocal = if number > 18 {
        number - 18
    } else {
        number + 18
    };
    let reciprocal_suffix = match suffix {
        Some('L') => Some('R'),
        Some('R') => Some('L'),
        Some('C') => Some('C'),
        Some(_) => return None,
        None => None,
    };
    Some(canonical_designator(reciprocal, reciprocal_suffix))
}

/// Pairs directional runway entries by exact reciprocal designator, including
/// the L/C/R suffix. `07L`/`25R` and `07R`/`25L` are separate physical strips;
/// grouping by the numeric heading alone would collapse parallel runways.
type RunwayDirection<'a> = (i64, &'a Map<String, Value>);

fn pair_runways(airport_id: &str, runways: &[Value]) -> Vec<OpenAipRunway> {
    let mut groups: BTreeMap<(String, String), Vec<RunwayDirection<'_>>> = BTreeMap::new();
    let mut ungrouped = Vec::new();

    for runway in runways {
        let Some(object) = runway.as_object() else {
            continue;
        };
        let designator = object
            .get("designator")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match designator_parts(&designator) {
            Some((number, suffix)) => {
                let canonical = canonical_designator(number, suffix);
                let reciprocal =
                    reciprocal_designator(&designator).unwrap_or_else(|| canonical.clone());
                let key = if canonical <= reciprocal {
                    (canonical, reciprocal)
                } else {
                    (reciprocal, canonical)
                };
                groups.entry(key).or_default().push((number, object));
            }
            None => ungrouped.push(object),
        }
    }

    let mut paired = Vec::new();
    for (_, mut directions) in groups {
        directions.sort_by_key(|(number, _)| *number);
        let lower = directions
            .iter()
            .map(|(number, _)| *number)
            .min()
            .expect("a runway group has at least one direction");
        let le = directions
            .iter()
            .find(|(number, _)| *number == lower)
            .or_else(|| directions.first())
            .map(|(_, object)| *object);
        let he = directions
            .iter()
            .find(|(number, _)| *number != lower)
            .map(|(_, object)| *object);
        if let Some(le) = le {
            paired.push(build_runway(airport_id, Some(le), he));
        }
    }
    for runway in ungrouped {
        paired.push(build_runway(airport_id, Some(runway), None));
    }
    paired
}

fn build_runway(
    airport_id: &str,
    le: Option<&Map<String, Value>>,
    he: Option<&Map<String, Value>>,
) -> OpenAipRunway {
    let primary = le.or(he).expect("at least one runway direction");
    let external_id = primary
        .get("_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            he.and_then(|runway| runway.get("_id"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            let designator = primary
                .get("designator")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            format!("{airport_id}:{designator}")
        });

    OpenAipRunway {
        external_id,
        le_ident: le.and_then(|runway| text(runway, "designator")),
        le_heading: le.and_then(|runway| number(runway, "trueHeading")),
        he_ident: he.and_then(|runway| text(runway, "designator")),
        he_heading: he.and_then(|runway| number(runway, "trueHeading")),
        length_m: primary
            .get("dimension")
            .and_then(Value::as_object)
            .and_then(|dimension| metres_field(dimension, "length")),
        width_m: primary
            .get("dimension")
            .and_then(Value::as_object)
            .and_then(|dimension| metres_field(dimension, "width")),
        surface: surface_of(primary),
        lighted: runway_lighted(primary),
        raw: json!({
            "le": le.cloned().map(Value::Object),
            "he": he.cloned().map(Value::Object),
        }),
    }
}

/// Parses the airports export.
pub fn parse_airports(body: &str) -> Result<Vec<OpenAipAirport>> {
    let mut airports = Vec::new();
    for feature in feature_collection(body)? {
        let Some(properties) = feature.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let Some(external_id) = text(properties, "_id") else {
            continue;
        };
        let Some(name) = text(properties, "name") else {
            continue;
        };
        let (latitude, longitude) = feature
            .get("geometry")
            .and_then(point_coordinates)
            .map_or((None, None), |(latitude, longitude)| {
                (Some(latitude), Some(longitude))
            });

        let runway_values = properties
            .get("runways")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let runways = pair_runways(&external_id, &runway_values);

        let frequency_values = properties
            .get("frequencies")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let frequencies = frequency_values
            .iter()
            .enumerate()
            .filter_map(|(index, frequency)| {
                let object = frequency.as_object()?;
                let value = object.get("value")?.as_str()?;
                let frequency_hz = parse_mhz_to_hz(value)?;
                if frequency_hz <= 0 {
                    return None;
                }
                let external_id =
                    text(object, "_id").unwrap_or_else(|| format!("{external_id}:freq:{index}"));
                Some(OpenAipFrequency {
                    external_id,
                    frequency_type: integer(object, "type").and_then(frequency_type_label),
                    description: text(object, "name"),
                    frequency_hz,
                    raw: frequency.clone(),
                })
            })
            .collect();

        let icao = text(properties, "icaoCode").and_then(|value| valid_icao(&value));
        airports.push(OpenAipAirport {
            external_id,
            ident: text(properties, "icaoCode").or_else(|| text(properties, "altIdentifier")),
            icao,
            iata: text(properties, "iataCode").and_then(|value| valid_iata(&value)),
            name,
            airport_type: integer(properties, "type").and_then(airport_type_label),
            country: text(properties, "country"),
            elevation_m: metres_field(properties, "elevation"),
            latitude,
            longitude,
            frequencies,
            runways,
            raw: Value::Object(properties.clone()),
        });
    }
    Ok(airports)
}

/// Parses the navaids export. The frequency unit varies per row.
pub fn parse_navaids(body: &str) -> Result<Vec<OpenAipNavaid>> {
    let mut navaids = Vec::new();
    for feature in feature_collection(body)? {
        let Some(properties) = feature.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let Some(external_id) = text(properties, "_id") else {
            continue;
        };
        let Some(frequency) = properties.get("frequency").and_then(Value::as_object) else {
            continue;
        };
        let Some(value) = frequency.get("value").and_then(Value::as_str) else {
            continue;
        };
        let unit = frequency.get("unit").and_then(Value::as_i64).unwrap_or(2);
        let Some(frequency_hz) = parse_navaid_frequency(value, unit) else {
            continue;
        };
        let (latitude, longitude) = feature
            .get("geometry")
            .and_then(point_coordinates)
            .map_or((None, None), |(latitude, longitude)| {
                (Some(latitude), Some(longitude))
            });

        navaids.push(OpenAipNavaid {
            external_id,
            ident: text(properties, "identifier"),
            name: text(properties, "name"),
            navaid_type: integer(properties, "type").and_then(navaid_type_label),
            frequency_hz,
            elevation_m: metres_field(properties, "elevation"),
            latitude,
            longitude,
            country: text(properties, "country"),
            raw: Value::Object(properties.clone()),
        });
    }
    Ok(navaids)
}

fn parse_navaid_frequency(value: &str, unit: i64) -> Option<i64> {
    match unit {
        1 => parse_mhz_to_hz(value).map(|hertz| hertz / 1_000),
        2 => parse_mhz_to_hz(value),
        _ => None,
    }
    .filter(|hertz| *hertz > 0)
}

/// Parses the airspaces export.
pub fn parse_airspaces(body: &str) -> Result<Vec<OpenAipAirspace>> {
    let mut airspaces = Vec::new();
    for feature in feature_collection(body)? {
        let Some(properties) = feature.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let Some(external_id) = text(properties, "_id") else {
            continue;
        };
        let Some(name) = text(properties, "name") else {
            continue;
        };
        let geometry = feature.get("geometry").cloned().unwrap_or(Value::Null);
        if !has_polygon_geometry(&geometry) {
            continue;
        }

        let lower_raw = properties.get("lowerLimit").cloned().unwrap_or(Value::Null);
        let upper_raw = properties.get("upperLimit").cloned().unwrap_or(Value::Null);

        airspaces.push(OpenAipAirspace {
            external_id,
            name,
            airspace_class: integer(properties, "icaoClass").and_then(airspace_class_label),
            airspace_type: integer(properties, "type").and_then(airspace_type_label),
            icao: text(properties, "icaoCode").and_then(|value| valid_icao(&value)),
            country: text(properties, "country"),
            lower_limit_m: limit_metres(properties.get("lowerLimit")),
            upper_limit_m: limit_metres(properties.get("upperLimit")),
            lower_raw,
            upper_raw,
            geometry,
            raw: Value::Object(properties.clone()),
        });
    }
    Ok(airspaces)
}

enum FetchedFileOutcome {
    Fresh(FetchedFile),
    NotModified,
    Backoff,
}

struct FetchedFile {
    name: &'static str,
    request_key: String,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256: String,
    body: String,
}

fn export_base(bulk_source_url: &str) -> Result<String> {
    let url = bulk_source_url.trim().trim_end_matches('/');
    if url.is_empty() {
        bail!("OPENAIP has an empty bulk source URL");
    }
    match url.rsplit_once('/') {
        Some((base, last)) if last.ends_with(".geojson") => Ok(base.to_string()),
        _ => Ok(url.to_string()),
    }
}

async fn fetch_file(
    pool: &PgPool,
    client: &reqwest::Client,
    name: &'static str,
    url: &str,
    request_key: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<FetchedFileOutcome> {
    if http_cache::cache_backoff_active(pool, SOURCE, request_key, now).await? {
        tracing::info!(
            dataset = name,
            "OpenAIP export is in cache backoff; skipping"
        );
        return Ok(FetchedFileOutcome::Backoff);
    }
    http_cache::acquire_request_slot(cap, pool, SOURCE, request_key, now).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, request_key).await?;
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(url).header(USER_AGENT, USER_AGENT_VALUE),
        &conditional,
    );

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("OpenAIP request failed: {}", error.without_url());
            record_cache_error(
                pool,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return Err(anyhow!(message));
        }
    };
    let status = response.status();
    let etag = header_value(&response, ETAG);
    let last_modified = header_value(&response, LAST_MODIFIED);

    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(FetchedFileOutcome::NotModified);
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
            request_key,
            now,
            error_status,
            &format!("OpenAIP HTTP {status}"),
            next,
        )
        .await?;
        bail!("OpenAIP rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::record_error(
            pool,
            SOURCE,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("OpenAIP HTTP {status}"),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await?;
        bail!("OpenAIP fetch failed: HTTP {status}");
    }

    let processed: Result<Option<(String, String)>> = async {
        let bytes = read_body(response).await?;
        let sha256 = hex::encode(Sha256::digest(&bytes));
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            return Ok(None);
        }
        let body = String::from_utf8(bytes)
            .map_err(|error| anyhow!("OpenAIP export is not UTF-8: {error}"))?;
        Ok(Some((sha256, body)))
    }
    .await;

    match processed {
        Ok(None) => Ok(FetchedFileOutcome::NotModified),
        Ok(Some((sha256, body))) => Ok(FetchedFileOutcome::Fresh(FetchedFile {
            name,
            request_key: request_key.to_string(),
            etag,
            last_modified,
            sha256,
            body,
        })),
        Err(error) => {
            let message = format!(
                "OpenAIP response processing failed: {}",
                http_cache::without_url_message(&error)
            );
            record_cache_error(
                pool,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            Err(error)
        }
    }
}

async fn read_body(response: reqwest::Response) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        bail!("OpenAIP response exceeds the 32 MiB limit");
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| anyhow!("OpenAIP body read failed: {}", error.without_url()))?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        bail!("OpenAIP response exceeds the 32 MiB limit");
    }
    Ok(bytes.to_vec())
}

fn header_value(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

async fn record_cache_error(
    pool: &PgPool,
    request_key: &str,
    now: DateTime<Utc>,
    status: fetch_runtime::ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    http_cache::log_record_error(
        pool,
        SOURCE,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
    )
    .await;
}

fn unique_by_id<'a, T>(rows: &'a [T], external_id: impl Fn(&'a T) -> &'a str) -> Vec<&'a T> {
    let mut unique: BTreeMap<&str, &T> = BTreeMap::new();
    for row in rows {
        unique.insert(external_id(row), row);
    }
    unique.into_values().collect()
}

async fn upsert(
    pool: &PgPool,
    run_start: DateTime<Utc>,
    airports: &[OpenAipAirport],
    navaids: &[OpenAipNavaid],
    airspaces: &[OpenAipAirspace],
) -> Result<RunStats> {
    let mut frequencies = Vec::new();
    let mut runways = Vec::new();
    for airport in airports {
        frequencies.extend(airport.frequencies.iter().map(|frequency| {
            (
                airport.external_id.as_str(),
                airport.ident.as_deref(),
                frequency,
            )
        }));
        runways.extend(airport.runways.iter().map(|runway| {
            (
                airport.external_id.as_str(),
                airport.ident.as_deref(),
                runway,
            )
        }));
    }

    let mut tx = pool.begin().await?;

    let existing_airports = count_existing(&mut tx, "external_airports").await?;
    let existing_navaids = count_existing(&mut tx, "external_navaids").await?;
    let existing_airspaces = count_existing(&mut tx, "external_airspaces").await?;
    let existing_frequencies = count_existing(&mut tx, "external_airport_frequencies").await?;
    let existing_runways = count_existing(&mut tx, "external_runways").await?;

    for chunk in airports.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_airports
                 (source, external_id, ident, icao, iata, name, airport_type,
                  country, elevation_m, latitude, longitude, location, license,
                  attribution, confidence, raw, fetched_at, updated_at)
             ",
        );
        query.push_values(chunk, |mut row, airport| {
            row.push_bind(SOURCE)
                .push_bind(&airport.external_id)
                .push_bind(&airport.ident)
                .push_bind(&airport.icao)
                .push_bind(&airport.iata)
                .push_bind(&airport.name)
                .push_bind(&airport.airport_type)
                .push_bind(&airport.country)
                .push_bind(airport.elevation_m)
                .push_bind(airport.latitude)
                .push_bind(airport.longitude)
                .push("ST_SetSRID(ST_MakePoint(")
                .push_bind_unseparated(airport.longitude)
                .push_unseparated(", ")
                .push_bind_unseparated(airport.latitude)
                .push_unseparated("), 4326)::geography")
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(CONFIDENCE)
                .push_bind(&airport.raw)
                .push_bind(run_start)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 ident = EXCLUDED.ident, icao = EXCLUDED.icao, iata = EXCLUDED.iata, \
                 name = EXCLUDED.name, airport_type = EXCLUDED.airport_type, \
                 country = EXCLUDED.country, elevation_m = EXCLUDED.elevation_m, \
                 latitude = EXCLUDED.latitude, longitude = EXCLUDED.longitude, \
                 location = EXCLUDED.location, license = EXCLUDED.license, \
                 attribution = EXCLUDED.attribution, confidence = EXCLUDED.confidence, \
                 raw = EXCLUDED.raw, fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now(), missing_since = NULL",
        );
        query.build().execute(&mut *tx).await?;
    }

    let unique_frequencies = unique_by_id(&frequencies, |(_, _, frequency)| &frequency.external_id);
    for chunk in unique_frequencies.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_airport_frequencies
                 (source, external_id, airport_external_id, airport_ident,
                  frequency_type, description, frequency_hz, raw, fetched_at,
                  updated_at)
             ",
        );
        query.push_values(chunk, |mut row, (airport_id, airport_ident, frequency)| {
            row.push_bind(SOURCE)
                .push_bind(&frequency.external_id)
                .push_bind(*airport_id)
                .push_bind(*airport_ident)
                .push_bind(&frequency.frequency_type)
                .push_bind(&frequency.description)
                .push_bind(frequency.frequency_hz)
                .push_bind(&frequency.raw)
                .push_bind(run_start)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 airport_external_id = EXCLUDED.airport_external_id, \
                 airport_ident = EXCLUDED.airport_ident, \
                 frequency_type = EXCLUDED.frequency_type, \
                 description = EXCLUDED.description, \
                 frequency_hz = EXCLUDED.frequency_hz, raw = EXCLUDED.raw, \
                 fetched_at = EXCLUDED.fetched_at, updated_at = now(), \
                 missing_since = NULL",
        );
        query.build().execute(&mut *tx).await?;
    }

    let unique_runways = unique_by_id(&runways, |(_, _, runway)| &runway.external_id);
    for chunk in unique_runways.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_runways
                 (source, external_id, airport_external_id, airport_ident,
                  length_m, width_m, surface, lighted, le_ident, le_heading,
                  he_ident, he_heading, raw, fetched_at, updated_at)
             ",
        );
        query.push_values(chunk, |mut row, (airport_id, airport_ident, runway)| {
            row.push_bind(SOURCE)
                .push_bind(&runway.external_id)
                .push_bind(*airport_id)
                .push_bind(*airport_ident)
                .push_bind(runway.length_m)
                .push_bind(runway.width_m)
                .push_bind(&runway.surface)
                .push_bind(runway.lighted)
                .push_bind(&runway.le_ident)
                .push_bind(runway.le_heading)
                .push_bind(&runway.he_ident)
                .push_bind(runway.he_heading)
                .push_bind(&runway.raw)
                .push_bind(run_start)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 airport_external_id = EXCLUDED.airport_external_id, \
                 airport_ident = EXCLUDED.airport_ident, \
                 length_m = EXCLUDED.length_m, width_m = EXCLUDED.width_m, \
                 surface = EXCLUDED.surface, lighted = EXCLUDED.lighted, \
                 le_ident = EXCLUDED.le_ident, le_heading = EXCLUDED.le_heading, \
                 he_ident = EXCLUDED.he_ident, he_heading = EXCLUDED.he_heading, \
                 raw = EXCLUDED.raw, fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now(), missing_since = NULL",
        );
        query.build().execute(&mut *tx).await?;
    }

    let unique_navaids = unique_by_id(navaids, |navaid| &navaid.external_id);
    for chunk in unique_navaids.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_navaids
                 (source, external_id, ident, name, navaid_type, frequency_hz,
                  latitude, longitude, location, elevation_m, iso_country, license,
                  attribution, confidence, raw, fetched_at, updated_at)
             ",
        );
        query.push_values(chunk, |mut row, navaid| {
            row.push_bind(SOURCE)
                .push_bind(&navaid.external_id)
                .push_bind(&navaid.ident)
                .push_bind(&navaid.name)
                .push_bind(&navaid.navaid_type)
                .push_bind(navaid.frequency_hz)
                .push_bind(navaid.latitude)
                .push_bind(navaid.longitude)
                .push("ST_SetSRID(ST_MakePoint(")
                .push_bind_unseparated(navaid.longitude)
                .push_unseparated(", ")
                .push_bind_unseparated(navaid.latitude)
                .push_unseparated("), 4326)::geography")
                .push_bind(navaid.elevation_m)
                .push_bind(&navaid.country)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(CONFIDENCE)
                .push_bind(&navaid.raw)
                .push_bind(run_start)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 ident = EXCLUDED.ident, name = EXCLUDED.name, \
                 navaid_type = EXCLUDED.navaid_type, \
                 frequency_hz = EXCLUDED.frequency_hz, latitude = EXCLUDED.latitude, \
                 longitude = EXCLUDED.longitude, location = EXCLUDED.location, \
                 elevation_m = EXCLUDED.elevation_m, iso_country = EXCLUDED.iso_country, \
                 license = EXCLUDED.license, attribution = EXCLUDED.attribution, \
                 confidence = EXCLUDED.confidence, raw = EXCLUDED.raw, \
                 fetched_at = EXCLUDED.fetched_at, updated_at = now(), \
                 missing_since = NULL",
        );
        query.build().execute(&mut *tx).await?;
    }

    let unique_airspaces = unique_by_id(airspaces, |airspace| &airspace.external_id);
    for chunk in unique_airspaces.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_airspaces
                 (source, external_id, name, airspace_class, airspace_type, icao,
                  country, lower_limit_m, upper_limit_m, lower_raw, upper_raw,
                  geometry, license, attribution, confidence, raw, fetched_at,
                  updated_at)
             ",
        );
        query.push_values(chunk, |mut row, airspace| {
            let geometry =
                serde_json::to_string(&airspace.geometry).unwrap_or_else(|_| "null".to_string());
            row.push_bind(SOURCE)
                .push_bind(&airspace.external_id)
                .push_bind(&airspace.name)
                .push_bind(&airspace.airspace_class)
                .push_bind(&airspace.airspace_type)
                .push_bind(&airspace.icao)
                .push_bind(&airspace.country)
                .push_bind(airspace.lower_limit_m)
                .push_bind(airspace.upper_limit_m)
                .push_bind(&airspace.lower_raw)
                .push_bind(&airspace.upper_raw)
                .push(
                    "ST_Multi(ST_CollectionExtract(ST_MakeValid(\
                     ST_SetSRID(ST_GeomFromGeoJSON(",
                )
                .push_bind_unseparated(geometry)
                .push_unseparated("), 4326)), 3))")
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(CONFIDENCE)
                .push_bind(&airspace.raw)
                .push_bind(run_start)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 name = EXCLUDED.name, airspace_class = EXCLUDED.airspace_class, \
                 airspace_type = EXCLUDED.airspace_type, icao = EXCLUDED.icao, \
                 country = EXCLUDED.country, lower_limit_m = EXCLUDED.lower_limit_m, \
                 upper_limit_m = EXCLUDED.upper_limit_m, \
                 lower_raw = EXCLUDED.lower_raw, upper_raw = EXCLUDED.upper_raw, \
                 geometry = EXCLUDED.geometry, license = EXCLUDED.license, \
                 attribution = EXCLUDED.attribution, confidence = EXCLUDED.confidence, \
                 raw = EXCLUDED.raw, fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now(), missing_since = NULL",
        );
        query.build().execute(&mut *tx).await?;
    }

    let mut soft_deleted = 0u64;
    soft_deleted += soft_delete(
        &mut tx,
        "external_airports",
        airports.len(),
        existing_airports,
        run_start,
    )
    .await?;
    soft_deleted += soft_delete(
        &mut tx,
        "external_airport_frequencies",
        unique_frequencies.len(),
        existing_frequencies,
        run_start,
    )
    .await?;
    soft_deleted += soft_delete(
        &mut tx,
        "external_runways",
        unique_runways.len(),
        existing_runways,
        run_start,
    )
    .await?;
    soft_deleted += soft_delete(
        &mut tx,
        "external_navaids",
        navaids.len(),
        existing_navaids,
        run_start,
    )
    .await?;
    soft_deleted += soft_delete(
        &mut tx,
        "external_airspaces",
        airspaces.len(),
        existing_airspaces,
        run_start,
    )
    .await?;
    tx.commit().await?;

    let seen = airports.len() + frequencies.len() + runways.len() + navaids.len() + airspaces.len();
    let changed = airports.len()
        + unique_frequencies.len()
        + unique_runways.len()
        + unique_navaids.len()
        + unique_airspaces.len();

    tracing::info!(seen, changed, soft_deleted, "OpenAIP snapshot upserted");

    Ok(RunStats {
        seen: seen as i64,
        changed: changed as i64,
        skipped: false,
    })
}

async fn count_existing(tx: &mut sqlx::Transaction<'_, Postgres>, table: &str) -> Result<i64> {
    let sql: &'static str = match table {
        "external_airports" => "SELECT count(*) FROM external_airports WHERE source = $1",
        "external_navaids" => "SELECT count(*) FROM external_navaids WHERE source = $1",
        "external_airspaces" => "SELECT count(*) FROM external_airspaces WHERE source = $1",
        "external_airport_frequencies" => {
            "SELECT count(*) FROM external_airport_frequencies WHERE source = $1"
        }
        "external_runways" => "SELECT count(*) FROM external_runways WHERE source = $1",
        other => bail!("unknown OpenAIP table {other}"),
    };
    let count: i64 = sqlx::query_scalar(sql)
        .bind(SOURCE)
        .fetch_one(&mut **tx)
        .await?;
    Ok(count)
}

async fn soft_delete(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    table: &str,
    new_count: usize,
    existing: i64,
    run_start: DateTime<Utc>,
) -> Result<u64> {
    let new_count = new_count as i64;
    if new_count * 2 < existing {
        tracing::warn!(
            table,
            new_count,
            existing,
            "skipping OpenAIP soft delete: snapshot is smaller than half the current rows"
        );
        return Ok(0);
    }
    let sql: &'static str = match table {
        "external_airports" => {
            "UPDATE external_airports SET missing_since = $2 \
             WHERE source = $1 AND fetched_at < $2 AND missing_since IS NULL"
        }
        "external_airport_frequencies" => {
            "UPDATE external_airport_frequencies SET missing_since = $2 \
             WHERE source = $1 AND fetched_at < $2 AND missing_since IS NULL"
        }
        "external_runways" => {
            "UPDATE external_runways SET missing_since = $2 \
             WHERE source = $1 AND fetched_at < $2 AND missing_since IS NULL"
        }
        "external_navaids" => {
            "UPDATE external_navaids SET missing_since = $2 \
             WHERE source = $1 AND fetched_at < $2 AND missing_since IS NULL"
        }
        "external_airspaces" => {
            "UPDATE external_airspaces SET missing_since = $2 \
             WHERE source = $1 AND fetched_at < $2 AND missing_since IS NULL"
        }
        other => bail!("unknown OpenAIP table {other}"),
    };
    let updated = sqlx::query(sql)
        .bind(SOURCE)
        .bind(run_start)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    Ok(updated)
}

/// Fetches the three OpenAIP exports once the licence gate allows a run.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source OPENAIP is disabled (licence status pending)");
    }
    if policy.license_status != "approved" {
        bail!(
            "source OPENAIP is not approved (licence status {})",
            policy.license_status
        );
    }

    let bulk_source_url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow!("OPENAIP has no bulk source URL"))?;
    let base = export_base(bulk_source_url)?;

    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("OPENAIP budget exhausted; skipping fetch");
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .user_agent(USER_AGENT_VALUE)
        .build()?;

    let mut fetched: Vec<FetchedFile> = Vec::new();
    let mut not_modified: Vec<String> = Vec::new();
    for name in DATASETS {
        let url = format!("{base}/{name}");
        let request_key = http_cache::redacted_key("openaip", &[name]);
        match fetch_file(pool, &client, name, &url, &request_key, now, &cap).await {
            Ok(FetchedFileOutcome::Fresh(file)) => fetched.push(file),
            Ok(FetchedFileOutcome::NotModified) => not_modified.push(request_key),
            Ok(FetchedFileOutcome::Backoff) => {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                bail!("OpenAIP export {name} is in cache backoff");
            }
            Err(error) => {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error);
            }
        }
    }
    if fetched.is_empty() {
        for request_key in &not_modified {
            if let Err(error) =
                fetch_runtime::record_not_modified(pool, SOURCE, request_key, now).await
            {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error.into());
            }
        }
        tracing::info!("OpenAIP import complete: all three exports not modified");
        return Ok(Some(RunStats::default()));
    }

    let processed = async {
        let airports_file = fetched.iter().find(|file| file.name == "pl_apt.geojson");
        let navaids_file = fetched.iter().find(|file| file.name == "pl_nav.geojson");
        let airspaces_file = fetched.iter().find(|file| file.name == "pl_asp.geojson");

        let airports = match airports_file {
            Some(file) => {
                let rows = parse_airports(&file.body)?;
                if rows.is_empty() {
                    bail!("OpenAIP airport snapshot has no rows");
                }
                rows
            }
            None => Vec::new(),
        };
        let navaids = navaids_file
            .map(|file| parse_navaids(&file.body))
            .transpose()?
            .unwrap_or_default();
        let airspaces = airspaces_file
            .map(|file| parse_airspaces(&file.body))
            .transpose()?
            .unwrap_or_default();

        let stats = upsert(pool, now, &airports, &navaids, &airspaces).await?;

        for file in &fetched {
            fetch_runtime::record_success(
                pool,
                SOURCE,
                &file.request_key,
                now,
                file.etag.as_deref(),
                file.last_modified.as_deref(),
                &file.sha256,
            )
            .await?;
        }
        for request_key in &not_modified {
            fetch_runtime::record_not_modified(pool, SOURCE, request_key, now).await?;
        }
        Ok::<_, anyhow::Error>(stats)
    }
    .await;

    if let Err(error) = &processed {
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        for file in &fetched {
            let message = format!(
                "OpenAIP import failed: {}",
                http_cache::without_url_message(error)
            );
            record_cache_error(
                pool,
                &file.request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
        }
        tracing::warn!(%error, "OpenAIP import failed");
    }

    processed.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navaid_frequency_units_are_exact() {
        assert_eq!(parse_navaid_frequency("112.700", 2), Some(112_700_000));
        assert_eq!(parse_navaid_frequency("436.000", 1), Some(436_000));
        assert_eq!(parse_navaid_frequency("0.000", 1), None);
        assert_eq!(parse_navaid_frequency("1.000", 3), None);
    }

    #[test]
    fn closed_open_aip_airports_use_the_ourairports_vocabulary() {
        assert_eq!(airport_type_label(8).as_deref(), Some("closed_airport"));
    }

    #[test]
    fn airspace_limit_units_convert_to_metres() {
        assert_eq!(
            limit_metres(Some(&json!({"value": 2000, "unit": 1}))),
            Some(609.6)
        );
        assert_eq!(
            limit_metres(Some(&json!({"value": 95, "unit": 6}))),
            Some(2895.6)
        );
        assert_eq!(
            limit_metres(Some(&json!({"value": 1000, "unit": 0}))),
            Some(1000.0)
        );
    }

    #[test]
    fn designator_pairs_are_reciprocal() {
        assert_eq!(designator_parts("04"), Some((4, None)));
        assert_eq!(designator_parts("22"), Some((22, None)));
        assert_eq!(designator_parts("36"), Some((36, None)));
        assert_eq!(reciprocal_designator("04").as_deref(), Some("22"));
        assert_eq!(reciprocal_designator("22").as_deref(), Some("04"));
        assert_eq!(reciprocal_designator("36").as_deref(), Some("18"));
        assert_eq!(reciprocal_designator("07L").as_deref(), Some("25R"));
        assert_eq!(reciprocal_designator("07R").as_deref(), Some("25L"));
        assert_eq!(reciprocal_designator("07C").as_deref(), Some("25C"));
    }
}
