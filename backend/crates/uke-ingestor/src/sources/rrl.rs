//! RRL (radio licence register) snapshot parser.
//!
//! An RRL snapshot is a ZIP with one XLSX workbook per administrative region.
//! Every workbook has the same 24 columns; rows are one licensed station each
//! and carry paired transmit/receive frequency and bandwidth lists.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use core_models::coords::{Coordinate, parse_latitude_dms, parse_longitude_dms};
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Polarization, SourceType, StationKind,
    StationStatus,
};
use core_models::frequency::{FrequencyUnit, parse_frequency_list_hz};
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};
use core_models::numbers::parse_decimal_list;
use core_models::units::dbw_to_watts;

use crate::archive::RawArchive;
use crate::common::{Cell, read_xlsx_table};
use crate::dane::{DaneClient, Snapshot};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;

/// Normalized RRL column headers, in workbook order.
const REQUIRED_HEADERS: [&str; 24] = [
    "nr referencyjny",
    "ważna do",
    "nazwa stacji",
    "rodz stacji",
    "rodz sieci",
    "dł geo",
    "szer geo",
    "r obsł",
    "lokalizacja stacji",
    "erp",
    "azymut",
    "elewacja",
    "polar",
    "zysk ant",
    "h anteny",
    "h terenu",
    "ch-ka poz",
    "ch-ka pion",
    "częstotliwości nadawcze",
    "częstotliwości odbiorcze",
    "szer kanałów nad",
    "szer kanałów odb",
    "operator",
    "adres operatora",
];

