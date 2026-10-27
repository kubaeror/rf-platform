//! Radiolink (point-to-point link) snapshot parser.
//!
//! A radiolink snapshot is a ZIP with one XLSX workbook. Every row describes
//! one direction of a licensed link; AB and BA rows for the same permit and
//! endpoint pair are the same station. Rows are grouped by the canonical link
//! group key and emitted as one station per link with one channel per distinct
//! frequency/bandwidth pair.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use core_models::coords::{Coordinate, parse_coordinate_dms};
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Polarization, SourceType, StationKind,
    StationStatus,
};
use core_models::geo::{haversine_km, initial_bearing_deg};
use core_models::keys::{canonical_link_endpoints, link_group_key};
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};

use crate::archive::RawArchive;
use crate::common::{Cell, XlsxTable, read_xlsx_table, read_xlsx_table_named};
use crate::dane::{DaneClient, Snapshot};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;

/// Worksheet that holds the radiolink permit register.
const SHEET_NAME: &str = "wykaz_pozwolen_na_strone_intern";

/// Normalized radiolink column headers required by the parser.
const REQUIRED_HEADERS: [&str; 18] = [
    "dl_geo_tx",
    "sz_geo_tx",
    "miejscowość tx",
    "dl_geo_rx",
    "sz_geo_rx",
    "miejscowość rx",
    "f [ghz]",
    "nr_kan",
    "szer_kan [mhz]",
    "polaryzacja",
    "eirp [dbm]",
    "h_ant_tx [m npt]",
    "h_ant_rx [m npt]",
    "operator",
    "nr_pozw/dec",
    "rodz_dec",
    "data_wydania",
    "data_ważn_pozw/dec",
];

/// Discovers the newest radiolink snapshot on dane.gov.pl (dataset `1066`).
pub async fn discover(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    DaneClient::new(ctx.http.clone())
        .discover(Source::Radiolink, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Filename prefix of the radiolink workbook inside the snapshot archive.
const WORKBOOK_PREFIX: &str = "linie_radiowe_stan_na_";

/// Parses the `linie_radiowe_stan_na_*.xlsx` workbook in a snapshot archive.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let mut groups: HashMap<String, LinkGroup> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut workbook_count = 0;

    for file in &archive.files {
        if !is_radiolink_workbook(&file.name) {
            continue;
        }
        workbook_count += 1;

        let table = read_table(&file.name, &file.bytes)?;
        validate_headers(&file.name, &table.headers)?;

        for (index, row) in table.rows.iter().enumerate() {
            if reached_limit(rows_read, ctx.limit) {
                break;
            }
            rows_read += 1;

            match parse_row(&file.name, &table.headers, row) {
                Ok(link_row) => {
                    let key = link_row.link_group_key.clone();
                    let first = link_row.canonical_first;
                    let second = link_row.canonical_second;
                    match groups.entry(key.clone()) {
                        std::collections::hash_map::Entry::Occupied(mut entry) => {
                            entry.get_mut().push(link_row);
                        }
                        std::collections::hash_map::Entry::Vacant(entry) => {
                            order.push(key);
                            entry.insert(LinkGroup::new(link_row, first, second));
                        }
                    }
                }
                Err(RowError::Coordinates(message)) => issues.push(ParseIssue {
                    file: file.name.clone(),
                    row: index + 1,
                    message,
                }),
                Err(RowError::Row(message)) if ctx.skip_invalid => issues.push(ParseIssue {
                    file: file.name.clone(),
                    row: index + 1,
                    message,
                }),
                Err(RowError::Row(message)) => {
                    return Err(IngestError::Parse(format!(
                        "{} row {}: {message}",
                        file.name,
                        index + 1
                    )));
                }
            }
        }

        if reached_limit(rows_read, ctx.limit) {
            break;
        }
    }

    if workbook_count == 0 {
        let entries = archive
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(IngestError::Parse(format!(
            "archive {} contains no radiolink workbook matching {WORKBOOK_PREFIX}*.xlsx; entries: [{entries}]",
            archive.snapshot.filename
        )));
    }

    let stations = order
        .into_iter()
        .filter_map(|key| groups.remove(&key))
        .map(|group| group.into_parsed_station(ctx))
        .collect();

    Ok(ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        issues,
    })
}

