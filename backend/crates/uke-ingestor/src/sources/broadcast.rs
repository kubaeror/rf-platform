//! Broadcast radio snapshot parser.
//!
//! A broadcast radio snapshot is a ZIP with one or more CSV exports. The
//! exports share a wide directional-antenna layout: 36 columns labelled `0°`,
//! `10°`, ..., `350°` describe the horizontal radiation pattern, while the
//! remaining columns carry the station identity, permit, coordinates, and
//! technical parameters. Three schema families are supported:
//!
//! - UKF/MW: `F [MHz]` with `Dł. geogr.`/`Sz. geogr.` coordinates.
//! - DAB/TV: `Częstotliwość środkowa [MHz]` with WGS84 coordinates.
//! - LW: `F [kHz]` with `M1 ... WGS84` coordinates.
//!
//! The header, coordinate, modulation, and directional-channel helpers in this
//! module are shared with the TV parser.

use chrono::NaiveDate;
use core_models::coords::{Coordinate, parse_coordinate_dms};
use core_models::dates::parse_date;
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, Polarization,
    SourceType, StationKind, StationStatus,
};
use core_models::frequency::{FrequencyUnit, parse_frequency_hz};
use core_models::itu::parse_emission_code;
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};
use core_models::units::{dbw_to_watts, watts_to_dbw};

use crate::archive::RawArchive;
use crate::common::read_csv_table;
use crate::dane::{DiscoveryOutcome, Snapshot, client_from_context};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;

/// Number of directional radiation-pattern columns.
const DIRECTION_COUNT: usize = 36;

/// Azimuth step between directional radiation-pattern columns.
const DIRECTION_STEP_DEG: u16 = 10;

/// Discovers the newest broadcast radio snapshot on dane.gov.pl (dataset `723`).
pub async fn discover(ctx: &IngestContext) -> Result<DiscoveryOutcome> {
    client_from_context(ctx)
        .discover_cached(
            Source::BroadcastRadio,
            ctx.config.cutoff,
            ctx.options.snapshot,
        )
        .await
}

/// Unconditional discovery fallback after an unmapped 304.
pub async fn discover_fresh(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    client_from_context(ctx)
        .discover_fresh(
            Source::BroadcastRadio,
            ctx.config.cutoff,
            ctx.options.snapshot,
        )
        .await
}

/// Parses every CSV file in a broadcast radio snapshot archive.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let mut stations = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;
    let mut csv_count = 0;

    for file in &archive.files {
        if !is_csv(&file.name) {
            continue;
        }
        csv_count += 1;

        let table = read_broadcast_table(&file.name, &file.bytes)?;
        let layout = BroadcastLayout::new(&table)?;

        for (index, row) in table.rows.iter().enumerate() {
            // The published long-wave export ends with blank separator rows;
            // they carry no data and must not fail the whole snapshot.
            if row.iter().all(|cell| cell.trim().is_empty()) {
                continue;
            }
            if reached_limit(rows_read, ctx.limit) {
                break;
            }
            rows_read += 1;

            match parse_row(&table, &layout, row, ctx) {
                Ok((parsed, warning)) => {
                    if let Some(message) = warning {
                        issues.push(ParseIssue::warning(file.name.clone(), index + 1, message));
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

        if reached_limit(rows_read, ctx.limit) {
            break;
        }
    }

    if csv_count == 0 {
        let entries = archive
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(IngestError::Parse(format!(
            "archive {} contains no CSV files; entries: [{entries}]",
            archive.snapshot.filename
        )));
    }

    Ok(ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        rows_skipped,
        issues,
    })
}

/// A CSV header with its original and normalized spellings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BroadcastHeader {
    /// Header as published in the source file.
    pub raw: String,
    /// Lowercased header with a stripped BOM and collapsed whitespace.
    pub normalized: String,
}

/// A broadcast CSV table with normalized headers and string rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BroadcastTable {
    /// Archive entry name.
    pub file: String,
    /// Headers in column order.
    pub headers: Vec<BroadcastHeader>,
    /// Data rows in file order, aligned with `headers`.
    pub rows: Vec<Vec<String>>,
}

