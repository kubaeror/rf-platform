//! OurAirports public-domain reference data (Phase C3).
//!
//! One run reserves the fetch budget once, then fetches the four Poland-relevant
//! CSVs with per-URL conditional headers. All four bodies are parsed before the
//! database is touched, so a failed or truncated file keeps the previous
//! snapshot. The upsert is one transaction.
//!
//! Units are normalized at the boundary: elevations and runway dimensions are
//! feet in the source and metres here, navaid frequencies are kHz in the source
//! and hertz here, and airport voice frequencies are MHz decimal strings in the
//! source and hertz here. OurAirports never writes the regulatory `stations`
//! table.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ETAG, LAST_MODIFIED, RETRY_AFTER, USER_AGENT};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "OURAIRPORTS";

/// Explicit per-run request cap (4).
pub const MAX_REQUESTS_PER_RUN: usize = 4;
const LICENSE: &str = "Public Domain";
const ATTRIBUTION: &str = "OurAirports";
const CONFIDENCE: &str = "HIGH";
const USER_AGENT_VALUE: &str = "rf-platform-ourairports/0.1";
const REQUEST_TIMEOUT_SECS: u64 = 120;
const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;
const BATCH_SIZE: usize = 500;

const AIRPORT_HEADER: [&str; 19] = [
    "id",
    "ident",
    "type",
    "name",
    "latitude_deg",
    "longitude_deg",
    "elevation_ft",
    "continent",
    "iso_country",
    "iso_region",
    "municipality",
    "scheduled_service",
    "icao_code",
    "iata_code",
    "gps_code",
    "local_code",
    "home_link",
    "wikipedia_link",
    "keywords",
];
const RUNWAY_HEADER: [&str; 20] = [
    "id",
    "airport_ref",
    "airport_ident",
    "length_ft",
    "width_ft",
    "surface",
    "lighted",
    "closed",
    "le_ident",
    "le_latitude_deg",
    "le_longitude_deg",
    "le_elevation_ft",
    "le_heading_degT",
    "le_displaced_threshold_ft",
    "he_ident",
    "he_latitude_deg",
    "he_longitude_deg",
    "he_elevation_ft",
    "he_heading_degT",
    "he_displaced_threshold_ft",
];
const NAVAID_HEADER: [&str; 20] = [
    "id",
    "filename",
    "ident",
    "name",
    "type",
    "frequency_khz",
    "latitude_deg",
    "longitude_deg",
    "elevation_ft",
    "iso_country",
    "dme_frequency_khz",
    "dme_channel",
    "dme_latitude_deg",
    "dme_longitude_deg",
    "dme_elevation_ft",
    "slaved_variation_deg",
    "magnetic_variation_deg",
    "usageType",
    "power",
    "associated_airport",
];
const FREQUENCY_HEADER: [&str; 6] = [
    "id",
    "airport_ref",
    "airport_ident",
    "type",
    "description",
    "frequency_mhz",
];

/// One airport row after Poland filtering and unit normalization.
#[derive(Debug, Clone, PartialEq)]
pub struct AirportRow {
    pub external_id: String,
    pub ident: Option<String>,
    pub icao: Option<String>,
    pub iata: Option<String>,
    pub name: String,
    pub airport_type: Option<String>,
    pub municipality: Option<String>,
    pub iso_region: Option<String>,
    pub country: Option<String>,
    pub elevation_m: Option<f64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub scheduled_service: Option<bool>,
    pub raw: Value,
}

/// One physical runway. OurAirports publishes the low (`le_*`) and high
/// (`he_*`) ends in a single row.
#[derive(Debug, Clone, PartialEq)]
pub struct RunwayRow {
    pub external_id: String,
    pub airport_external_id: String,
    pub airport_ident: Option<String>,
    pub length_m: Option<f64>,
    pub width_m: Option<f64>,
    pub surface: Option<String>,
    pub lighted: Option<bool>,
    pub closed: Option<bool>,
    pub le_ident: Option<String>,
    pub le_lat: Option<f64>,
    pub le_lon: Option<f64>,
    pub le_elevation_m: Option<f64>,
    pub le_heading: Option<f64>,
    pub he_ident: Option<String>,
    pub he_lat: Option<f64>,
    pub he_lon: Option<f64>,
    pub he_elevation_m: Option<f64>,
    pub he_heading: Option<f64>,
    pub raw: Value,
}

