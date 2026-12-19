//! Amateur radio licence snapshot parser.
//!
//! An amateur snapshot is a ZIP with up to four Windows-1250 CSV exports:
//! individuals, clubs, individual devices, and club devices. Every row is one
//! licensed station; device rows also carry paired input/output frequency
//! lists and an ITU emission designator.
//!
//! The source publishes applicant and end-user personal data in the club
//! exports. This parser deliberately ignores those columns: only the technical
//! allowlist in [`RAW_FIELDS`] is kept in the source payload, and no personal
//! value becomes a station or source field.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use core_models::coords::Coordinate;
use core_models::dates::parse_date;
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, SourceType,
    StationKind, StationStatus,
};
use core_models::frequency::{FrequencyUnit, parse_frequency_list_hz};
use core_models::itu::parse_emission_code;
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};
use core_models::units::watts_to_dbw;

use crate::archive::{RawArchive, RawFile};
use crate::common::CsvTable;
use crate::dane::{DiscoveryOutcome, Snapshot, client_from_context};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;

/// Individual licence headers required by the parser.
const INDIVIDUAL_HEADERS: [&str; 6] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "station_location",
];

/// Club licence headers required by the parser.
const CLUB_HEADERS: [&str; 8] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "station_city",
    "lat",
    "lng",
];

/// Individual device headers required by the parser.
const DEVICE_HEADERS: [&str; 10] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "name_type_station",
    "emission",
    "input_frequency",
    "output_frequency",
    "station_location",
];

/// Club device headers required by the parser.
const CLUB_DEVICE_HEADERS: [&str; 12] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "name_type_station",
    "emission",
    "input_frequency",
    "output_frequency",
    "station_city",
    "lat",
    "lng",
];

/// Fields allowed in individual licence source payloads.
const INDIVIDUAL_RAW_FIELDS: [&str; 6] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "station_location",
];

/// Fields allowed in club licence source payloads. `station_location` is
/// excluded because it may contain a personal address.
const CLUB_RAW_FIELDS: [&str; 8] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "station_city",
    "lat",
    "lng",
];

/// Fields allowed in individual device source payloads.
const INDIVIDUAL_DEVICE_RAW_FIELDS: [&str; 10] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "name_type_station",
    "emission",
    "input_frequency",
    "output_frequency",
    "station_location",
];

/// Fields allowed in club-device source payloads. Device technical fields are
/// retained, but `station_location` is excluded because it may be an address.
const CLUB_DEVICE_RAW_FIELDS: [&str; 12] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "name_type_station",
    "emission",
    "input_frequency",
    "output_frequency",
    "station_city",
    "lat",
    "lng",
];

/// Discovers the newest amateur snapshot on dane.gov.pl (dataset `1051`).
pub async fn discover(ctx: &IngestContext) -> Result<DiscoveryOutcome> {
    client_from_context(ctx)
        .discover_cached(Source::Amateur, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Unconditional discovery fallback after an unmapped 304.
pub async fn discover_fresh(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    client_from_context(ctx)
        .discover_fresh(Source::Amateur, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Parses every selected amateur CSV in a snapshot archive.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let files = select_files(archive);
    if files.is_empty() {
        let entries = archive
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(IngestError::Parse(format!(
            "archive {} contains no amateur CSV files; entries: [{entries}]",
            archive.snapshot.filename
        )));
    }

    let mut stations = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;

    'files: for (file, kind) in files {
        let table = read_amateur_csv(&file.name, &file.bytes)?;
        let headers: Vec<String> = table
            .headers
            .iter()
            .map(|raw| normalize_header(raw))
            .collect();
        validate_headers(&file.name, kind, &headers)?;
        let indexes = index_headers(&headers);

        for (index, row) in table.rows.iter().enumerate() {
            if reached_limit(rows_read, ctx.limit) {
                break 'files;
            }
            rows_read += 1;

            match parse_row(&file.name, index + 1, kind, &indexes, row, ctx) {
                Ok((parsed, issue)) => {
                    if let Some(issue) = issue {
                        issues.push(issue);
                    }
                    stations.push(parsed);
                }
                Err(message) if ctx.skip_invalid => {
                    rows_skipped += 1;
                    issues.push(ParseIssue::skipped(file.name.clone(), index + 1, message));
                }
                Err(message) => {
                    return Err(IngestError::Parse(format!(
                        "{} row {}: {message}",
                        file.name,
                        index + 1
                    )));
                }
            }
        }
    }

    Ok(ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        rows_skipped,
        issues,
    })
}

/// The four amateur CSV families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AmateurFileKind {
    Individuals,
    Clubs,
    IndividualDevices,
    ClubDevices,
}

