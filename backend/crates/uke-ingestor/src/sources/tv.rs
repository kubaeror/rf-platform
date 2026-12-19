//! TV (DVB-T and 5G Broadcast) snapshot parser.
//!
//! A TV snapshot is a ZIP with one or more `pozwolenia_ntc_*.csv` exports. The
//! exports use the shared DAB/TV broadcast layout: station identity, permit,
//! WGS84 coordinates, technical parameters, and a 36-column directional
//! radiation pattern. Header detection, coordinate parsing, modulation
//! mapping, and channel construction live in [`crate::sources::broadcast`].

use core_models::enums::SourceType;

use crate::archive::RawArchive;
use crate::dane::{DiscoveryOutcome, Snapshot, client_from_context};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;
use crate::sources::broadcast::{
    BroadcastLayout, BroadcastRowOptions, BroadcastSchema, BroadcastTable, DirectionPolicy,
    parse_broadcast_row, read_broadcast_table, text_at,
};

/// Discovers the newest TV snapshot on dane.gov.pl (dataset `994`).
pub async fn discover(ctx: &IngestContext) -> Result<DiscoveryOutcome> {
    client_from_context(ctx)
        .discover_cached(Source::BroadcastTv, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Unconditional discovery fallback after an unmapped 304.
pub async fn discover_fresh(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    client_from_context(ctx)
        .discover_fresh(Source::BroadcastTv, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Parses the TV `pozwolenia_ntc` CSV files in a snapshot archive.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let mut stations = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;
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
        rows_skipped,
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

/// Maps one TV CSV row to a station draft and an optional coordinate warning.
fn parse_row(
    table: &BroadcastTable,
    layout: &BroadcastLayout,
    row: &[String],
    ctx: &ParseContext,
) -> std::result::Result<(ParsedStation, Option<String>), String> {
    let system = text_at(row, layout.system);
    parse_broadcast_row(
        table,
        layout,
        row,
        ctx,
        BroadcastRowOptions {
            source_type: SourceType::BroadcastTv,
            network_type: network_type(system.as_deref()),
            direction_policy: DirectionPolicy::Tv,
        },
    )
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
