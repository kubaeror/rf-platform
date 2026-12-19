//! PWP (public wireless permit register) snapshot parser.
//!
//! A PWP snapshot is a ZIP with one `Wykaz pozwolen PWP *.xlsx` workbook (or,
//! for a bare download, that workbook itself). Every row describes one
//! antenna/transmitter at a station; rows with the same permit, operator, and
//! packed coordinates are one station with one channel per row.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use core_models::coords::{Coordinate, parse_packed_coordinate, parse_packed_coordinate_lenient};
use core_models::dates::parse_date;
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, SourceType, StationKind, StationStatus,
};
use core_models::frequency::{FrequencyUnit, parse_frequency_hz};
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};
use core_models::units::dbm_to_watts;

use crate::archive::{RawArchive, RawFile};
use crate::common::{Cell, XlsxTable, cell_to_json, read_xlsx_table, read_xlsx_table_named};
use crate::dane::{DiscoveryOutcome, Snapshot, client_from_context};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;

/// Worksheet that holds the PWP permit register.
const SHEET_NAME: &str = "Arkusz1";

/// Normalized PWP column headers required by the parser.
const REQUIRED_HEADERS: [&str; 18] = [
    "nazwa operatora",
    "nr decyzji",
    "rodzaj decyzji",
    "data wydania",
    "data ważności",
    "dł geogr stacji",
    "szer geogr stacji",
    "h_ant [m npt]",
    "miejscowość",
    "ulica nr",
    "kod gus gminy",
    "f nad [ghz]",
    "f odb [ghz]",
    "moc_nad [dbm]",
    "promień [km]",
    "azymut sektora [°]",
    "elewacja anteny [°]",
    "szer. głównej wiązki anteny [°]",
];

/// Lowercase filename hint for the PWP workbook inside a ZIP archive.
const WORKBOOK_HINT: &str = "wykaz pozwolen pwp";

/// Discovers the newest PWP snapshot on dane.gov.pl (dataset `940`).
pub async fn discover(ctx: &IngestContext) -> Result<DiscoveryOutcome> {
    client_from_context(ctx)
        .discover_cached(Source::Pwp, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Unconditional discovery fallback after an unmapped 304.
pub async fn discover_fresh(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    client_from_context(ctx)
        .discover_fresh(Source::Pwp, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Parses the PWP workbook in a snapshot archive.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let workbook = select_workbook(archive)?;
    let table = read_table(workbook.name, workbook.bytes)?;
    validate_headers(workbook.name, &table.headers)?;

    let mut groups: HashMap<GroupKey, StationGroup> = HashMap::new();
    let mut order: Vec<GroupKey> = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;

    for (index, row) in table.rows.iter().enumerate() {
        if reached_limit(rows_read, ctx.limit) {
            break;
        }
        rows_read += 1;

        match parse_row(workbook.name, &table.headers, row) {
            Ok((parsed, warning)) => {
                if let Some(message) = warning {
                    issues.push(ParseIssue::warning(
                        workbook.name.to_string(),
                        index + 1,
                        message,
                    ));
                }
                let key = parsed.group_key();
                match groups.entry(key.clone()) {
                    std::collections::hash_map::Entry::Occupied(mut entry) => {
                        entry.get_mut().push(parsed);
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        order.push(key);
                        entry.insert(StationGroup::new(parsed));
                    }
                }
            }
            Err(message) if ctx.skip_invalid => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(
                    workbook.name.to_string(),
                    index + 1,
                    message,
                ));
            }
            Err(message) => {
                return Err(IngestError::Parse(format!(
                    "{} row {}: {message}",
                    workbook.name,
                    index + 1
                )));
            }
        }
    }

    let stations = order
        .into_iter()
        .filter_map(|key| groups.remove(&key))
        .map(|group| group.into_parsed_station(ctx))
        .collect();

    Ok(ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        rows_skipped,
        issues,
    })
}

/// Station identity: permit, operator, and packed latitude/longitude. The
/// packed strings are absent only when the source row has no coordinate text;
/// malformed text is kept so distinct sites stay separate. When both packed
/// strings are absent, the city and TERYT extend the key so coordinate-less
/// sites under one permit/operator do not merge.
type GroupKey = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// One source row of a PWP workbook.
struct PwpRow {
    file: String,
    raw: serde_json::Value,
    operator: Option<String>,
    permit: Option<String>,
    permit_status: Option<String>,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    city: Option<String>,
    teryt: Option<String>,
    location: Option<Coordinate>,
    packed_lat: Option<String>,
    packed_lon: Option<String>,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    eirp_dbm: Option<f64>,
    antenna_height_agl: Option<f64>,
    coverage_radius_km: Option<f64>,
    azimuth_deg: Option<f64>,
    elevation_deg: Option<f64>,
}