/// One source row of a radiolink workbook.
struct LinkRow {
    file: String,
    raw: serde_json::Value,
    tx: Coordinate,
    canonical_first: Coordinate,
    canonical_second: Coordinate,
    city_tx: Option<String>,
    city_rx: Option<String>,
    freq_tx_hz: i64,
    bandwidth_hz: Option<i32>,
    eirp_dbm: Option<f64>,
    antenna_tx: Option<f64>,
    antenna_rx: Option<f64>,
    polarization: Option<Polarization>,
    operator: Option<String>,
    permit: Option<String>,
    permit_status: Option<String>,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    link_group_key: String,
}

impl LinkRow {
    /// Returns the two city names ordered like the canonical endpoints.
    fn canonical_cities(&self) -> (Option<String>, Option<String>) {
        if same_endpoint(self.tx, self.canonical_first) {
            (self.city_tx.clone(), self.city_rx.clone())
        } else {
            (self.city_rx.clone(), self.city_tx.clone())
        }
    }

    /// Returns the antenna height at the canonical first endpoint.
    fn canonical_tx_height(&self) -> Option<f64> {
        if same_endpoint(self.tx, self.canonical_first) {
            self.antenna_tx
        } else {
            self.antenna_rx
        }
    }
}

/// Every row that belongs to one permit and endpoint pair.
struct LinkGroup {
    link_group_key: String,
    first: Coordinate,
    second: Coordinate,
    city_first: Option<String>,
    city_second: Option<String>,
    rows: Vec<LinkRow>,
}

impl LinkGroup {
    fn new(row: LinkRow, first: Coordinate, second: Coordinate) -> Self {
        let (city_first, city_second) = row.canonical_cities();
        Self {
            link_group_key: row.link_group_key.clone(),
            first,
            second,
            city_first,
            city_second,
            rows: vec![row],
        }
    }

    fn push(&mut self, row: LinkRow) {
        let (city_first, city_second) = row.canonical_cities();
        if self.city_first.is_none() {
            self.city_first = city_first;
        }
        if self.city_second.is_none() {
            self.city_second = city_second;
        }
        self.rows.push(row);
    }

    fn into_parsed_station(self, ctx: &ParseContext) -> ParsedStation {
        let canonical = self
            .rows
            .iter()
            .find(|row| same_endpoint(row.tx, self.first))
            .unwrap_or(&self.rows[0]);

        let status = match canonical.valid_to {
            Some(valid_to) if valid_to < ctx.snapshot.snapshot_date => StationStatus::Expired,
            _ => StationStatus::Active,
        };
        let link_length_km = haversine_km(self.first, self.second);
        let link_bearing_deg = initial_bearing_deg(self.first, self.second);

        let mut station = StationDraft::new(SourceType::Radiolink, StationKind::Link);
        station.source_record_id = canonical.permit.clone();
        station.permit_number = canonical.permit.clone();
        station.permit_status = canonical.permit_status.clone();
        station.operator_name = canonical.operator.clone();
        station.station_name =
            station_name(self.city_first.as_deref(), self.city_second.as_deref());
        station.network_type = Some("PUNKT-PUNKT".to_string());
        station.location = Some(self.first);
        station.location_name = self.city_first.clone();
        station.location_precision = LocationPrecision::Exact;
        station.coverage_radius_km = None;
        station.point_b_location = Some(self.second);
        station.link_group_key = Some(self.link_group_key.clone());
        station.link_length_km = Some(link_length_km);
        station.link_bearing_deg = Some(link_bearing_deg);
        station.callsign = None;
        station.status = status;
        station.valid_from = canonical.valid_from;
        station.valid_to = canonical.valid_to;
        station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
        station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
        station.last_confirmed_at = Some(ctx.now);
        station.data_quality = DataQuality::High;
        station.occurrence_count = 1;
        station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
        station.source_file = Some(canonical.file.clone());
        station.source_url = Some(ctx.snapshot.resource_url.clone());
        station.source_license = Some(ctx.snapshot.license.clone());
        station.retrieved_at = Some(ctx.now);
        station.channels = self.build_channels(
            canonical,
            link_bearing_deg,
            status,
            ctx.snapshot.snapshot_date,
        );

        let sources = self.rows.iter().map(|row| source_draft(row, ctx)).collect();

        ParsedStation { station, sources }
    }