/// Reads one broadcast CSV entry and normalizes its headers.
pub(crate) fn read_broadcast_table(file: &str, bytes: &[u8]) -> Result<BroadcastTable> {
    let table =
        read_csv_table(bytes).map_err(|error| IngestError::Parse(format!("{file}: {error}")))?;
    let headers = table
        .headers
        .iter()
        .map(|raw| BroadcastHeader {
            raw: raw.clone(),
            normalized: normalize_header(raw),
        })
        .collect();

    Ok(BroadcastTable {
        file: file.to_string(),
        headers,
        rows: table.rows,
    })
}

/// Normalizes a broadcast header for schema and column lookup.
///
/// Strips a byte-order mark, trims, collapses internal whitespace (including
/// newlines), and lowercases. The original header stays available in
/// [`BroadcastHeader::raw`].
pub(crate) fn normalize_header(raw: &str) -> String {
    raw.replace('\u{feff}', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Returns the first column whose normalized header equals `name`.
pub(crate) fn column(headers: &[BroadcastHeader], name: &str) -> Option<usize> {
    headers.iter().position(|header| header.normalized == name)
}

/// Returns the first column matching any of the normalized `names`.
pub(crate) fn column_any(headers: &[BroadcastHeader], names: &[&str]) -> Option<usize> {
    names.iter().find_map(|name| column(headers, name))
}

/// Broadcast CSV schema families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BroadcastSchema {
    /// UKF and mediumwave exports (`F [MHz]`).
    UkfMw,
    /// DAB and TV exports (`Częstotliwość środkowa [MHz]`).
    DabTv,
    /// Longwave exports (`F [kHz]`).
    Lw,
}

/// Column layout for one broadcast CSV file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BroadcastLayout {
    /// Detected schema family.
    pub schema: BroadcastSchema,
    /// Direction columns in azimuth order (`0°`, `10°`, ..., `350°`).
    pub directions: Vec<usize>,
    /// Central/assigned frequency column.
    pub frequency: usize,
    /// Channel bandwidth column, when the schema has one.
    pub bandwidth: Option<usize>,
    /// Multiplex-name column, when present.
    pub multiplex_name: Option<usize>,
    /// Station-name column, when present.
    pub station_name: Option<usize>,
    /// Location-name column, when present.
    pub location_name: Option<usize>,
    /// Longitude column.
    pub longitude: usize,
    /// Latitude column.
    pub latitude: usize,
    /// ERP[dB] column, when present.
    pub erp_dbw: Option<usize>,
    /// ERP[kW] column, when present.
    pub erp_kw: Option<usize>,
    /// Radiation-pattern characteristic column.
    pub characteristic: usize,
    /// Antenna-height column, when present.
    pub antenna_height: Option<usize>,
    /// Polarization column, when present.
    pub polarization: Option<usize>,
    /// Emission-system column, when present.
    pub system: Option<usize>,
    /// Operator/applicant column, when present.
    pub operator: Option<usize>,
    /// Permit/decision-number column, when present.
    pub permit: Option<usize>,
    /// Permit-status column, when present.
    pub permit_status: Option<usize>,
    /// Valid-from column, when present.
    pub valid_from: Option<usize>,
    /// Valid-to column, when present.
    pub valid_to: Option<usize>,
}