impl PwpRow {
    fn group_key(&self) -> GroupKey {
        let coordinate_less = self.packed_lat.is_none() && self.packed_lon.is_none();
        let (city, teryt) = if coordinate_less {
            (self.city.clone(), self.teryt.clone())
        } else {
            (None, None)
        };
        (
            self.permit.clone(),
            self.operator.clone(),
            self.packed_lat.clone(),
            self.packed_lon.clone(),
            city,
            teryt,
        )
    }

    fn channel(&self, ctx: &ParseContext) -> ChannelDraft {
        let mut channel = ChannelDraft::new(self.freq_tx_hz);
        channel.freq_rx_hz = self.freq_rx_hz;
        channel.eirp_dbm = self.eirp_dbm;
        channel.erp_watts = self.eirp_dbm.map(dbm_to_watts);
        channel.antenna_height_agl = self.antenna_height_agl;
        channel.azimuth_deg = self.azimuth_deg;
        channel.elevation_deg = self.elevation_deg;
        channel.channel_role = ChannelRole::Tx;
        channel.status = status_for(self.valid_to, ctx.snapshot.snapshot_date);
        channel.valid_from = self.valid_from;
        channel.valid_to = self.valid_to;
        channel.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
        channel
    }

    fn source_draft(&self, ctx: &ParseContext) -> SourceDraft {
        let mut source = SourceDraft::new(SourceType::Pwp, self.raw.clone());
        source.source_record_id = self.permit.clone();
        source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
        source.source_file = Some(self.file.clone());
        source.source_url = Some(ctx.snapshot.resource_url.clone());
        source.source_license = Some(ctx.snapshot.license.clone());
        source.retrieved_at = Some(ctx.now);
        source
    }
}

/// Every row that belongs to one station identity.
struct StationGroup {
    rows: Vec<PwpRow>,
}

impl StationGroup {
    fn new(row: PwpRow) -> Self {
        Self { rows: vec![row] }
    }

    fn push(&mut self, row: PwpRow) {
        self.rows.push(row);
    }

    fn into_parsed_station(self, ctx: &ParseContext) -> ParsedStation {
        let canonical = &self.rows[0];
        let coverage_radius_km = self
            .rows
            .iter()
            .filter_map(|row| row.coverage_radius_km)
            .reduce(|left, right| left.max(right));
        let status = status_for(canonical.valid_to, ctx.snapshot.snapshot_date);

        let mut station = StationDraft::new(SourceType::Pwp, StationKind::Fb);
        station.source_record_id = canonical.permit.clone();
        station.permit_number = canonical.permit.clone();
        station.permit_status = canonical.permit_status.clone();
        station.operator_name = canonical.operator.clone();
        station.station_name =
            station_name(canonical.operator.as_deref(), canonical.city.as_deref());
        station.network_type = Some("PWP".to_string());
        station.location = canonical.location;
        station.location_name = canonical.city.clone();
        station.location_precision = if canonical.location.is_some() {
            LocationPrecision::PackedDms
        } else {
            LocationPrecision::Unknown
        };
        station.teryt_code = canonical.teryt.clone();
        station.coverage_radius_km = coverage_radius_km;
        station.status = status;
        station.valid_from = canonical.valid_from;
        station.valid_to = canonical.valid_to;
        station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
        station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
        station.last_confirmed_at = Some(ctx.now);
        station.data_quality = DataQuality::Medium;
        station.occurrence_count = u32::try_from(self.rows.len()).unwrap_or(u32::MAX);
        station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
        station.source_file = Some(canonical.file.clone());
        station.source_url = Some(ctx.snapshot.resource_url.clone());
        station.source_license = Some(ctx.snapshot.license.clone());
        station.retrieved_at = Some(ctx.now);
        station.channels = self.rows.iter().map(|row| row.channel(ctx)).collect();

        let sources = self.rows.iter().map(|row| row.source_draft(ctx)).collect();

        ParsedStation { station, sources }
    }
}

/// A row-level parse failure: fatal unless `skip_invalid` is set.
type RowError = String;