    /// Builds one channel per distinct frequency/bandwidth pair.
    ///
    /// Every channel uses the canonical row's technical values, regardless of
    /// which row carries the frequency. The canonical row is the first row
    /// whose Tx endpoint is the canonical first endpoint, falling back to the
    /// group's first row.
    fn build_channels(
        &self,
        canonical: &LinkRow,
        link_bearing_deg: f64,
        status: StationStatus,
        snapshot_date: NaiveDate,
    ) -> Vec<ChannelDraft> {
        let mut channels = Vec::new();
        let mut seen = HashSet::new();

        for row in &self.rows {
            let key = (row.freq_tx_hz, row.bandwidth_hz);
            if !seen.insert(key) {
                continue;
            }

            let mut channel = ChannelDraft::new(row.freq_tx_hz);
            channel.freq_rx_hz = None;
            channel.bandwidth_hz = row.bandwidth_hz;
            channel.erp_dbw = None;
            channel.eirp_dbm = canonical.eirp_dbm;
            channel.antenna_height_agl = canonical.canonical_tx_height();
            channel.azimuth_deg = Some(link_bearing_deg);
            channel.polarization = canonical.polarization;
            channel.channel_role = ChannelRole::Link;
            channel.status = status;
            channel.valid_from = canonical.valid_from;
            channel.valid_to = canonical.valid_to;
            channel.last_seen_snapshot = Some(snapshot_date);
            channels.push(channel);
        }

        channels
    }
}

fn source_draft(row: &LinkRow, ctx: &ParseContext) -> SourceDraft {
    let mut source = SourceDraft::new(SourceType::Radiolink, row.raw.clone());
    source.source_record_id = row.permit.clone();
    source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    source.source_file = Some(row.file.clone());
    source.source_url = Some(ctx.snapshot.resource_url.clone());
    source.source_license = Some(ctx.snapshot.license.clone());
    source.retrieved_at = Some(ctx.now);
    source
}

fn parse_row(
    file: &str,
    headers: &[String],
    row: &HashMap<String, Cell>,
) -> std::result::Result<LinkRow, RowError> {
    let tx = coordinates(row, "dl_geo_tx", "sz_geo_tx", "Tx")?;
    let rx = coordinates(row, "dl_geo_rx", "sz_geo_rx", "Rx")?;

    let freq_ghz = number_value(row, "f [ghz]")
        .map_err(RowError::Row)?
        .ok_or_else(|| RowError::Row("missing f [ghz]".to_string()))?;
    let freq_tx_hz = ghz_to_hz(freq_ghz).map_err(RowError::Row)?;
    let bandwidth_hz = number_value(row, "szer_kan [mhz]")
        .map_err(RowError::Row)?
        .map(mhz_to_hz)
        .transpose()
        .map_err(RowError::Row)?;

    let polarization = match text(row, "polaryzacja") {
        Some(value) => Some(
            value
                .parse::<Polarization>()
                .map_err(|error| RowError::Row(format!("invalid polaryzacja: {error}")))?,
        ),
        None => None,
    };

    let permit = text(row, "nr_pozw/dec");
    let canonical = canonical_link_endpoints(tx, rx);
    let link_group_key = link_group_key(permit.as_deref(), tx, rx);

    Ok(LinkRow {
        file: file.to_string(),
        raw: raw_json(headers, row),
        tx,
        canonical_first: canonical.0,
        canonical_second: canonical.1,
        city_tx: text(row, "miejscowość tx"),
        city_rx: text(row, "miejscowość rx"),
        freq_tx_hz,
        bandwidth_hz,
        eirp_dbm: number_value(row, "eirp [dbm]").map_err(RowError::Row)?,
        antenna_tx: number_value(row, "h_ant_tx [m npt]").map_err(RowError::Row)?,
        antenna_rx: number_value(row, "h_ant_rx [m npt]").map_err(RowError::Row)?,
        polarization,
        operator: text(row, "operator"),
        permit,
        permit_status: text(row, "rodz_dec"),
        valid_from: date_value(row, "data_wydania").map_err(RowError::Row)?,
        valid_to: date_value(row, "data_ważn_pozw/dec").map_err(RowError::Row)?,
        link_group_key,
    })
}