/// One navaid with a hertz frequency.
#[derive(Debug, Clone, PartialEq)]
pub struct NavaidRow {
    pub external_id: String,
    pub ident: Option<String>,
    pub name: Option<String>,
    pub navaid_type: Option<String>,
    pub frequency_hz: i64,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub elevation_m: Option<f64>,
    pub iso_country: Option<String>,
    pub associated_airport: Option<String>,
    pub usage_type: Option<String>,
    pub power: Option<String>,
    pub raw: Value,
}

/// One airport voice frequency with a hertz value.
#[derive(Debug, Clone, PartialEq)]
pub struct FrequencyRow {
    pub external_id: String,
    pub airport_external_id: String,
    pub airport_ident: Option<String>,
    pub frequency_type: Option<String>,
    pub description: Option<String>,
    pub frequency_hz: i64,
    pub raw: Value,
}

/// The four parsed Poland snapshots.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub airports: Vec<AirportRow>,
    pub runways: Vec<RunwayRow>,
    pub navaids: Vec<NavaidRow>,
    pub frequencies: Vec<FrequencyRow>,
}

struct Columns {
    indexes: HashMap<String, usize>,
}

impl Columns {
    fn new(header: &csv::StringRecord, required: &[&str]) -> Result<Self> {
        let mut indexes = HashMap::with_capacity(header.len());
        for (index, name) in header.iter().enumerate() {
            indexes.insert(name.trim().to_string(), index);
        }
        for name in required {
            if !indexes.contains_key(*name) {
                bail!("OurAirports CSV is missing column {name:?}");
            }
        }
        Ok(Self { indexes })
    }

    fn get(&self, name: &str) -> usize {
        self.indexes[name]
    }
}

fn reader(body: &str) -> Result<csv::Reader<&[u8]>> {
    Ok(csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(body.as_bytes()))
}

fn read_header(
    reader: &mut csv::Reader<&[u8]>,
    required: &[&str],
) -> Result<(csv::StringRecord, Columns)> {
    let header = reader.headers()?.clone();
    let columns = Columns::new(&header, required)?;
    Ok((header, columns))
}

fn value(record: &csv::StringRecord, index: usize) -> &str {
    record.get(index).unwrap_or_default().trim()
}

fn text(record: &csv::StringRecord, index: usize) -> Option<String> {
    let value = value(record, index);
    (!value.is_empty()).then(|| value.to_string())
}

fn parse_f64(record: &csv::StringRecord, index: usize) -> Option<f64> {
    let value = value(record, index);
    if value.is_empty() {
        return None;
    }
    value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

fn parse_bool_01(record: &csv::StringRecord, index: usize) -> Option<bool> {
    match value(record, index) {
        "1" | "true" | "yes" | "Y" => Some(true),
        "0" | "false" | "no" | "N" => Some(false),
        _ => None,
    }
}

fn parse_yes_no(record: &csv::StringRecord, index: usize) -> Option<bool> {
    parse_bool_01(record, index)
}

fn raw_record(header: &csv::StringRecord, record: &csv::StringRecord) -> Value {
    let mut raw = Map::with_capacity(header.len());
    for (index, name) in header.iter().enumerate() {
        raw.insert(
            name.to_string(),
            Value::String(record.get(index).unwrap_or_default().to_string()),
        );
    }
    Value::Object(raw)
}

fn feet_to_m(feet: f64) -> f64 {
    feet * 0.3048
}

fn valid_icao(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 4 && value.bytes().all(|byte| byte.is_ascii_uppercase()))
        .then(|| value.to_string())
}

/// The `ident` fallback is deliberately narrow: only `EP[A-Z]{2}` looks like a
/// Polish ICAO location indicator. Other `ident` values are local/generated
/// codes and must not be promoted to an airport identity.
fn guarded_ident(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 4
        && value.starts_with("EP")
        && value.bytes().all(|byte| byte.is_ascii_uppercase()))
    .then(|| value.to_string())
}

fn valid_iata(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase()))
        .then(|| value.to_string())
}

fn normalize_airport_type(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    Some(match value {
        "closed" | "closed_airport" => "closed_airport".to_string(),
        other => other.to_ascii_lowercase(),
    })
}