impl AmateurFileKind {
    /// Reports whether this file contains device rows with channels.
    fn is_device(self) -> bool {
        matches!(self, Self::IndividualDevices | Self::ClubDevices)
    }

    /// Reports whether this file carries club station fields.
    fn is_club(self) -> bool {
        matches!(self, Self::Clubs | Self::ClubDevices)
    }

    /// Confidence assigned to stations from this file.
    fn data_quality(self) -> DataQuality {
        if self.is_club() {
            DataQuality::Medium
        } else {
            DataQuality::Low
        }
    }

    /// Headers this file must contain.
    fn required_headers(self) -> &'static [&'static str] {
        match self {
            Self::Individuals => &INDIVIDUAL_HEADERS,
            Self::Clubs => &CLUB_HEADERS,
            Self::IndividualDevices => &DEVICE_HEADERS,
            Self::ClubDevices => &CLUB_DEVICE_HEADERS,
        }
    }

    /// Fields allowed in this file kind's sanitized raw payload.
    fn raw_fields(self) -> &'static [&'static str] {
        match self {
            Self::Individuals => &INDIVIDUAL_RAW_FIELDS,
            Self::Clubs => &CLUB_RAW_FIELDS,
            Self::IndividualDevices => &INDIVIDUAL_DEVICE_RAW_FIELDS,
            Self::ClubDevices => &CLUB_DEVICE_RAW_FIELDS,
        }
    }
}

/// Selects the amateur CSV entries from the archive.
///
/// Device names are checked before their base name so `club_devices` is not
/// mistaken for `clubs` and `individual_devices` is not mistaken for
/// `individuals`. Unrelated entries are ignored.
fn select_files(archive: &RawArchive) -> Vec<(&RawFile, AmateurFileKind)> {
    archive
        .files
        .iter()
        .filter_map(|file| classify_file(&file.name).map(|kind| (file, kind)))
        .collect()
}

/// Classifies an archive entry by its basename.
fn classify_file(name: &str) -> Option<AmateurFileKind> {
    let basename = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = basename.to_ascii_lowercase();
    if !lower.ends_with(".csv") {
        return None;
    }
    let normalized: String = lower
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect();

    if normalized.contains("club_devices") {
        Some(AmateurFileKind::ClubDevices)
    } else if normalized.contains("individual_devices") {
        Some(AmateurFileKind::IndividualDevices)
    } else if normalized.contains("clubs") {
        Some(AmateurFileKind::Clubs)
    } else if normalized.contains("individuals") {
        Some(AmateurFileKind::Individuals)
    } else {
        None
    }
}

/// Reads one amateur CSV entry, decoding it as UTF-8 when valid and as
/// Windows-1250 otherwise.
///
/// The shared [`crate::common::read_csv_table`] uses generic encoding
/// detection, which misclassifies sparse Polish text (for example a city with
/// only `ś` or `Ń`) as Windows-1252. The amateur exports are always UTF-8 or
/// Windows-1250, so this source picks the encoding deterministically.
fn read_amateur_csv(file: &str, bytes: &[u8]) -> Result<CsvTable> {
    let text = decode_amateur_text(bytes);
    let delimiter = detect_delimiter(&text)
        .map_err(|message| IngestError::Parse(format!("{file}: {message}")))?;

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());

    let headers = reader
        .headers()
        .map_err(|error| IngestError::Parse(format!("{file}: invalid CSV header: {error}")))?
        .iter()
        .map(str::to_string)
        .collect();

    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record
            .map_err(|error| IngestError::Parse(format!("{file}: invalid CSV row: {error}")))?;
        rows.push(record.iter().map(str::to_string).collect());
    }

    Ok(CsvTable { headers, rows })
}