impl BroadcastLayout {
    /// Detects the schema and required columns for one broadcast CSV table.
    ///
    /// Unknown header sets and missing direction columns are fatal and name
    /// the offending file, even when `skip_invalid` is set.
    pub(crate) fn new(table: &BroadcastTable) -> Result<Self> {
        let schema = detect_schema(&table.headers).ok_or_else(|| {
            IngestError::Parse(format!(
                "file {} has an unknown broadcast header set; headers: [{}]",
                table.file,
                header_list(&table.headers)
            ))
        })?;
        let directions = direction_columns(&table.headers).ok_or_else(|| {
            IngestError::Parse(format!(
                "file {} is missing required broadcast direction headers (0°, 10°, ..., 350°)",
                table.file
            ))
        })?;

        let required = |name: &str| -> Result<usize> {
            column(&table.headers, name).ok_or_else(|| {
                IngestError::Parse(format!(
                    "file {} is missing required broadcast header {name:?}",
                    table.file
                ))
            })
        };
        let required_any = |names: &[&str]| -> Result<usize> {
            column_any(&table.headers, names).ok_or_else(|| {
                IngestError::Parse(format!(
                    "file {} is missing required broadcast header {names:?}",
                    table.file
                ))
            })
        };
        let optional = |names: &[&str]| column_any(&table.headers, names);

        let permit = optional(&[
            "nr pozwolenia",
            "nr decyzji",
            "numer pozwolenia",
            "nr decyzji/pozwolenia",
        ]);
        let permit_status = optional(&["status"]);
        let valid_from = optional(&[
            "data wydania",
            "data wydania decyzji",
            "data wydania pozwolenia",
        ]);
        let valid_to = optional(&[
            "data ważności",
            "data ważności decyzji",
            "data ważności pozwolenia",
            "ważna do",
        ]);
        let operator = optional(&["nadawca", "wnioskodawca"]);
        let antenna_height = optional(&["h ant.", "h ant", "h ant. [m]", "h ant. [m npt]"]);
        let polarization = optional(&["pol.", "pol", "polaryzacja"]);
        let system = optional(&["system emisji", "syst.", "syst", "system"]);
        let bandwidth = optional(&["szerokość kanału [mhz]"]);

        match schema {
            BroadcastSchema::UkfMw => Ok(Self {
                schema,
                directions,
                frequency: required("f [mhz]")?,
                bandwidth,
                multiplex_name: None,
                station_name: Some(required("nazwa stacji")?),
                location_name: Some(required("lokalizacja stacji")?),
                longitude: required_any(&["dł. geogr.", "dł.geogr."])?,
                latitude: required_any(&["sz. geogr.", "sz.geogr."])?,
                erp_dbw: Some(required("erp[dbw]")?),
                erp_kw: Some(required("erp[kw]")?),
                characteristic: required("char.")?,
                antenna_height,
                polarization,
                system,
                operator,
                permit,
                permit_status,
                valid_from,
                valid_to,
            }),
            BroadcastSchema::DabTv => Ok(Self {
                schema,
                directions,
                frequency: required_any(&[
                    "czestotliwość środkowa [mhz]",
                    "częstotliwość środkowa [mhz]",
                ])?,
                bandwidth: Some(required("szerokość kanału [mhz]")?),
                multiplex_name: optional(&["nazwa multipleksu"]),
                station_name: optional(&["nazwa stacji"]),
                location_name: optional(&["lokalizacja stacji"]),
                longitude: required_any(&["dł.geogr. (wgs84)", "dł. geogr. (wgs84)"])?,
                latitude: required_any(&["sz.geogr. (wgs84)", "sz. geogr. (wgs84)"])?,
                erp_dbw: Some(required("erp[dbw]")?),
                erp_kw: Some(required("erp[kw]")?),
                characteristic: required("charakterystyka")?,
                antenna_height,
                polarization,
                system,
                operator,
                permit,
                permit_status,
                valid_from,
                valid_to,
            }),
            BroadcastSchema::Lw => Ok(Self {
                schema,
                directions,
                frequency: required("f [khz]")?,
                bandwidth,
                multiplex_name: None,
                station_name: optional(&["nazwa stacji"]),
                location_name: optional(&["lokalizacja stacji"]),
                longitude: required_any(&["m1 dł.geogr. wgs84", "m1 dł. geogr. wgs84"])?,
                latitude: required_any(&["m1 sz.geogr. wgs84", "m1 sz. geogr. wgs84"])?,
                erp_dbw: optional(&["erp[dbw]"]),
                erp_kw: Some(required("erp[kw]")?),
                characteristic: required("char.")?,
                antenna_height,
                polarization,
                system,
                operator,
                permit,
                permit_status,
                valid_from,
                valid_to,
            }),
        }
    }
}