/// Parses an exact decimal MHz value into integer hertz without going through
/// a binary float. This preserves 8.33 kHz channels (`118.025` ->
/// `118025000`) and accepts both `.` and `,` decimal separators.
pub fn parse_mhz_to_hz(value: &str) -> Option<i64> {
    let value = value.trim().replace(',', ".");
    if value.is_empty() {
        return None;
    }

    let (whole, fraction) = value.split_once('.').unwrap_or((&value, ""));
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let whole = whole.parse::<i64>().ok()?;
    let mut fraction = fraction.to_string();
    if fraction.len() > 6 {
        let round_up = fraction.as_bytes().get(6).is_some_and(|byte| *byte >= b'5');
        fraction.truncate(6);
        let mut scaled = fraction.parse::<i64>().ok()?;
        if round_up {
            scaled += 1;
        }
        if scaled >= 1_000_000 {
            return (whole + 1).checked_mul(1_000_000);
        }
        return whole
            .checked_mul(1_000_000)
            .and_then(|hertz| hertz.checked_add(scaled));
    }

    while fraction.len() < 6 {
        fraction.push('0');
    }
    let fraction = fraction.parse::<i64>().ok()?;
    whole
        .checked_mul(1_000_000)
        .and_then(|hertz| hertz.checked_add(fraction))
}

fn khz_to_hz(khz: i64) -> Option<i64> {
    khz.checked_mul(1_000)
}

/// Parses the airports CSV and keeps only `iso_country = PL` rows.
pub fn parse_airports(body: &str) -> Result<Vec<AirportRow>> {
    let mut reader = reader(body)?;
    let (header, columns) = read_header(&mut reader, &AIRPORT_HEADER)?;

    let id = columns.get("id");
    let ident = columns.get("ident");
    let airport_type = columns.get("type");
    let name = columns.get("name");
    let latitude = columns.get("latitude_deg");
    let longitude = columns.get("longitude_deg");
    let elevation = columns.get("elevation_ft");
    let country = columns.get("iso_country");
    let region = columns.get("iso_region");
    let municipality = columns.get("municipality");
    let scheduled = columns.get("scheduled_service");
    let icao_code = columns.get("icao_code");
    let iata_code = columns.get("iata_code");

    let mut airports = Vec::new();
    for record in reader.records() {
        let record = record.context("OurAirports airports row is invalid")?;
        if value(&record, country) != "PL" {
            continue;
        }
        let Some(external_id) = text(&record, id) else {
            continue;
        };
        let Some(name) = text(&record, name) else {
            continue;
        };

        let ident_value = text(&record, ident);
        let icao = valid_icao(value(&record, icao_code))
            .or_else(|| ident_value.as_deref().and_then(guarded_ident));
        let elevation_m = parse_f64(&record, elevation).map(feet_to_m);

        airports.push(AirportRow {
            external_id,
            ident: ident_value,
            icao,
            iata: valid_iata(value(&record, iata_code)),
            name,
            airport_type: normalize_airport_type(value(&record, airport_type)),
            municipality: text(&record, municipality),
            iso_region: text(&record, region),
            country: text(&record, country),
            elevation_m,
            latitude: parse_f64(&record, latitude),
            longitude: parse_f64(&record, longitude),
            scheduled_service: parse_yes_no(&record, scheduled),
            raw: raw_record(&header, &record),
        });
    }
    Ok(airports)
}

/// Parses runways and keeps only rows whose `airport_ref` is a selected Polish
/// airport id. `airport_ref` is the stable integer id, not the text ident.
pub fn parse_runways(body: &str, pl_airports: &HashSet<String>) -> Result<Vec<RunwayRow>> {
    let mut reader = reader(body)?;
    let (header, columns) = read_header(&mut reader, &RUNWAY_HEADER)?;

    let id = columns.get("id");
    let airport_ref = columns.get("airport_ref");
    let airport_ident = columns.get("airport_ident");

    let mut runways = Vec::new();
    for record in reader.records() {
        let record = record.context("OurAirports runways row is invalid")?;
        let Some(external_id) = text(&record, id) else {
            continue;
        };
        let Some(airport_external_id) = text(&record, airport_ref) else {
            continue;
        };
        if !pl_airports.contains(&airport_external_id) {
            continue;
        }

        runways.push(RunwayRow {
            external_id,
            airport_external_id,
            airport_ident: text(&record, airport_ident),
            length_m: parse_f64(&record, columns.get("length_ft")).map(feet_to_m),
            width_m: parse_f64(&record, columns.get("width_ft")).map(feet_to_m),
            surface: text(&record, columns.get("surface")),
            lighted: parse_bool_01(&record, columns.get("lighted")),
            closed: parse_bool_01(&record, columns.get("closed")),
            le_ident: text(&record, columns.get("le_ident")),
            le_lat: parse_f64(&record, columns.get("le_latitude_deg")),
            le_lon: parse_f64(&record, columns.get("le_longitude_deg")),
            le_elevation_m: parse_f64(&record, columns.get("le_elevation_ft")).map(feet_to_m),
            le_heading: parse_f64(&record, columns.get("le_heading_degT")),
            he_ident: text(&record, columns.get("he_ident")),
            he_lat: parse_f64(&record, columns.get("he_latitude_deg")),
            he_lon: parse_f64(&record, columns.get("he_longitude_deg")),
            he_elevation_m: parse_f64(&record, columns.get("he_elevation_ft")).map(feet_to_m),
            he_heading: parse_f64(&record, columns.get("he_heading_degT")),
            raw: raw_record(&header, &record),
        });
    }
    Ok(runways)
}