fn decode_amateur_text(bytes: &[u8]) -> String {
    if let Some((encoding, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, _) = encoding.decode(&bytes[bom_len..]);
        return text.into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (text, _, _) = encoding_rs::WINDOWS_1250.decode(bytes);
    text.into_owned()
}

fn detect_delimiter(text: &str) -> std::result::Result<u8, String> {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .ok_or_else(|| "CSV file is empty".to_string())?;

    let semicolons = line.matches(';').count();
    let commas = line.matches(',').count();

    if semicolons == 0 && commas == 0 {
        return Err("could not detect CSV delimiter; expected ';' or ','".to_string());
    }

    Ok(if semicolons >= commas { b';' } else { b',' })
}

/// Normalizes a CSV header: strips a BOM, collapses whitespace, lowercases.
fn normalize_header(raw: &str) -> String {
    raw.replace('\u{feff}', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Builds a normalized-header to column-index map.
fn index_headers(headers: &[String]) -> HashMap<String, usize> {
    let mut indexes = HashMap::new();
    for (index, header) in headers.iter().enumerate() {
        if !header.is_empty() {
            indexes.entry(header.clone()).or_insert(index);
        }
    }
    indexes
}

fn validate_headers(file: &str, kind: AmateurFileKind, headers: &[String]) -> Result<()> {
    let present: HashSet<&str> = headers.iter().map(String::as_str).collect();
    for required in kind.required_headers() {
        if !present.contains(required) {
            return Err(IngestError::Parse(format!(
                "file {file} is missing required amateur header {required:?}"
            )));
        }
    }
    Ok(())
}

/// Technical channel values shared by every channel of one device row.
struct ChannelTemplate {
    erp_watts: Option<f64>,
    erp_dbw: Option<f64>,
    emission_code: Option<String>,
    bandwidth_hz: Option<i32>,
    modulation: Modulation,
    is_digital: Option<bool>,
    modulation_source: ModulationSource,
    status: StationStatus,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    snapshot_date: NaiveDate,
}

/// Maps one amateur CSV row to a station draft.
fn parse_row(
    file: &str,
    row_number: usize,
    kind: AmateurFileKind,
    indexes: &HashMap<String, usize>,
    row: &[String],
    ctx: &ParseContext,
) -> std::result::Result<(ParsedStation, Option<ParseIssue>), String> {
    let number = text(row, indexes, "number");
    let valid_to = date_value(row, indexes, "valid_to")?;
    let valid_from = if indexes.contains_key("valid_from") {
        date_value(row, indexes, "valid_from")?
    } else {
        None
    };
    let call_sign = text(row, indexes, "call_sign");
    let category = text(row, indexes, "category");
    let transmitter_power = number_value(row, indexes, "transmitter_power")?;
    let status = status_for(valid_to, ctx.snapshot.snapshot_date);

    let (location, location_precision, coordinate_issue) =
        location_for(kind, row, indexes, file, row_number);

    let station_kind = if kind.is_device() && category.as_deref().is_some_and(|c| c.contains('5')) {
        StationKind::Repeater
    } else {
        StationKind::Site
    };
    let station_name = if kind.is_device() {
        text(row, indexes, "name_type_station").or_else(|| call_sign.clone())
    } else {
        call_sign.clone()
    };
    let location_name = if kind.is_club() {
        text(row, indexes, "station_city")
    } else {
        text(row, indexes, "station_location")
    };

    let mut station = StationDraft::new(SourceType::Amateur, station_kind);
    station.source_record_id = number.clone();
    station.permit_number = number.clone();
    station.operator_name = None;
    station.station_name = station_name;
    station.callsign = call_sign;
    station.location = location;
    station.location_name = location_name;
    station.location_precision = location_precision;
    station.status = status;
    station.valid_from = valid_from;
    station.valid_to = valid_to;
    station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_confirmed_at = Some(ctx.now);
    station.data_quality = kind.data_quality();
    station.occurrence_count = 1;
    station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    station.source_file = Some(file.to_string());
    station.source_url = Some(ctx.snapshot.resource_url.clone());
    station.source_license = Some(ctx.snapshot.license.clone());
    station.retrieved_at = Some(ctx.now);
    station.channels = if kind.is_device() {
        build_channels(
            row,
            indexes,
            ctx,
            transmitter_power,
            status,
            valid_from,
            valid_to,
        )?
    } else {
        Vec::new()
    };

    let mut source = SourceDraft::new(SourceType::Amateur, raw_json(row, indexes, kind));
    source.source_record_id = number;
    source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    source.source_file = Some(file.to_string());
    source.source_url = Some(ctx.snapshot.resource_url.clone());
    source.source_license = Some(ctx.snapshot.license.clone());
    source.retrieved_at = Some(ctx.now);

    Ok((
        ParsedStation {
            station,
            sources: vec![source],
        },
        coordinate_issue,
    ))
}

/// Builds the device channels from the input/output frequency lists.
fn build_channels(
    row: &[String],
    indexes: &HashMap<String, usize>,
    ctx: &ParseContext,
    transmitter_power: Option<f64>,
    status: StationStatus,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
) -> std::result::Result<Vec<ChannelDraft>, String> {
    let output = frequency_list(row, indexes, "output_frequency")?;
    let input = frequency_list(row, indexes, "input_frequency")?;
    let emission = emission_fields(row, indexes);

    let template = ChannelTemplate {
        erp_watts: transmitter_power,
        erp_dbw: transmitter_power
            .filter(|power| *power > 0.0)
            .map(watts_to_dbw),
        emission_code: emission.emission_code,
        bandwidth_hz: emission.bandwidth_hz,
        modulation: emission.modulation,
        is_digital: emission.is_digital,
        modulation_source: emission.modulation_source,
        status,
        valid_from,
        valid_to,
        snapshot_date: ctx.snapshot.snapshot_date,
    };

    let mut channels = Vec::new();
    if output.is_empty() {
        for frequency in input {
            channels.push(build_channel(&template, frequency, None, ChannelRole::Rx));
        }
    } else {
        for (index, frequency) in output.iter().enumerate() {
            channels.push(build_channel(
                &template,
                *frequency,
                input.get(index).copied(),
                ChannelRole::Tx,
            ));
        }
    }

    Ok(channels)
}

fn build_channel(
    template: &ChannelTemplate,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    role: ChannelRole,
) -> ChannelDraft {
    let mut channel = ChannelDraft::new(freq_tx_hz);
    channel.freq_rx_hz = freq_rx_hz;
    channel.bandwidth_hz = template.bandwidth_hz;
    channel.emission_code = template.emission_code.clone();
    channel.modulation = template.modulation;
    channel.is_digital = template.is_digital;
    channel.modulation_source = template.modulation_source;
    channel.erp_watts = template.erp_watts;
    channel.erp_dbw = template.erp_dbw;
    channel.channel_role = role;
    channel.status = template.status;
    channel.valid_from = template.valid_from;
    channel.valid_to = template.valid_to;
    channel.last_seen_snapshot = Some(template.snapshot_date);
    channel
}

/// Decoded emission values for one device row.
struct EmissionFields {
    emission_code: Option<String>,
    bandwidth_hz: Option<i32>,
    modulation: Modulation,
    is_digital: Option<bool>,
    modulation_source: ModulationSource,
}

/// Decodes the row's ITU emission designator, degrading to unknown on failure.
fn emission_fields(row: &[String], indexes: &HashMap<String, usize>) -> EmissionFields {
    let Some(raw) = text(row, indexes, "emission") else {
        return unknown_emission();
    };

    match parse_emission_code(&raw) {
        Ok(code) => EmissionFields {
            emission_code: Some(code.raw),
            bandwidth_hz: code.bandwidth_hz,
            modulation: code.modulation,
            is_digital: code.is_digital,
            modulation_source: ModulationSource::Itu,
        },
        Err(_) => unknown_emission(),
    }
}

fn unknown_emission() -> EmissionFields {
    EmissionFields {
        emission_code: None,
        bandwidth_hz: None,
        modulation: Modulation::Unknown,
        is_digital: None,
        modulation_source: ModulationSource::None,
    }
}

/// Resolves a station location from the club latitude/longitude columns.
///
/// Only club files carry coordinates. Missing coordinates degrade silently to
/// `None` + `UNKNOWN`; malformed coordinates are reported as a non-fatal issue
/// and the station is still retained.
fn location_for(
    kind: AmateurFileKind,
    row: &[String],
    indexes: &HashMap<String, usize>,
    file: &str,
    row_number: usize,
) -> (Option<Coordinate>, LocationPrecision, Option<ParseIssue>) {
    if !kind.is_club() {
        return (None, LocationPrecision::Unknown, None);
    }

    let (Some(lat), Some(lng)) = (text(row, indexes, "lat"), text(row, indexes, "lng")) else {
        return (None, LocationPrecision::Unknown, None);
    };

    let parsed = parse_decimal_degrees(&lat)
        .and_then(|lat| parse_decimal_degrees(&lng).map(|lng| (lat, lng)))
        .and_then(|(lat, lng)| Coordinate::new(lat, lng).map_err(|error| error.to_string()));

    match parsed {
        Ok(coordinate) => (Some(coordinate), LocationPrecision::Exact, None),
        Err(error) => (
            None,
            LocationPrecision::Unknown,
            Some(ParseIssue::warning(
                file,
                row_number,
                format!("invalid coordinates (lat={lat:?}, lng={lng:?}): {error}"),
            )),
        ),
    }
}

fn parse_decimal_degrees(value: &str) -> std::result::Result<f64, String> {
    value
        .trim()
        .replace(',', ".")
        .parse()
        .map_err(|_| format!("invalid decimal degrees: {value:?}"))
}

fn status_for(valid_to: Option<NaiveDate>, snapshot_date: NaiveDate) -> StationStatus {
    match valid_to {
        Some(valid_to) if valid_to < snapshot_date => StationStatus::Expired,
        _ => StationStatus::Active,
    }
}

/// Builds the source payload from the technical allowlist only.
fn raw_json(
    row: &[String],
    indexes: &HashMap<String, usize>,
    kind: AmateurFileKind,
) -> serde_json::Value {
    let mut values = serde_json::Map::new();
    for field in kind.raw_fields() {
        if let Some(value) = text(row, indexes, field) {
            values.insert(field.to_string(), serde_json::Value::String(value));
        }
    }
    serde_json::Value::Object(values)
}

/// Returns the trimmed value at a normalized header, treating blank and `-` as
/// absent.
fn text(row: &[String], indexes: &HashMap<String, usize>, header: &str) -> Option<String> {
    let index = *indexes.get(header)?;
    let value = row.get(index)?.trim();
    if value.is_empty() || value == "-" {
        None
    } else {
        Some(value.to_string())
    }
}

fn number_value(
    row: &[String],
    indexes: &HashMap<String, usize>,
    header: &str,
) -> std::result::Result<Option<f64>, String> {
    let Some(value) = text(row, indexes, header) else {
        return Ok(None);
    };
    parse_number(&value)
        .map(Some)
        .ok_or_else(|| format!("invalid number in {header:?}"))
}

fn date_value(
    row: &[String],
    indexes: &HashMap<String, usize>,
    header: &str,
) -> std::result::Result<Option<NaiveDate>, String> {
    let Some(value) = text(row, indexes, header) else {
        return Ok(None);
    };
    if let Ok(date) = parse_date(&value) {
        return Ok(Some(date));
    }
    if value.contains('-') {
        let normalized = value.replace('-', ".");
        if let Ok(date) = parse_date(&normalized) {
            return Ok(Some(date));
        }
    }
    Err(format!("invalid date in {header:?}"))
}

fn frequency_list(
    row: &[String],
    indexes: &HashMap<String, usize>,
    header: &str,
) -> std::result::Result<Vec<i64>, String> {
    let Some(value) = text(row, indexes, header) else {
        return Ok(Vec::new());
    };
    parse_frequency_list_hz(&value, FrequencyUnit::MHz)
        .map_err(|error| format!("invalid {header}: {error}"))
}

/// Parses a number that may use a comma decimal or space thousands separators.
fn parse_number(raw: &str) -> Option<f64> {
    let normalized: String = raw
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '\u{a0}')
        .map(|character| if character == ',' { '.' } else { character })
        .collect();
    normalized.parse().ok()
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