fn parse_row(
    file: &str,
    headers: &[String],
    row: &HashMap<String, Cell>,
) -> std::result::Result<(PwpRow, Option<String>), RowError> {
    let packed_lon = text(row, "dł geogr stacji").filter(|value| value != "-");
    let packed_lat = text(row, "szer geogr stacji").filter(|value| value != "-");
    let (location, coordinate_warning) =
        packed_coordinates(packed_lat.as_deref(), packed_lon.as_deref());

    let freq_tx_hz =
        frequency_value(row, "f nad [ghz]")?.ok_or_else(|| "missing f nad [ghz]".to_string())?;
    let freq_rx_hz = frequency_value(row, "f odb [ghz]")?;
    let eirp_dbm = number_value(row, "moc_nad [dbm]")?;
    let antenna_height_agl = number_value(row, "h_ant [m npt]")?;
    let coverage_radius_km = number_value(row, "promień [km]")?;
    let azimuth_deg = number_value(row, "azymut sektora [°]")?;
    let elevation_deg = number_value(row, "elewacja anteny [°]")?;

    Ok((
        PwpRow {
            file: file.to_string(),
            raw: raw_json(headers, row),
            operator: text(row, "nazwa operatora"),
            permit: text(row, "nr decyzji"),
            permit_status: text(row, "rodzaj decyzji"),
            valid_from: date_value(row, "data wydania")?,
            valid_to: date_value(row, "data ważności")?,
            city: text(row, "miejscowość"),
            teryt: text(row, "kod gus gminy"),
            location,
            packed_lat,
            packed_lon,
            freq_tx_hz,
            freq_rx_hz,
            eirp_dbm,
            antenna_height_agl,
            coverage_radius_km,
            azimuth_deg,
            elevation_deg,
        },
        coordinate_warning,
    ))
}

/// Parses the optional packed coordinate pair.
///
/// The strict packed parser is tried first. If it fails, the lenient variant
/// accepts a five-digit value and normalizes minute/second carries; a
/// coordinate recovered that way is kept with a warning. Missing or wholly
/// invalid values set `None` and warn. Coordinates never drop the row.
fn packed_coordinates(
    packed_lat: Option<&str>,
    packed_lon: Option<&str>,
) -> (Option<Coordinate>, Option<String>) {
    let (Some(packed_lat), Some(packed_lon)) = (packed_lat, packed_lon) else {
        return (
            None,
            Some("missing packed coordinates (dł geogr stacji, szer geogr stacji)".to_string()),
        );
    };

    match parse_packed_coordinate(packed_lat, packed_lon) {
        Ok(coordinate) => (Some(coordinate), None),
        Err(strict_error) => match parse_packed_coordinate_lenient(packed_lat, packed_lon) {
            Ok((coordinate, _normalized)) => (
                Some(coordinate),
                Some(format!(
                    "packed coordinates (dł geogr stacji={packed_lon:?}, szer geogr stacji={packed_lat:?}) were normalized: {strict_error}"
                )),
            ),
            Err(lenient_error) => (
                None,
                Some(format!(
                    "invalid packed coordinates (dł geogr stacji={packed_lon:?}, szer geogr stacji={packed_lat:?}): {lenient_error}"
                )),
            ),
        },
    }
}

fn status_for(valid_to: Option<NaiveDate>, snapshot_date: NaiveDate) -> StationStatus {
    match valid_to {
        Some(valid_to) if valid_to < snapshot_date => StationStatus::Expired,
        _ => StationStatus::Active,
    }
}

fn station_name(operator: Option<&str>, city: Option<&str>) -> Option<String> {
    match (operator, city) {
        (Some(operator), Some(city)) => Some(format!("{operator} - {city}")),
        (Some(operator), None) => Some(operator.to_string()),
        (None, Some(city)) => Some(city.to_string()),
        (None, None) => None,
    }
}

/// The workbook bytes selected for parsing.
struct Workbook<'a> {
    name: &'a str,
    bytes: &'a [u8],
}

/// Selects the PWP workbook from the archive.
///
/// A single `.xlsx` entry is used as-is. When several XLSX entries are present,
/// the basename must contain `wykaz pozwolen pwp` (case-insensitive, treating
/// `_` as a space). A bare XLSX download is one ZIP-magic file named after the
/// snapshot, so it is accepted even when its name lacks the extension. If the
/// archive extractor split a bare XLSX into its package parts, the original
/// snapshot bytes are used instead.
fn select_workbook(archive: &RawArchive) -> Result<Workbook<'_>> {
    let entries = || {
        archive
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let xlsx: Vec<&RawFile> = archive
        .files
        .iter()
        .filter(|file| is_xlsx(&file.name))
        .collect();

    match xlsx.len() {
        1 => Ok(Workbook {
            name: &xlsx[0].name,
            bytes: &xlsx[0].bytes,
        }),
        0 => {
            if let Some(file) = bare_xlsx(archive) {
                return Ok(Workbook {
                    name: &file.name,
                    bytes: &file.bytes,
                });
            }
            if read_xlsx_table(&archive.bytes).is_ok() {
                return Ok(Workbook {
                    name: &archive.snapshot.filename,
                    bytes: &archive.bytes,
                });
            }
            Err(IngestError::Parse(format!(
                "archive {} contains no XLSX files; entries: [{}]",
                archive.snapshot.filename,
                entries()
            )))
        }
        _ => {
            if let Some(file) = xlsx
                .iter()
                .copied()
                .find(|file| is_pwp_workbook(&file.name))
            {
                return Ok(Workbook {
                    name: &file.name,
                    bytes: &file.bytes,
                });
            }
            Err(IngestError::Parse(format!(
                "archive {} contains multiple XLSX files and none match {WORKBOOK_HINT:?}; entries: [{}]",
                archive.snapshot.filename,
                entries()
            )))
        }
    }
}