/// Detects a broadcast schema from normalized headers.
pub(crate) fn detect_schema(headers: &[BroadcastHeader]) -> Option<BroadcastSchema> {
    let has = |name: &str| column(headers, name).is_some();
    let has_any = |names: &[&str]| column_any(headers, names).is_some();

    if has("f [khz]")
        && has_any(&["m1 dł.geogr. wgs84", "m1 dł. geogr. wgs84"])
        && has_any(&["m1 sz.geogr. wgs84", "m1 sz. geogr. wgs84"])
        && has("erp[kw]")
        && has("char.")
    {
        return Some(BroadcastSchema::Lw);
    }

    if has_any(&[
        "czestotliwość środkowa [mhz]",
        "częstotliwość środkowa [mhz]",
    ]) && has("szerokość kanału [mhz]")
        && has_any(&["nazwa multipleksu", "nazwa stacji"])
        && has_any(&["dł.geogr. (wgs84)", "dł. geogr. (wgs84)"])
        && has_any(&["sz.geogr. (wgs84)", "sz. geogr. (wgs84)"])
        && has("erp[dbw]")
        && has("erp[kw]")
        && has("charakterystyka")
    {
        return Some(BroadcastSchema::DabTv);
    }

    if has("f [mhz]")
        && has("nazwa stacji")
        && has("lokalizacja stacji")
        && has_any(&["dł. geogr.", "dł.geogr."])
        && has_any(&["sz. geogr.", "sz.geogr."])
        && has("erp[dbw]")
        && has("erp[kw]")
        && has("char.")
    {
        return Some(BroadcastSchema::UkfMw);
    }

    None
}

/// Returns the 36 direction columns in azimuth order, or `None` when any label
/// is missing.
pub(crate) fn direction_columns(headers: &[BroadcastHeader]) -> Option<Vec<usize>> {
    let mut slots: [Option<usize>; DIRECTION_COUNT] = [None; DIRECTION_COUNT];

    for (index, header) in headers.iter().enumerate() {
        let Some(azimuth) = parse_direction_header(&header.normalized) else {
            continue;
        };
        let slot = usize::from(azimuth / DIRECTION_STEP_DEG);
        if slot < DIRECTION_COUNT && slots[slot].is_none() {
            slots[slot] = Some(index);
        }
    }

    slots.into_iter().collect()
}

/// Parses a direction header such as `0°` or `350 °` into its azimuth.
fn parse_direction_header(header: &str) -> Option<u16> {
    let trimmed = header.trim();
    let degrees = trimmed.strip_suffix('°').unwrap_or(trimmed).trim();
    let degrees: u16 = degrees.parse().ok()?;
    (degrees <= 350 && degrees.is_multiple_of(DIRECTION_STEP_DEG)).then_some(degrees)
}

/// Technical channel values shared by every channel of one broadcast row.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BroadcastChannelTemplate {
    /// Transmit frequency in hertz.
    pub freq_hz: i64,
    /// Channel bandwidth in hertz.
    pub bandwidth_hz: Option<i32>,
    /// ITU emission designator, when the modulation came from one.
    pub emission_code: Option<String>,
    /// Decoded modulation.
    pub modulation: Modulation,
    /// Digital flag, when the source states one.
    pub is_digital: Option<bool>,
    /// Where the modulation came from.
    pub modulation_source: ModulationSource,
    /// ERP in decibel-watts.
    pub erp_dbw: Option<f64>,
    /// ERP in watts.
    pub erp_watts: Option<f64>,
    /// Antenna height above ground level in metres.
    pub antenna_height_agl: Option<f64>,
    /// Antenna polarization.
    pub polarization: Option<Polarization>,
    /// Station/channel status.
    pub status: StationStatus,
    /// Validity start date.
    pub valid_from: Option<NaiveDate>,
    /// Validity end date.
    pub valid_to: Option<NaiveDate>,
}

/// A modulation mapping and its provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BroadcastModulation {
    /// Decoded modulation.
    pub modulation: Modulation,
    /// Where the modulation came from.
    pub source: ModulationSource,
    /// ITU emission designator, when one was decoded.
    pub emission_code: Option<String>,
    /// Digital flag, when the source states one.
    pub is_digital: Option<bool>,
}