/// A row-level parse failure.
enum RowError {
    /// Missing or unparseable coordinates: always non-fatal.
    Coordinates(String),
    /// Any other malformed row: fatal unless `skip_invalid` is set.
    Row(String),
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
                "file {file} is missing required radiolink header {required:?}"
            )));
        }
    }
    Ok(())
}

/// Resolves a Tx or Rx endpoint from its longitude/latitude DMS columns.
///
/// A link endpoint needs both coordinates; missing, `-`, or malformed values
/// are returned as a coordinate error so the caller can record an issue and
/// skip the row without aborting the snapshot.
fn coordinates(
    row: &HashMap<String, Cell>,
    longitude_header: &str,
    latitude_header: &str,
    side: &str,
) -> std::result::Result<Coordinate, RowError> {
    let longitude = text(row, longitude_header).filter(|value| value != "-");
    let latitude = text(row, latitude_header).filter(|value| value != "-");
    let (Some(longitude), Some(latitude)) = (longitude, latitude) else {
        return Err(RowError::Coordinates(format!(
            "missing {side} coordinates ({longitude_header}, {latitude_header})"
        )));
    };

    parse_coordinate_dms(&latitude, &longitude).map_err(|error| {
        RowError::Coordinates(format!(
            "invalid {side} coordinates ({longitude_header}={longitude:?}, {latitude_header}={latitude:?}): {error}"
        ))
    })
}

fn ghz_to_hz(ghz: f64) -> std::result::Result<i64, String> {
    let hz = (ghz * 1_000_000_000.0).round();
    if !hz.is_finite() || hz <= 0.0 || hz > i64::MAX as f64 {
        return Err(format!("invalid frequency in f [ghz]: {ghz}"));
    }
    Ok(hz as i64)
}

fn mhz_to_hz(mhz: f64) -> std::result::Result<i32, String> {
    let hz = (mhz * 1_000_000.0).round();
    if !hz.is_finite() || hz <= 0.0 || hz > f64::from(i32::MAX) {
        return Err(format!("invalid bandwidth in szer_kan [mhz]: {mhz}"));
    }
    Ok(hz as i32)
}

/// Compares two endpoints at the microdegree precision used by link keys.
fn same_endpoint(a: Coordinate, b: Coordinate) -> bool {
    (a.lat() * 1_000_000.0).round() as i64 == (b.lat() * 1_000_000.0).round() as i64
        && (a.lon() * 1_000_000.0).round() as i64 == (b.lon() * 1_000_000.0).round() as i64
}

fn station_name(first: Option<&str>, second: Option<&str>) -> Option<String> {
    match (first, second) {
        (Some(first), Some(second)) => Some(format!("{first} - {second}")),
        (Some(first), None) => Some(first.to_string()),
        (None, Some(second)) => Some(second.to_string()),
        (None, None) => None,
    }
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

/// Converts a source cell to its JSON representation.
///
/// Numeric cells become JSON numbers and date cells become ISO date strings;
/// text (including numeric-looking text) stays a string. Blank cells are
/// omitted.
fn cell_to_json(cell: &Cell) -> Option<serde_json::Value> {
    if cell.is_blank() {
        return None;
    }
    if let Some(number) = cell.as_number() {
        return Some(serde_json::Value::from(number));
    }
    let value = cell.as_string()?;
    if value.trim().is_empty() {
        return None;
    }
    Some(serde_json::Value::String(value))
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
    if let Some(value) = cell.as_string() {
        let value = value.trim();
        if value.is_empty() || value == "-" {
            return Ok(None);
        }
    }
    cell.as_date()
        .map(Some)
        .ok_or_else(|| format!("invalid date in {header:?}"))
}

/// Reports whether an archive entry is the radiolink workbook.
///
/// The basename must be `linie_radiowe_stan_na_*.xlsx`; matching is
/// case-insensitive so archive paths or alternate capitalisation still work.
fn is_radiolink_workbook(name: &str) -> bool {
    let basename = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = basename.to_ascii_lowercase();
    lower.starts_with(WORKBOOK_PREFIX) && lower.ends_with(".xlsx")
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