/// Returns the sole file when it is a bare XLSX download named after the
/// snapshot.
fn bare_xlsx(archive: &RawArchive) -> Option<&RawFile> {
    if archive.files.len() != 1 {
        return None;
    }
    let file = &archive.files[0];
    if file.name != archive.snapshot.filename {
        return None;
    }
    let magic = file.bytes.get(..4)?;
    (magic == b"PK\x03\x04" || magic == b"PK\x05\x06" || magic == b"PK\x07\x08").then_some(file)
}

fn read_table(file: &str, bytes: &[u8]) -> Result<XlsxTable> {
    match read_xlsx_table_named(bytes, SHEET_NAME) {
        Ok(table) => Ok(table),
        Err(_) => {
            read_xlsx_table(bytes).map_err(|error| IngestError::Parse(format!("{file}: {error}")))
        }
    }
}

fn validate_headers(file: &str, headers: &[String]) -> Result<()> {
    let present: HashSet<&str> = headers.iter().map(String::as_str).collect();
    for required in REQUIRED_HEADERS {
        if !present.contains(required) {
            return Err(IngestError::Parse(format!(
                "file {file} is missing required PWP header {required:?}"
            )));
        }
    }
    Ok(())
}

fn raw_json(headers: &[String], row: &HashMap<String, Cell>) -> serde_json::Value {
    let mut values = serde_json::Map::new();
    for header in headers {
        if header.is_empty() {
            continue;
        }
        let Some(cell) = row.get(header) else {
            continue;
        };
        if let Some(value) = cell_to_json(cell) {
            values.insert(header.clone(), value);
        }
    }
    serde_json::Value::Object(values)
}

/// Converts a source cell to text without losing typed numeric or date cells.
fn cell_to_string(cell: &Cell) -> Option<String> {
    if cell.is_blank() {
        return None;
    }
    if let Some(number) = cell.as_number() {
        return Some(number.to_string());
    }
    cell.as_string()
}

fn text(row: &HashMap<String, Cell>, header: &str) -> Option<String> {
    let value = cell_to_string(row.get(header)?)?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn number_value(
    row: &HashMap<String, Cell>,
    header: &str,
) -> std::result::Result<Option<f64>, String> {
    let Some(cell) = row.get(header) else {
        return Ok(None);
    };
    if cell.is_blank() {
        return Ok(None);
    }
    if let Some(value) = cell.as_string() {
        let value = value.trim();
        if value.is_empty() || value == "-" {
            return Ok(None);
        }
    }
    cell.as_f64()
        .map(Some)
        .ok_or_else(|| format!("invalid number in {header:?}"))
}

/// Parses a PWP date, trying the shared parser first and then treating `-` as
/// the day-first separator (the real workbook publishes `DD-MM-YYYY` text).
fn date_value(
    row: &HashMap<String, Cell>,
    header: &str,
) -> std::result::Result<Option<NaiveDate>, String> {
    let Some(cell) = row.get(header) else {
        return Ok(None);
    };
    if cell.is_blank() {
        return Ok(None);
    }
    let Some(value) = cell_to_string(cell) else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() || value == "-" {
        return Ok(None);
    }

    if let Some(date) = cell.as_date() {
        return Ok(Some(date));
    }
    if let Ok(date) = parse_date(value) {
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

fn frequency_value(
    row: &HashMap<String, Cell>,
    header: &str,
) -> std::result::Result<Option<i64>, String> {
    let Some(value) = text(row, header).filter(|value| value != "-") else {
        return Ok(None);
    };
    parse_frequency_hz(&value, FrequencyUnit::GHz)
        .map(Some)
        .map_err(|error| format!("invalid {header}: {error}"))
}

fn is_xlsx(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".xlsx")
}

/// Reports whether an XLSX basename names the PWP workbook.
fn is_pwp_workbook(name: &str) -> bool {
    let basename = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let normalized = basename.to_ascii_lowercase().replace('_', " ");
    let normalized = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    normalized.contains(WORKBOOK_HINT)
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