/// Maps a broadcast emission-system value to a modulation.
///
/// Named systems win over ITU designators. Any other value is decoded as an
/// ITU emission designator only when it looks like one (it contains both a
/// digit and a letter); otherwise the modulation stays unknown.
pub(crate) fn broadcast_modulation(system: Option<&str>) -> BroadcastModulation {
    let Some(system) = system else {
        return unknown_modulation();
    };
    let trimmed = system.trim();

    match trimmed.to_uppercase().as_str() {
        "T-DAB" | "DAB" | "DVB-T2" | "DVB-T" => BroadcastModulation {
            modulation: Modulation::Ofdm,
            source: ModulationSource::Source,
            emission_code: None,
            is_digital: Some(true),
        },
        "5G BROADCAST" => BroadcastModulation {
            modulation: Modulation::Digital,
            source: ModulationSource::Source,
            emission_code: None,
            is_digital: Some(true),
        },
        "AM" => BroadcastModulation {
            modulation: Modulation::Am,
            source: ModulationSource::Source,
            emission_code: None,
            is_digital: Some(false),
        },
        _ => {
            if is_itu_like(trimmed)
                && let Ok(code) = parse_emission_code(trimmed)
                && code.modulation != Modulation::Unknown
            {
                return BroadcastModulation {
                    modulation: code.modulation,
                    source: ModulationSource::Itu,
                    emission_code: Some(code.raw),
                    is_digital: code.is_digital,
                };
            }
            unknown_modulation()
        }
    }
}

fn unknown_modulation() -> BroadcastModulation {
    BroadcastModulation {
        modulation: Modulation::Unknown,
        source: ModulationSource::None,
        emission_code: None,
        is_digital: None,
    }
}

/// Reports whether a value looks like an ITU emission designator.
fn is_itu_like(value: &str) -> bool {
    value.chars().any(|character| character.is_ascii_digit())
        && value
            .chars()
            .any(|character| character.is_ascii_alphabetic())
}

/// Parses a broadcast coordinate pair.
///
/// DMS text is tried first; plain decimal degrees are the fallback. The
/// longitude is validated against ±180° and the latitude against ±90°.
pub(crate) fn parse_broadcast_coordinate(
    longitude: &str,
    latitude: &str,
) -> std::result::Result<Coordinate, String> {
    let latitude = normalize_broadcast_latitude(latitude);
    if let Ok(coordinate) = parse_coordinate_dms(&latitude, longitude) {
        return Ok(coordinate);
    }

    let latitude = parse_decimal_degrees(&latitude)?;
    let longitude = parse_decimal_degrees(longitude)?;
    Coordinate::new(latitude, longitude).map_err(|error| error.to_string())
}

/// The UKE UKF export prints positive latitudes with an `E` hemisphere
/// (`53E01'11"`), not `N`. Latitude cannot be east/west, so rewrite a
/// trailing `E` to `N` before the strict DMS parser; negative latitudes still
/// use `S`.
fn normalize_broadcast_latitude(value: &str) -> String {
    let trimmed = value.trim();
    if let Some(index) = trimmed.find(|character: char| character.is_ascii_alphabetic())
        && trimmed[index..].starts_with(['E', 'e'])
    {
        let mut normalized = trimmed.to_string();
        normalized.replace_range(index..index + 1, "N");
        return normalized;
    }
    trimmed.to_string()
}

fn parse_decimal_degrees(value: &str) -> std::result::Result<f64, String> {
    let normalized = value.trim().replace(',', ".");
    normalized
        .parse()
        .map_err(|_| format!("invalid decimal degrees: {value:?}"))
}

/// Reads the 36 directional pattern values in azimuth order.
///
/// Blank cells and `-` count as zero.
pub(crate) fn direction_values(
    row: &[String],
    directions: &[usize],
) -> std::result::Result<Vec<f64>, String> {
    directions
        .iter()
        .map(|index| match text_at(row, Some(*index)) {
            None => Ok(0.0),
            Some(value) => {
                parse_number(&value).ok_or_else(|| format!("invalid direction value {value:?}"))
            }
        })
        .collect()
}

/// Reports whether a radiation-pattern characteristic marks an omnidirectional
/// antenna.
pub(crate) fn characteristic_is_nd(characteristic: Option<&str>) -> bool {
    characteristic.is_some_and(|value| value.trim().eq_ignore_ascii_case("ND"))
}

/// Reports whether a row should produce one omnidirectional channel.
///
/// A row is omnidirectional when its characteristic is `ND` or every direction
/// value is zero/blank.
pub(crate) fn is_omnidirectional(characteristic: Option<&str>, values: &[f64]) -> bool {
    characteristic_is_nd(characteristic) || values.iter().all(|value| *value == 0.0)
}