/// Parses navaids and keeps only `iso_country = PL` rows. `frequency_khz` is
/// kHz for every navaid type, including VHF VOR/DME.
pub fn parse_navaids(body: &str) -> Result<Vec<NavaidRow>> {
    let mut reader = reader(body)?;
    let (header, columns) = read_header(&mut reader, &NAVAID_HEADER)?;

    let id = columns.get("id");
    let ident = columns.get("ident");
    let name = columns.get("name");
    let navaid_type = columns.get("type");
    let frequency = columns.get("frequency_khz");
    let latitude = columns.get("latitude_deg");
    let longitude = columns.get("longitude_deg");
    let elevation = columns.get("elevation_ft");
    let country = columns.get("iso_country");
    let usage_type = columns.get("usageType");
    let power = columns.get("power");
    let associated_airport = columns.get("associated_airport");

    let mut navaids = Vec::new();
    for record in reader.records() {
        let record = record.context("OurAirports navaids row is invalid")?;
        if value(&record, country) != "PL" {
            continue;
        }
        let Some(external_id) = text(&record, id) else {
            continue;
        };
        let Some(frequency_khz) = text(&record, frequency)
            .and_then(|value| value.parse::<i64>().ok())
            .and_then(khz_to_hz)
            .filter(|hertz| *hertz > 0)
        else {
            continue;
        };

        navaids.push(NavaidRow {
            external_id,
            ident: text(&record, ident),
            name: text(&record, name),
            navaid_type: text(&record, navaid_type),
            frequency_hz: frequency_khz,
            latitude: parse_f64(&record, latitude),
            longitude: parse_f64(&record, longitude),
            elevation_m: parse_f64(&record, elevation).map(feet_to_m),
            iso_country: text(&record, country),
            associated_airport: text(&record, associated_airport),
            usage_type: text(&record, usage_type),
            power: text(&record, power),
            raw: raw_record(&header, &record),
        });
    }
    Ok(navaids)
}

/// Parses voice frequencies and keeps only rows whose `airport_ref` is a
/// selected Polish airport id. `frequency_mhz` is an exact decimal string.
pub fn parse_frequencies(body: &str, pl_airports: &HashSet<String>) -> Result<Vec<FrequencyRow>> {
    let mut reader = reader(body)?;
    let (header, columns) = read_header(&mut reader, &FREQUENCY_HEADER)?;

    let id = columns.get("id");
    let airport_ref = columns.get("airport_ref");
    let airport_ident = columns.get("airport_ident");
    let frequency_type = columns.get("type");
    let description = columns.get("description");
    let frequency = columns.get("frequency_mhz");

    let mut frequencies = Vec::new();
    for record in reader.records() {
        let record = record.context("OurAirports airport-frequencies row is invalid")?;
        let Some(external_id) = text(&record, id) else {
            continue;
        };
        let Some(airport_external_id) = text(&record, airport_ref) else {
            continue;
        };
        if !pl_airports.contains(&airport_external_id) {
            continue;
        }
        let Some(frequency_hz) =
            parse_mhz_to_hz(value(&record, frequency)).filter(|hertz| *hertz > 0)
        else {
            continue;
        };

        frequencies.push(FrequencyRow {
            external_id,
            airport_external_id,
            airport_ident: text(&record, airport_ident),
            frequency_type: text(&record, frequency_type),
            description: text(&record, description),
            frequency_hz,
            raw: raw_record(&header, &record),
        });
    }
    Ok(frequencies)
}

/// Parses all four files. This is the all-or-nothing boundary used by the
/// worker: an empty Polish airport snapshot is never treated as complete.
pub fn parse_snapshot(
    airports: &str,
    runways: &str,
    navaids: &str,
    frequencies: &str,
) -> Result<Snapshot> {
    let airports = parse_airports(airports)?;
    if airports.is_empty() {
        bail!("OurAirports snapshot has no PL airports");
    }
    let ids: HashSet<String> = airports
        .iter()
        .map(|airport| airport.external_id.clone())
        .collect();
    let runways = parse_runways(runways, &ids)?;
    let navaids = parse_navaids(navaids)?;
    let frequencies = parse_frequencies(frequencies, &ids)?;

    Ok(Snapshot {
        airports,
        runways,
        navaids,
        frequencies,
    })
}

