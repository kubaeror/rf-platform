//! TV (DVB-T and 5G Broadcast) snapshot parser.
//!
//! A TV snapshot is a ZIP with one or more `pozwolenia_ntc_*.csv` exports. The
//! exports use the shared DAB/TV broadcast layout: station identity, permit,
//! WGS84 coordinates, technical parameters, and a 36-column directional
//! radiation pattern. Header detection, coordinate parsing, modulation
//! mapping, and channel construction live in [`crate::sources::broadcast`].

use core_models::enums::{DataQuality, LocationPrecision, Polarization, SourceType, StationKind};
use core_models::frequency::FrequencyUnit;
use core_models::models::{SourceDraft, StationDraft};
use core_models::units::{dbw_to_watts, watts_to_dbw};

use crate::archive::RawArchive;
use crate::dane::{DaneClient, Snapshot};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;
use crate::sources::broadcast::{
    BroadcastChannelTemplate, BroadcastLayout, BroadcastSchema, BroadcastTable, bandwidth_at,
    broadcast_modulation, build_directional_channels, date_at, direction_values, frequency_at,
    is_omnidirectional, number_at, parse_broadcast_coordinate, raw_json, read_broadcast_table,
    status_for, text_at,
};

/// Discovers the newest TV snapshot on dane.gov.pl (dataset `994`).
pub async fn discover(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    DaneClient::new(ctx.http.clone())
        .discover(Source::BroadcastTv, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Parses the TV `pozwolenia_ntc` CSV files in a snapshot archive.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let mut stations = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut tv_files = 0;

    for file in &archive.files {
        if !is_tv_csv(&file.name) {
            continue;
        }
        tv_files += 1;

        let table = read_broadcast_table(&file.name, &file.bytes)?;
        let layout = BroadcastLayout::new(&table)?;
        if layout.schema != BroadcastSchema::DabTv {
            return Err(IngestError::Parse(format!(
                "file {} has the {:?} broadcast schema; expected DAB/TV headers",
                file.name, layout.schema
            )));
        }

        for (index, row) in table.rows.iter().enumerate() {
            if reached_limit(rows_read, ctx.limit) {
                break;
            }
            rows_read += 1;

            match parse_row(&table, &layout, row, ctx) {
                Ok(parsed) => stations.push(parsed),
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

    if tv_files == 0 {
        let entries = archive
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(IngestError::Parse(format!(
            "archive {} contains no TV CSV files (pozwolenia_ntc); entries: [{entries}]",
            archive.snapshot.filename
        )));
    }

    Ok(ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        issues,
    })
}

/// Reports whether an archive entry is a TV `pozwolenia_ntc` CSV.
///
/// Matching is case-insensitive on the basename and tolerates `_` or spaces
/// between `pozwolenia` and `ntc`.
fn is_tv_csv(name: &str) -> bool {
    let basename = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = basename.to_lowercase();
    if !lower.ends_with(".csv") {
        return false;
    }
    let normalized: String = lower
        .chars()
        .filter(|character| *character != '_' && !character.is_whitespace())
        .collect();
    normalized.contains("pozwoleniantc")
}

/// A row-level parse failure.
enum RowError {
    /// Missing or unparseable coordinates: always non-fatal.
    Coordinates(String),
    /// Any other malformed row: fatal unless `skip_invalid` is set.
    Row(String),
}

fn parse_row(
    table: &BroadcastTable,
    layout: &BroadcastLayout,
    row: &[String],
    ctx: &ParseContext,
) -> std::result::Result<ParsedStation, RowError> {
    let longitude = text_at(row, Some(layout.longitude));
    let latitude = text_at(row, Some(layout.latitude));
    let (Some(longitude), Some(latitude)) = (longitude, latitude) else {
        return Err(RowError::Coordinates(format!(
            "missing coordinates ({} , {})",
            table.headers[layout.longitude].raw, table.headers[layout.latitude].raw
        )));
    };
    let location = parse_broadcast_coordinate(&longitude, &latitude).map_err(|error| {
        RowError::Coordinates(format!(
            "invalid coordinates ({}={longitude:?}, {}={latitude:?}): {error}",
            table.headers[layout.longitude].raw, table.headers[layout.latitude].raw
        ))
    })?;

    let freq_hz = frequency_at(row, Some(layout.frequency), FrequencyUnit::MHz)
        .map_err(RowError::Row)?
        .ok_or_else(|| {
            RowError::Row(format!(
                "missing frequency in {:?}",
                table.headers[layout.frequency].raw
            ))
        })?;
    let bandwidth_hz = bandwidth_at(row, layout.bandwidth).map_err(RowError::Row)?;

    let erp_dbw_value = number_at(row, layout.erp_dbw).map_err(RowError::Row)?;
    let erp_kw = number_at(row, layout.erp_kw).map_err(RowError::Row)?;
    let (erp_dbw, erp_watts) = match (erp_dbw_value, erp_kw) {
        (Some(dbw), _) => (Some(dbw), Some(dbw_to_watts(dbw))),
        (None, Some(kw)) => {
            let watts = kw * 1000.0;
            let dbw = (watts > 0.0).then(|| watts_to_dbw(watts));
            (dbw, Some(watts))
        }
        (None, None) => (None, None),
    };

    let antenna_height_agl = number_at(row, layout.antenna_height).map_err(RowError::Row)?;
    let polarization =
        match text_at(row, layout.polarization) {
            Some(value) => Some(value.parse::<Polarization>().map_err(|error| {
                RowError::Row(format!("invalid polarization {value:?}: {error}"))
            })?),
            None => None,
        };

    let system = text_at(row, layout.system);
    let modulation = broadcast_modulation(system.as_deref());
    let characteristic = text_at(row, Some(layout.characteristic));
    let values = direction_values(row, &layout.directions).map_err(RowError::Row)?;
    let omnidirectional = is_omnidirectional(characteristic.as_deref(), &values);

    let valid_from = date_at(row, layout.valid_from).map_err(RowError::Row)?;
    let valid_to = date_at(row, layout.valid_to).map_err(RowError::Row)?;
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

    let mut station = StationDraft::new(SourceType::BroadcastTv, StationKind::Broadcast);
    station.source_record_id = permit.clone();
    station.permit_number = permit.clone();
    station.permit_status = text_at(row, layout.permit_status);
    station.operator_name = text_at(row, layout.operator);
    station.station_name = station_name;
    station.network_type = network_type(system.as_deref()).map(str::to_string);
    station.location = Some(location);
    station.location_name = text_at(row, layout.location_name);
    station.location_precision = LocationPrecision::Exact;
    station.status = status;
    station.valid_from = valid_from;
    station.valid_to = valid_to;
    station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_confirmed_at = Some(ctx.now);
    station.data_quality = DataQuality::High;
    station.occurrence_count = 1;
    station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    station.source_file = Some(table.file.clone());
    station.source_url = Some(ctx.snapshot.resource_url.clone());
    station.source_license = Some(ctx.snapshot.license.clone());
    station.retrieved_at = Some(ctx.now);
    station.channels = channels;

    let mut source = SourceDraft::new(SourceType::BroadcastTv, raw_json(table, row));
    source.source_record_id = permit;
    source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    source.source_file = Some(table.file.clone());
    source.source_url = Some(ctx.snapshot.resource_url.clone());
    source.source_license = Some(ctx.snapshot.license.clone());
    source.retrieved_at = Some(ctx.now);

    Ok(ParsedStation {
        station,
        sources: vec![source],
    })
}

/// Maps the emission-system column to the TV network type.
fn network_type(system: Option<&str>) -> Option<&'static str> {
    let system = system?.trim();
    if system.eq_ignore_ascii_case("5G Broadcast") {
        Some("5G Broadcast")
    } else if system.eq_ignore_ascii_case("DVB-T") || system.eq_ignore_ascii_case("DVB-T2") {
        Some("DVB-T")
    } else {
        None
    }
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