/// Reports whether a TV row is directional.
///
/// The TV source uses an OR rule: a `D` characteristic or any nonzero
/// direction value makes the row directional. Unlike broadcast radio, `ND` is
/// not authoritative over a nonzero pattern.
fn tv_is_directional(characteristic: Option<&str>, values: &[f64]) -> bool {
    characteristic.is_some_and(|value| value.trim().eq_ignore_ascii_case("D"))
        || values.iter().any(|value| *value != 0.0)
}

/// Builds one channel per direction, or a single channel with no azimuth for an
/// omnidirectional pattern.
pub(crate) fn build_directional_channels(
    template: &BroadcastChannelTemplate,
    omnidirectional: bool,
    snapshot_date: NaiveDate,
) -> Vec<ChannelDraft> {
    let azimuths: Vec<Option<f64>> = if omnidirectional {
        vec![None]
    } else {
        (0..DIRECTION_COUNT)
            .map(|index| Some((index * 10) as f64))
            .collect()
    };

    azimuths
        .into_iter()
        .map(|azimuth| {
            let mut channel = ChannelDraft::new(template.freq_hz);
            channel.bandwidth_hz = template.bandwidth_hz;
            channel.emission_code = template.emission_code.clone();
            channel.modulation = template.modulation;
            channel.is_digital = template.is_digital;
            channel.modulation_source = template.modulation_source;
            channel.erp_dbw = template.erp_dbw;
            channel.erp_watts = template.erp_watts;
            channel.antenna_height_agl = template.antenna_height_agl;
            channel.azimuth_deg = azimuth;
            channel.polarization = template.polarization;
            channel.channel_role = ChannelRole::Tx;
            channel.status = template.status;
            channel.valid_from = template.valid_from;
            channel.valid_to = template.valid_to;
            channel.last_seen_snapshot = Some(snapshot_date);
            channel
        })
        .collect()
}

/// Directional-pattern policy for a broadcast-family parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirectionPolicy {
    /// `ND` is authoritative; otherwise an all-zero/blank pattern is
    /// omnidirectional.
    Broadcast,
    /// Directional when `Charakterystyka` is `D` or any direction value is
    /// nonzero; otherwise omnidirectional.
    Tv,
}

/// Per-source options for the shared broadcast-family row mapper.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BroadcastRowOptions<'a> {
    /// Source type written to the station and source drafts.
    pub source_type: SourceType,
    /// Station network type.
    pub network_type: Option<&'a str>,
    /// How the directional pattern is interpreted.
    pub direction_policy: DirectionPolicy,
}

/// A row-level parse failure: fatal unless `skip_invalid` is set.
pub(crate) type RowError = String;

fn parse_row(
    table: &BroadcastTable,
    layout: &BroadcastLayout,
    row: &[String],
    ctx: &ParseContext,
) -> std::result::Result<(ParsedStation, Option<String>), RowError> {
    parse_broadcast_row(
        table,
        layout,
        row,
        ctx,
        BroadcastRowOptions {
            source_type: SourceType::BroadcastRadio,
            network_type: Some(network_type(layout.schema, &table.file)),
            direction_policy: DirectionPolicy::Broadcast,
        },
    )
}