#[derive(Debug, Clone, Copy)]
struct Dataset {
    name: &'static str,
    filename: &'static str,
}

const DATASETS: [Dataset; 4] = [
    Dataset {
        name: "airports",
        filename: "airports.csv",
    },
    Dataset {
        name: "runways",
        filename: "runways.csv",
    },
    Dataset {
        name: "navaids",
        filename: "navaids.csv",
    },
    Dataset {
        name: "airport-frequencies",
        filename: "airport-frequencies.csv",
    },
];

enum FetchedFileOutcome {
    Fresh(FetchedFile),
    NotModified,
    Backoff,
}

struct FetchedFile {
    request_key: String,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256: String,
    body: String,
}

fn dataset_base(bulk_source_url: &str) -> Result<String> {
    let url = bulk_source_url.trim().trim_end_matches('/');
    if url.is_empty() {
        bail!("OURAIRPORTS has an empty bulk source URL");
    }
    match url.rsplit_once('/') {
        Some((base, last)) if last.ends_with(".csv") => Ok(base.to_string()),
        _ => Ok(url.to_string()),
    }
}

async fn fetch_file(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &str,
    request_key: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<FetchedFileOutcome> {
    if http_cache::cache_backoff_active(pool, SOURCE, request_key, now).await? {
        tracing::info!(
            request_key,
            "OurAirports file is in cache backoff; skipping"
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
            let message = format!("OurAirports request failed: {}", error.without_url());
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
            &format!("OurAirports HTTP {status}"),
            next,
        )
        .await?;
        bail!("OurAirports rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::record_error(
            pool,
            SOURCE,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("OurAirports HTTP {status}"),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await?;
        bail!("OurAirports fetch failed: HTTP {status}");
    }

    let processed: Result<Option<(String, String)>> = async {
        let bytes = read_body(response).await?;
        let sha256 = hex::encode(Sha256::digest(&bytes));
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            return Ok(None);
        }
        let body = String::from_utf8(bytes)
            .map_err(|error| anyhow!("OurAirports CSV is not UTF-8: {error}"))?;
        Ok(Some((sha256, body)))
    }
    .await;

    match processed {
        Ok(None) => Ok(FetchedFileOutcome::NotModified),
        Ok(Some((sha256, body))) => Ok(FetchedFileOutcome::Fresh(FetchedFile {
            request_key: request_key.to_string(),
            etag,
            last_modified,
            sha256,
            body,
        })),
        Err(error) => {
            let message = format!(
                "OurAirports response processing failed: {}",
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
        bail!("OurAirports response exceeds the 32 MiB limit");
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| anyhow!("OurAirports body read failed: {}", error.without_url()))?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        bail!("OurAirports response exceeds the 32 MiB limit");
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

async fn load_airport_ids(pool: &PgPool) -> Result<HashSet<String>> {
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT external_id FROM external_airports WHERE source = $1")
            .bind(SOURCE)
            .fetch_all(pool)
            .await?;
    Ok(ids.into_iter().collect())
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
    airports: Option<&[AirportRow]>,
    runways: Option<&[RunwayRow]>,
    navaids: Option<&[NavaidRow]>,
    frequencies: Option<&[FrequencyRow]>,
) -> Result<RunStats> {
    let airport_rows = airports.map(|rows| unique_by_id(rows, |row| &row.external_id));
    let runway_rows = runways.map(|rows| unique_by_id(rows, |row| &row.external_id));
    let navaid_rows = navaids.map(|rows| unique_by_id(rows, |row| &row.external_id));
    let frequency_rows = frequencies.map(|rows| unique_by_id(rows, |row| &row.external_id));

    let mut tx = pool.begin().await?;

    let existing_airports = count_existing(&mut tx, "external_airports").await?;
    let existing_runways = count_existing(&mut tx, "external_runways").await?;
    let existing_navaids = count_existing(&mut tx, "external_navaids").await?;
    let existing_frequencies = count_existing(&mut tx, "external_airport_frequencies").await?;

    if let Some(rows) = &airport_rows {
        for chunk in rows.chunks(BATCH_SIZE) {
            let mut query = QueryBuilder::<Postgres>::new(
                "INSERT INTO external_airports
                     (source, external_id, ident, icao, iata, name, airport_type,
                      municipality, iso_region, country, scheduled_service,
                      elevation_m, latitude,
                      longitude, location, license, attribution, confidence, raw,
                      fetched_at, updated_at)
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
                    .push_bind(&airport.municipality)
                    .push_bind(&airport.iso_region)
                    .push_bind(&airport.country)
                    .push_bind(airport.scheduled_service)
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
                     ident = EXCLUDED.ident, icao = EXCLUDED.icao, \
                     iata = EXCLUDED.iata, name = EXCLUDED.name, \
                     airport_type = EXCLUDED.airport_type, \
                     municipality = EXCLUDED.municipality, \
                     iso_region = EXCLUDED.iso_region, country = EXCLUDED.country, \
                     scheduled_service = EXCLUDED.scheduled_service, \
                     elevation_m = EXCLUDED.elevation_m, latitude = EXCLUDED.latitude, \
                     longitude = EXCLUDED.longitude, location = EXCLUDED.location, \
                     license = EXCLUDED.license, attribution = EXCLUDED.attribution, \
                     confidence = EXCLUDED.confidence, raw = EXCLUDED.raw, \
                     fetched_at = EXCLUDED.fetched_at, updated_at = now(), \
                     missing_since = NULL",
            );
            query.build().execute(&mut *tx).await?;
        }
    }

    if let Some(rows) = &runway_rows {
        for chunk in rows.chunks(BATCH_SIZE) {
            let mut query = QueryBuilder::<Postgres>::new(
                "INSERT INTO external_runways
                     (source, external_id, airport_external_id, airport_ident,
                      length_m, width_m, surface, lighted, closed, le_ident,
                      le_lat, le_lon, le_elevation_m, le_heading, he_ident,
                      he_lat, he_lon, he_elevation_m, he_heading, raw,
                      fetched_at, updated_at)
                 ",
            );
            query.push_values(chunk, |mut row, runway| {
                row.push_bind(SOURCE)
                    .push_bind(&runway.external_id)
                    .push_bind(&runway.airport_external_id)
                    .push_bind(&runway.airport_ident)
                    .push_bind(runway.length_m)
                    .push_bind(runway.width_m)
                    .push_bind(&runway.surface)
                    .push_bind(runway.lighted)
                    .push_bind(runway.closed)
                    .push_bind(&runway.le_ident)
                    .push_bind(runway.le_lat)
                    .push_bind(runway.le_lon)
                    .push_bind(runway.le_elevation_m)
                    .push_bind(runway.le_heading)
                    .push_bind(&runway.he_ident)
                    .push_bind(runway.he_lat)
                    .push_bind(runway.he_lon)
                    .push_bind(runway.he_elevation_m)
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
                     closed = EXCLUDED.closed, le_ident = EXCLUDED.le_ident, \
                     le_lat = EXCLUDED.le_lat, le_lon = EXCLUDED.le_lon, \
                     le_elevation_m = EXCLUDED.le_elevation_m, \
                     le_heading = EXCLUDED.le_heading, he_ident = EXCLUDED.he_ident, \
                     he_lat = EXCLUDED.he_lat, he_lon = EXCLUDED.he_lon, \
                     he_elevation_m = EXCLUDED.he_elevation_m, \
                     he_heading = EXCLUDED.he_heading, raw = EXCLUDED.raw, \
                     fetched_at = EXCLUDED.fetched_at, updated_at = now(), \
                     missing_since = NULL",
            );
            query.build().execute(&mut *tx).await?;
        }
    }

    if let Some(rows) = &navaid_rows {
        for chunk in rows.chunks(BATCH_SIZE) {
            let mut query = QueryBuilder::<Postgres>::new(
                "INSERT INTO external_navaids
                     (source, external_id, ident, name, navaid_type, frequency_hz,
                      latitude, longitude, location, elevation_m, iso_country,
                      associated_airport, usage_type, power, license, attribution,
                      confidence, raw, fetched_at, updated_at)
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
                    .push_bind(&navaid.iso_country)
                    .push_bind(&navaid.associated_airport)
                    .push_bind(&navaid.usage_type)
                    .push_bind(&navaid.power)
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
                     frequency_hz = EXCLUDED.frequency_hz, \
                     latitude = EXCLUDED.latitude, longitude = EXCLUDED.longitude, \
                     location = EXCLUDED.location, elevation_m = EXCLUDED.elevation_m, \
                     iso_country = EXCLUDED.iso_country, \
                     associated_airport = EXCLUDED.associated_airport, \
                     usage_type = EXCLUDED.usage_type, power = EXCLUDED.power, \
                     license = EXCLUDED.license, attribution = EXCLUDED.attribution, \
                     confidence = EXCLUDED.confidence, raw = EXCLUDED.raw, \
                     fetched_at = EXCLUDED.fetched_at, updated_at = now(), \
                     missing_since = NULL",
            );
            query.build().execute(&mut *tx).await?;
        }
    }

    if let Some(rows) = &frequency_rows {
        for chunk in rows.chunks(BATCH_SIZE) {
            let mut query = QueryBuilder::<Postgres>::new(
                "INSERT INTO external_airport_frequencies
                     (source, external_id, airport_external_id, airport_ident,
                      frequency_type, description, frequency_hz, raw, fetched_at,
                      updated_at)
                 ",
            );
            query.push_values(chunk, |mut row, frequency| {
                row.push_bind(SOURCE)
                    .push_bind(&frequency.external_id)
                    .push_bind(&frequency.airport_external_id)
                    .push_bind(&frequency.airport_ident)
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
    }

    let mut pruned = 0u64;
    if let Some(rows) = &airport_rows {
        if rows.len() as i64 * 2 < existing_airports {
            tracing::warn!(
                table = "external_airports",
                new_count = rows.len(),
                existing = existing_airports,
                "skipping OurAirports prune: snapshot is smaller than half the current rows"
            );
        } else {
            pruned += prune_table(&mut tx, "external_airports", run_start).await?;
        }
    }
    if let Some(rows) = &runway_rows {
        if rows.len() as i64 * 2 < existing_runways {
            tracing::warn!(
                table = "external_runways",
                new_count = rows.len(),
                existing = existing_runways,
                "skipping OurAirports prune: snapshot is smaller than half the current rows"
            );
        } else {
            pruned += prune_table(&mut tx, "external_runways", run_start).await?;
        }
    }
    if let Some(rows) = &navaid_rows {
        if rows.len() as i64 * 2 < existing_navaids {
            tracing::warn!(
                table = "external_navaids",
                new_count = rows.len(),
                existing = existing_navaids,
                "skipping OurAirports prune: snapshot is smaller than half the current rows"
            );
        } else {
            pruned += prune_table(&mut tx, "external_navaids", run_start).await?;
        }
    }
    if let Some(rows) = &frequency_rows {
        if rows.len() as i64 * 2 < existing_frequencies {
            tracing::warn!(
                table = "external_airport_frequencies",
                new_count = rows.len(),
                existing = existing_frequencies,
                "skipping OurAirports prune: snapshot is smaller than half the current rows"
            );
        } else {
            pruned += prune_table(&mut tx, "external_airport_frequencies", run_start).await?;
        }
    }
    tx.commit().await?;

    let seen = airports.map_or(0, |rows| rows.len())
        + runways.map_or(0, |rows| rows.len())
        + navaids.map_or(0, |rows| rows.len())
        + frequencies.map_or(0, |rows| rows.len());
    let changed = airport_rows.as_ref().map_or(0, |rows| rows.len())
        + runway_rows.as_ref().map_or(0, |rows| rows.len())
        + navaid_rows.as_ref().map_or(0, |rows| rows.len())
        + frequency_rows.as_ref().map_or(0, |rows| rows.len());

    tracing::info!(seen, changed, pruned, "OurAirports snapshot upserted");

    Ok(RunStats {
        seen: seen as i64,
        changed: changed as i64,
        skipped: false,
    })
}

async fn count_existing(tx: &mut sqlx::Transaction<'_, Postgres>, table: &str) -> Result<i64> {
    let sql: &'static str = match table {
        "external_airports" => "SELECT count(*) FROM external_airports WHERE source = $1",
        "external_runways" => "SELECT count(*) FROM external_runways WHERE source = $1",
        "external_navaids" => "SELECT count(*) FROM external_navaids WHERE source = $1",
        "external_airport_frequencies" => {
            "SELECT count(*) FROM external_airport_frequencies WHERE source = $1"
        }
        other => bail!("unknown OurAirports table {other}"),
    };
    let count: i64 = sqlx::query_scalar(sql)
        .bind(SOURCE)
        .fetch_one(&mut **tx)
        .await?;
    Ok(count)
}

async fn prune_table(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    table: &str,
    run_start: DateTime<Utc>,
) -> Result<u64> {
    let sql: &'static str = match table {
        "external_airports" => {
            "DELETE FROM external_airports WHERE source = $1 AND fetched_at < $2"
        }
        "external_runways" => "DELETE FROM external_runways WHERE source = $1 AND fetched_at < $2",
        "external_navaids" => "DELETE FROM external_navaids WHERE source = $1 AND fetched_at < $2",
        "external_airport_frequencies" => {
            "DELETE FROM external_airport_frequencies WHERE source = $1 AND fetched_at < $2"
        }
        other => bail!("unknown OurAirports table {other}"),
    };
    let deleted = sqlx::query(sql)
        .bind(SOURCE)
        .bind(run_start)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    Ok(deleted)
}

/// Fetches and imports one complete OurAirports snapshot.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let bulk_source_url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow!("OURAIRPORTS has no bulk source URL"))?;
    let base = dataset_base(bulk_source_url)?;

    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("OURAIRPORTS budget exhausted; skipping fetch");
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

    let mut fetched: Vec<(Dataset, FetchedFile)> = Vec::new();
    let mut not_modified: Vec<String> = Vec::new();
    for dataset in DATASETS {
        let url = format!("{base}/{}", dataset.filename);
        let request_key = http_cache::redacted_key("ourairports", &[dataset.filename]);
        match fetch_file(pool, &client, &url, &request_key, now, &cap).await {
            Ok(FetchedFileOutcome::Fresh(file)) => fetched.push((dataset, file)),
            Ok(FetchedFileOutcome::NotModified) => not_modified.push(request_key),
            Ok(FetchedFileOutcome::Backoff) => {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                bail!("OurAirports file {} is in cache backoff", dataset.filename);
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
        tracing::info!("OurAirports import complete: all four files not modified");
        return Ok(Some(RunStats::default()));
    }

    let processed = async {
        let airports_file = fetched
            .iter()
            .find(|(dataset, _)| dataset.name == "airports");
        let runways_file = fetched
            .iter()
            .find(|(dataset, _)| dataset.name == "runways");
        let navaids_file = fetched
            .iter()
            .find(|(dataset, _)| dataset.name == "navaids");
        let frequencies_file = fetched
            .iter()
            .find(|(dataset, _)| dataset.name == "airport-frequencies");

        let airports = match airports_file {
            Some((_, file)) => {
                let rows = parse_airports(&file.body)?;
                if rows.is_empty() {
                    bail!("OurAirports snapshot has no PL airports");
                }
                Some(rows)
            }
            None => None,
        };

        let english_airport_ids = match &airports {
            Some(rows) => rows
                .iter()
                .map(|airport| airport.external_id.clone())
                .collect::<HashSet<_>>(),
            None => load_airport_ids(pool).await?,
        };

        let runways = match runways_file {
            Some((_, file)) => Some(parse_runways(&file.body, &english_airport_ids)?),
            None => None,
        };
        let navaids = match navaids_file {
            Some((_, file)) => Some(parse_navaids(&file.body)?),
            None => None,
        };
        let frequencies = match frequencies_file {
            Some((_, file)) => Some(parse_frequencies(&file.body, &english_airport_ids)?),
            None => None,
        };

        let stats = upsert(
            pool,
            now,
            airports.as_deref(),
            runways.as_deref(),
            navaids.as_deref(),
            frequencies.as_deref(),
        )
        .await?;

        for (_, file) in &fetched {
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
        for (_, file) in &fetched {
            let message = format!(
                "OurAirports import failed: {}",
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
        tracing::warn!(%error, "OurAirports import failed");
    }

    processed.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mhz_to_hz_is_exact_for_833_channels() {
        assert_eq!(parse_mhz_to_hz("118.3"), Some(118_300_000));
        assert_eq!(parse_mhz_to_hz("118.025"), Some(118_025_000));
        assert_eq!(parse_mhz_to_hz("126.555"), Some(126_555_000));
        assert_eq!(parse_mhz_to_hz("118,025"), Some(118_025_000));
        assert_eq!(parse_mhz_to_hz(""), None);
        assert_eq!(parse_mhz_to_hz("not-a-frequency"), None);
    }

    #[test]
    fn the_icao_fallback_is_guarded() {
        assert_eq!(guarded_ident("EPBA"), Some("EPBA".to_string()));
        assert_eq!(guarded_ident("epba"), None);
        assert_eq!(guarded_ident("EPBAA"), None);
        assert_eq!(guarded_ident("LCLK"), None);
    }

    #[test]
    fn dataset_base_accepts_the_seeded_csv_url_or_a_directory() {
        assert_eq!(
            dataset_base("https://example.test/data/airports.csv").unwrap(),
            "https://example.test/data"
        );
        assert_eq!(
            dataset_base("https://example.test/data").unwrap(),
            "https://example.test/data"
        );
    }
}