/// Discovers the newest RRL snapshot on dane.gov.pl (dataset `1070`).
pub async fn discover(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    DaneClient::new(ctx.http.clone())
        .discover(Source::Rrl, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Parses every XLSX workbook in an RRL snapshot archive.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let mut stations = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut workbook_count = 0;

    for file in &archive.files {
        if !is_xlsx(&file.name) {
            continue;
        }
        workbook_count += 1;

        let table = read_xlsx_table(&file.bytes)
            .map_err(|error| IngestError::Parse(format!("{}: {error}", file.name)))?;
        validate_headers(&file.name, &table.headers)?;

        for (index, row) in table.rows.iter().enumerate() {
            if reached_limit(rows_read, ctx.limit) {
                break;
            }
            rows_read += 1;

            match parse_row(&file.name, index + 1, &table.headers, row, ctx, &mut issues) {
                Ok(parsed) => stations.push(parsed),
                Err(message) if ctx.skip_invalid => issues.push(ParseIssue {
                    file: file.name.clone(),
                    row: index + 1,
                    message,
                }),
                Err(message) => {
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
        return Err(IngestError::Parse(format!(
            "archive {} contains no XLSX files",
            archive.snapshot.filename
        )));
    }

    Ok(ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        issues,
    })
}

fn parse_row(
    file: &str,
    row_number: usize,
    headers: &[String],
    row: &HashMap<String, Cell>,
    ctx: &ParseContext,
    issues: &mut Vec<ParseIssue>,
) -> std::result::Result<ParsedStation, String> {
    let permit = text(row, "nr referencyjny");
    let valid_to = date_value(row, "ważna do")?;
    let status = match valid_to {
        Some(valid_to) if valid_to < ctx.snapshot.snapshot_date => StationStatus::Expired,
        _ => StationStatus::Active,
    };

    let station_kind = text(row, "rodz stacji")
        .ok_or_else(|| "missing rodz stacji".to_string())?
        .parse::<StationKind>()
        .map_err(|error| format!("invalid rodz stacji: {error}"))?;

    let (location, location_precision) = location(row, file, row_number, issues);
    // The published workbook also uses three values outside the enum (`U`,
    // `SR`, and `CR`). Those are treated as absent, matching a blank cell; any
    // other unknown value stays an error. The raw cell is preserved in
    // station_sources.raw either way.
    let polarization = match text(row, "polar") {
        Some(value) => polarization_value(&value)?,
        None => None,
    };

    let erp_dbw = number_value(row, "erp")?;
    let erp_watts = erp_dbw.map(dbw_to_watts);
    let azimuth = number_value(row, "azymut")?;
    let elevation = number_value(row, "elewacja")?;
    let antenna_gain = number_value(row, "zysk ant")?;
    let antenna_height = number_value(row, "h anteny")?;

    let channels = build_channels(
        row,
        ctx,
        file,
        row_number,
        issues,
        ChannelFields {
            erp_dbw,
            erp_watts,
            azimuth,
            elevation,
            antenna_gain,
            antenna_height,
            polarization,
            status,
            valid_to,
        },
    )?;

    let mut station = StationDraft::new(SourceType::Rrl, station_kind);
    station.source_record_id = permit.clone();
    station.permit_number = permit.clone();
    station.station_name = text(row, "nazwa stacji");
    station.network_type = text(row, "rodz sieci");
    station.location = location;
    station.location_name = text(row, "lokalizacja stacji");
    station.location_precision = location_precision;
    station.coverage_radius_km = number_value(row, "r obsł")?;
    station.operator_name = text(row, "operator");
    station.status = status;
    station.valid_to = valid_to;
    station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_confirmed_at = Some(ctx.now);
    station.data_quality = DataQuality::High;
    station.occurrence_count = 1;
    station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    station.source_file = Some(file.to_string());
    station.source_url = Some(ctx.snapshot.resource_url.clone());
    station.source_license = Some(ctx.snapshot.license.clone());
    station.retrieved_at = Some(ctx.now);
    station.channels = channels;

    let mut source = SourceDraft::new(SourceType::Rrl, raw_json(headers, row));
    source.source_record_id = permit;
    source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    source.source_file = Some(file.to_string());
    source.source_url = Some(ctx.snapshot.resource_url.clone());
    source.source_license = Some(ctx.snapshot.license.clone());
    source.retrieved_at = Some(ctx.now);

    Ok(ParsedStation {
        station,
        sources: vec![source],
    })
}

/// Technical channel values shared by every channel in one source row.
struct ChannelFields {
    erp_dbw: Option<f64>,
    erp_watts: Option<f64>,
    azimuth: Option<f64>,
    elevation: Option<f64>,
    antenna_gain: Option<f64>,
    antenna_height: Option<f64>,
    polarization: Option<Polarization>,
    status: StationStatus,
    valid_to: Option<NaiveDate>,
}

fn build_channels(
    row: &HashMap<String, Cell>,
    ctx: &ParseContext,
    file: &str,
    row_number: usize,
    issues: &mut Vec<ParseIssue>,
    fields: ChannelFields,
) -> std::result::Result<Vec<ChannelDraft>, String> {
    let tx = frequency_list(row, "częstotliwości nadawcze")?;
    let rx = frequency_list(row, "częstotliwości odbiorcze")?;
    let bandwidth_tx = bandwidth_list(row, "szer kanałów nad")?;
    let bandwidth_rx = bandwidth_list(row, "szer kanałów odb")?;

    let channel_count = tx
        .len()
        .max(rx.len())
        .max(bandwidth_tx.len())
        .max(bandwidth_rx.len());
    let mut channels = Vec::with_capacity(channel_count);

    for index in 0..channel_count {
        let (freq_tx_hz, freq_rx_hz, role) = match (tx.get(index), rx.get(index)) {
            (Some(tx), rx) => (*tx, rx.copied(), ChannelRole::Tx),
            (None, Some(rx)) => (*rx, None, ChannelRole::Rx),
            (None, None) => {
                issues.push(ParseIssue {
                    file: file.to_string(),
                    row: row_number,
                    message: format!("channel {} has no frequency", index + 1),
                });
                continue;
            }
        };

        let mut channel = ChannelDraft::new(freq_tx_hz);
        channel.freq_rx_hz = freq_rx_hz;
        channel.bandwidth_hz = bandwidth_tx
            .get(index)
            .copied()
            .or_else(|| bandwidth_rx.get(index).copied());
        channel.erp_dbw = fields.erp_dbw;
        channel.erp_watts = fields.erp_watts;
        channel.azimuth_deg = fields.azimuth;
        channel.elevation_deg = fields.elevation;
        channel.antenna_gain_db = fields.antenna_gain;
        channel.antenna_height_agl = fields.antenna_height;
        channel.polarization = fields.polarization;
        channel.channel_role = role;
        channel.status = fields.status;
        channel.valid_to = fields.valid_to;
        channel.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
        channels.push(channel);
    }

    Ok(channels)
}

fn validate_headers(file: &str, headers: &[String]) -> Result<()> {
    let present: HashSet<&str> = headers.iter().map(String::as_str).collect();
    for required in REQUIRED_HEADERS {
        if !present.contains(required) {
            return Err(IngestError::Parse(format!(
                "file {file} is missing required RRL header {required:?}"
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

/// Parses an RRL polarization cell.
///
/// The published workbook uses `U`, `SR`, and `CR` for values the domain enum
/// does not represent. Those three become `None`; every other unrecognized
/// value is still a row error.
fn polarization_value(value: &str) -> std::result::Result<Option<Polarization>, String> {
    match value.trim().to_ascii_uppercase().as_str() {
        "U" | "SR" | "CR" => Ok(None),
        _ => value
            .parse::<Polarization>()
            .map(Some)
            .map_err(|error| format!("invalid polar: {error}")),
    }
}

/// Drops standalone `-` tokens from an RRL list without splitting decimals.
///
/// The published RRL workbook uses `-` for an absent frequency or bandwidth
/// list, sometimes next to real values (`-, 448.70000`). Only whole cells that
/// are `-`, and tokens separated by `;`, `|`, a newline, or a comma followed by
/// whitespace, are removed. A bare comma stays a decimal mark, so
/// `145,500, 145,600` remains two comma-decimal values and `1,234.5` remains
/// ambiguous for the shared parser to reject as before.
fn drop_absent_list_tokens(input: &str) -> String {
    if input.trim() == "-" {
        return String::new();
    }

    let mut tokens = Vec::new();
    let mut start = 0;
    let mut index = 0;
    let bytes = input.as_bytes();

    while index < bytes.len() {
        let byte = bytes[index];
        let explicit = matches!(byte, b';' | b'|' | b'\n' | b'\r');
        let comma_space = byte == b',' && bytes.get(index + 1).is_some_and(u8::is_ascii_whitespace);

        if explicit || comma_space {
            tokens.push(&input[start..index]);
            index += 1;
            if comma_space {
                while index < bytes.len() && bytes[index].is_ascii_whitespace() {
                    index += 1;
                }
            }
            start = index;
        } else {
            index += 1;
        }
    }
    tokens.push(&input[start..]);

    tokens
        .into_iter()
        .map(str::trim)
        .filter(|token| !token.is_empty() && *token != "-")
        .collect::<Vec<_>>()
        .join(", ")
}

fn frequency_list(
    row: &HashMap<String, Cell>,
    header: &str,
) -> std::result::Result<Vec<i64>, String> {
    let Some(value) = text(row, header) else {
        return Ok(Vec::new());
    };
    let value = drop_absent_list_tokens(&value);
    if value.is_empty() {
        return Ok(Vec::new());
    }
    parse_frequency_list_hz(&value, FrequencyUnit::MHz)
        .map_err(|error| format!("invalid {header}: {error}"))
}

fn bandwidth_list(
    row: &HashMap<String, Cell>,
    header: &str,
) -> std::result::Result<Vec<i32>, String> {
    let Some(value) = text(row, header) else {
        return Ok(Vec::new());
    };
    let value = drop_absent_list_tokens(&value);
    if value.is_empty() {
        return Ok(Vec::new());
    }
    let values =
        parse_decimal_list(&value).map_err(|error| format!("invalid {header}: {error}"))?;

    values
        .into_iter()
        .map(|khz| {
            let hz = (khz * 1000.0).round();
            if !hz.is_finite() || hz <= 0.0 || hz > f64::from(i32::MAX) {
                return Err(format!("invalid bandwidth in {header}: {khz} kHz"));
            }
            Ok(hz as i32)
        })
        .collect()
}

/// Resolves a station location from the source DMS columns.
///
/// A location needs both coordinates. Missing/blank/`-` coordinates and
/// unparseable or out-of-range values all degrade to `None` + `UNKNOWN`; a
/// malformed value is reported as a non-fatal issue instead of aborting the
/// row.
fn location(
    row: &HashMap<String, Cell>,
    file: &str,
    row_number: usize,
    issues: &mut Vec<ParseIssue>,
) -> (Option<Coordinate>, LocationPrecision) {
    let longitude = coordinate_text(row, "dł geo");
    let latitude = coordinate_text(row, "szer geo");
    let (Some(longitude), Some(latitude)) = (longitude, latitude) else {
        return (None, LocationPrecision::Unknown);
    };

    let parsed = parse_longitude_dms(&longitude)
        .and_then(|longitude| parse_latitude_dms(&latitude).map(|latitude| (latitude, longitude)))
        .and_then(|(latitude, longitude)| Coordinate::new(latitude, longitude));

    match parsed {
        Ok(coordinate) => (Some(coordinate), LocationPrecision::Exact),
        Err(error) => {
            issues.push(ParseIssue {
                file: file.to_string(),
                row: row_number,
                message: format!(
                    "invalid coordinates (dł geo={longitude:?}, szer geo={latitude:?}): {error}"
                ),
            });
            (None, LocationPrecision::Unknown)
        }
    }
}

fn coordinate_text(row: &HashMap<String, Cell>, header: &str) -> Option<String> {
    text(row, header).filter(|value| value != "-")
}

fn is_xlsx(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".xlsx")
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