/// Maps one broadcast-family CSV row to a station draft.
///
/// Missing or unparseable coordinates do not drop the row: the station keeps
/// no location, uses [`LocationPrecision::Unknown`] and [`DataQuality::Medium`],
/// and the returned warning explains the degradation. The frequency is still
/// required.
pub(crate) fn parse_broadcast_row(
    table: &BroadcastTable,
    layout: &BroadcastLayout,
    row: &[String],
    ctx: &ParseContext,
    options: BroadcastRowOptions<'_>,
) -> std::result::Result<(ParsedStation, Option<String>), RowError> {
    let (location, coordinate_warning) = broadcast_coordinates(table, layout, row);

    let unit = match layout.schema {
        BroadcastSchema::Lw => FrequencyUnit::KHz,
        BroadcastSchema::UkfMw | BroadcastSchema::DabTv => FrequencyUnit::MHz,
    };
    let freq_hz = frequency_at(row, Some(layout.frequency), unit)?.ok_or_else(|| {
        format!(
            "missing frequency in {:?}",
            table.headers[layout.frequency].raw
        )
    })?;
    let bandwidth_hz = bandwidth_at(row, layout.bandwidth)?;

    let erp_dbw_value = number_at(row, layout.erp_dbw)?;
    let erp_kw = number_at(row, layout.erp_kw)?;
    let (erp_dbw, erp_watts) = match (erp_dbw_value, erp_kw) {
        (Some(dbw), _) => (Some(dbw), Some(dbw_to_watts(dbw))),
        (None, Some(kw)) => {
            let watts = kw * 1000.0;
            let dbw = (watts > 0.0).then(|| watts_to_dbw(watts));
            (dbw, Some(watts))
        }
        (None, None) => (None, None),
    };

    let antenna_height_agl = number_at(row, layout.antenna_height)?;
    let polarization = match text_at(row, layout.polarization) {
        Some(value) => Some(
            value
                .parse::<Polarization>()
                .map_err(|error| format!("invalid polarization {value:?}: {error}"))?,
        ),
        None => None,
    };

    let modulation = broadcast_modulation(text_at(row, layout.system).as_deref());
    let characteristic = text_at(row, Some(layout.characteristic));
    let values = direction_values(row, &layout.directions)?;
    let omnidirectional = match options.direction_policy {
        DirectionPolicy::Broadcast => is_omnidirectional(characteristic.as_deref(), &values),
        DirectionPolicy::Tv => !tv_is_directional(characteristic.as_deref(), &values),
    };

    let valid_from = date_at(row, layout.valid_from)?;
    let valid_to = date_at(row, layout.valid_to)?;
    let status = status_for(valid_to, ctx.snapshot.snapshot_date);

    let template = BroadcastChannelTemplate {
        freq_hz,
        bandwidth_hz,
        emission_code: modulation.emission_code,
        modulation: modulation.modulation,
        is_digital: modulation.is_digital,
        modulation_source: modulation.source,
        erp_dbw,
        erp_watts,
        antenna_height_agl,
        polarization,
        status,
        valid_from,
        valid_to,
    };
    let channels =
        build_directional_channels(&template, omnidirectional, ctx.snapshot.snapshot_date);

    let permit = text_at(row, layout.permit);
    let station_name =
        text_at(row, layout.multiplex_name).or_else(|| text_at(row, layout.station_name));

    let mut station = StationDraft::new(options.source_type, StationKind::Broadcast);
    station.source_record_id = permit.clone();
    station.permit_number = permit.clone();
    station.permit_status = text_at(row, layout.permit_status);
    station.operator_name = text_at(row, layout.operator);
    station.station_name = station_name;
    station.network_type = options.network_type.map(str::to_string);
    station.location = location;
    station.location_name = text_at(row, layout.location_name);
    station.location_precision = if location.is_some() {
        LocationPrecision::Exact
    } else {
        LocationPrecision::Unknown
    };
    station.status = status;
    station.valid_from = valid_from;
    station.valid_to = valid_to;
    station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_confirmed_at = Some(ctx.now);
    station.data_quality = if location.is_some() {
        DataQuality::High
    } else {
        DataQuality::Medium
    };
    station.occurrence_count = 1;
    station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    station.source_file = Some(table.file.clone());
    station.source_url = Some(ctx.snapshot.resource_url.clone());
    station.source_license = Some(ctx.snapshot.license.clone());
    station.retrieved_at = Some(ctx.now);
    station.channels = channels;

    let mut source = SourceDraft::new(options.source_type, raw_json(table, row));
    source.source_record_id = permit;
    source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    source.source_file = Some(table.file.clone());
    source.source_url = Some(ctx.snapshot.resource_url.clone());
    source.source_license = Some(ctx.snapshot.license.clone());
    source.retrieved_at = Some(ctx.now);

    Ok((
        ParsedStation {
            station,
            sources: vec![source],
        },
        coordinate_warning,
    ))
}

/// Parses the optional coordinate pair for one broadcast-family row.
///
/// A missing or unparseable pair yields `None` plus a warning; the row itself
/// is always retained.
fn broadcast_coordinates(
    table: &BroadcastTable,
    layout: &BroadcastLayout,
    row: &[String],
) -> (Option<Coordinate>, Option<String>) {
    let longitude = text_at(row, Some(layout.longitude));
    let latitude = text_at(row, Some(layout.latitude));
    let (Some(longitude), Some(latitude)) = (longitude, latitude) else {
        return (
            None,
            Some(format!(
                "missing coordinates ({} , {})",
                table.headers[layout.longitude].raw, table.headers[layout.latitude].raw
            )),
        );
    };
    match parse_broadcast_coordinate(&longitude, &latitude) {
        Ok(coordinate) => (Some(coordinate), None),
        Err(error) => (
            None,
            Some(format!(
                "invalid coordinates ({}={longitude:?}, {}={latitude:?}): {error}",
                table.headers[layout.longitude].raw, table.headers[layout.latitude].raw
            )),
        ),
    }
}

/// Returns the network type for a schema, using the filename for band hints.
fn network_type(schema: BroadcastSchema, file: &str) -> &'static str {
    match schema {
        BroadcastSchema::DabTv => "DAB",
        BroadcastSchema::UkfMw => {
            if filename_has_any(file, &["śred", "sred", "medium", "mw"]) {
                "MW"
            } else {
                "UKF"
            }
        }
        BroadcastSchema::Lw => {
            if filename_has_any(file, &["śred", "sred", "medium", "mw"]) {
                "MW"
            } else {
                "LW"
            }
        }
    }
}

fn filename_has_any(name: &str, hints: &[&str]) -> bool {
    let basename = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = basename.to_lowercase();
    hints.iter().any(|hint| lower.contains(hint))
}

pub(crate) fn status_for(valid_to: Option<NaiveDate>, snapshot_date: NaiveDate) -> StationStatus {
    match valid_to {
        Some(valid_to) if valid_to < snapshot_date => StationStatus::Expired,
        _ => StationStatus::Active,
    }
}

/// Converts a source row into raw JSON keyed by normalized header.
///
/// Every non-empty value is preserved as a string, including the 36 directional
/// pattern values. Blank cells are omitted.
pub(crate) fn raw_json(table: &BroadcastTable, row: &[String]) -> serde_json::Value {
    let mut values = serde_json::Map::new();

    for (header, value) in table.headers.iter().zip(row) {
        if header.normalized.is_empty() {
            continue;
        }
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        values
            .entry(header.normalized.clone())
            .or_insert_with(|| serde_json::Value::String(trimmed.to_string()));
    }

    serde_json::Value::Object(values)
}

fn header_list(headers: &[BroadcastHeader]) -> String {
    headers
        .iter()
        .map(|header| header.normalized.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Returns the trimmed text at a column, treating blank and `-` as absent.
pub(crate) fn text_at(row: &[String], index: Option<usize>) -> Option<String> {
    let value = row.get(index?)?;
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "-" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Parses the number at a column, accepting comma or dot decimals.
pub(crate) fn number_at(
    row: &[String],
    index: Option<usize>,
) -> std::result::Result<Option<f64>, String> {
    let Some(value) = text_at(row, index) else {
        return Ok(None);
    };
    parse_number(&value)
        .map(Some)
        .ok_or_else(|| format!("invalid number {value:?}"))
}

/// Parses the date at a column.
pub(crate) fn date_at(
    row: &[String],
    index: Option<usize>,
) -> std::result::Result<Option<NaiveDate>, String> {
    let Some(value) = text_at(row, index) else {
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
    Err(format!("invalid date {value:?}"))
}

/// Parses the frequency at a column into hertz.
pub(crate) fn frequency_at(
    row: &[String],
    index: Option<usize>,
    unit: FrequencyUnit,
) -> std::result::Result<Option<i64>, String> {
    let Some(value) = text_at(row, index) else {
        return Ok(None);
    };
    parse_frequency_hz(&value, unit)
        .map(Some)
        .map_err(|error| format!("invalid frequency {value:?}: {error}"))
}

/// Parses a bandwidth in MHz into hertz.
pub(crate) fn bandwidth_at(
    row: &[String],
    index: Option<usize>,
) -> std::result::Result<Option<i32>, String> {
    let Some(value) = text_at(row, index) else {
        return Ok(None);
    };
    let hz = parse_frequency_hz(&value, FrequencyUnit::MHz)
        .map_err(|error| format!("invalid bandwidth {value:?}: {error}"))?;
    if !(1..=i64::from(i32::MAX)).contains(&hz) {
        return Err(format!("invalid bandwidth {value:?}"));
    }
    Ok(Some(hz as i32))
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

fn is_csv(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".csv")
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
