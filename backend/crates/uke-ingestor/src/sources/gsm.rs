//! GSM network-site snapshot parser.
//!
//! A GSM snapshot is a ZIP with one XLSX workbook per frequency band. The
//! workbook name carries the network generation and band (`GSM900.xlsx`,
//! `LTE1800.xlsx`, `5G700.xlsx`, `GSM-R.xlsx`, ...); every row is one licensed
//! base-station site. Rows are mapped to [`NetworkSiteDraft`] values and exact
//! duplicates are collapsed after all workbooks are read.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use core_models::coords::{Coordinate, parse_coordinate_dms};
use core_models::dates::parse_date;
use core_models::dedup::deduplicate_network_sites;
use core_models::enums::{NetworkType, SourceType, StationStatus};
use core_models::models::NetworkSiteDraft;

use crate::archive::RawArchive;
use crate::common::{Cell, read_xlsx_table};
use crate::dane::{DiscoveryOutcome, Snapshot, client_from_context};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;

/// Normalized GSM column headers required by the parser.
const REQUIRED_HEADERS: [&str; 10] = [
    "nazwa operatora",
    "nr decyzji",
    "rodzaj decyzji",
    "data ważności",
    "dł geogr stacji",
    "szer geogr stacji",
    "miejscowość",
    "lokalizacja",
    "idstacji",
    "teryt",
];

/// Band and network generation encoded in a workbook filename.
struct Band {
    network_type: NetworkType,
    min_hz: Option<i64>,
    max_hz: Option<i64>,
}

/// Filename prefixes in match order, with their network type and band.
///
/// Longer or more specific prefixes come first: `GSM-R` is checked before
/// `GSM900`.
const BANDS: [(&str, NetworkType, Option<i64>, Option<i64>); 21] = [
    (
        "GSM-R",
        NetworkType::GsmR,
        Some(876_000_000),
        Some(925_000_000),
    ),
    (
        "GSM900",
        NetworkType::Gsm,
        Some(880_000_000),
        Some(960_000_000),
    ),
    (
        "GSM1800",
        NetworkType::Gsm,
        Some(1_710_000_000),
        Some(1_880_000_000),
    ),
    (
        "UMTS900",
        NetworkType::Umts,
        Some(880_000_000),
        Some(960_000_000),
    ),
    (
        "UMTS2100",
        NetworkType::Umts,
        Some(1_920_000_000),
        Some(2_170_000_000),
    ),
    (
        "LTE420",
        NetworkType::Lte,
        Some(420_000_000),
        Some(430_000_000),
    ),
    (
        "LTE450",
        NetworkType::Lte,
        Some(450_000_000),
        Some(470_000_000),
    ),
    (
        "LTE700",
        NetworkType::Lte,
        Some(703_000_000),
        Some(803_000_000),
    ),
    (
        "LTE800",
        NetworkType::Lte,
        Some(791_000_000),
        Some(862_000_000),
    ),
    (
        "LTE900",
        NetworkType::Lte,
        Some(880_000_000),
        Some(960_000_000),
    ),
    (
        "LTE1800",
        NetworkType::Lte,
        Some(1_710_000_000),
        Some(1_880_000_000),
    ),
    (
        "LTE2100",
        NetworkType::Lte,
        Some(1_920_000_000),
        Some(2_170_000_000),
    ),
    (
        "LTE2600",
        NetworkType::Lte,
        Some(2_500_000_000),
        Some(2_690_000_000),
    ),
    (
        "5G700",
        NetworkType::Nr,
        Some(703_000_000),
        Some(803_000_000),
    ),
    (
        "5G900",
        NetworkType::Nr,
        Some(880_000_000),
        Some(960_000_000),
    ),
    (
        "5G1800",
        NetworkType::Nr,
        Some(1_710_000_000),
        Some(1_880_000_000),
    ),
    (
        "5G2100",
        NetworkType::Nr,
        Some(1_920_000_000),
        Some(2_170_000_000),
    ),
    (
        "5G2600",
        NetworkType::Nr,
        Some(2_500_000_000),
        Some(2_690_000_000),
    ),
    (
        "5G3600",
        NetworkType::Nr,
        Some(3_400_000_000),
        Some(3_800_000_000),
    ),
    (
        "CDMA420",
        NetworkType::Cdma,
        Some(410_000_000),
        Some(430_000_000),
    ),
    (
        "IOT900",
        NetworkType::Iot,
        Some(880_000_000),
        Some(960_000_000),
    ),
];

/// Discovers the newest GSM snapshot on dane.gov.pl (dataset `1075`).
pub async fn discover(ctx: &IngestContext) -> Result<DiscoveryOutcome> {
    client_from_context(ctx)
        .discover_cached(Source::Gsm, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Unconditional discovery fallback after an unmapped 304.
pub async fn discover_fresh(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    client_from_context(ctx)
        .discover_fresh(Source::Gsm, ctx.config.cutoff, ctx.options.snapshot)
        .await
}

/// Parses every XLSX workbook in a GSM snapshot archive.
///
/// The network type and band come from each workbook's basename. An unknown
/// basename imports as [`NetworkType::Unknown`] without a band and records a
/// workbook warning. Missing or malformed coordinates are row warnings: the
/// site is still imported with `location = None`. Other malformed values fail
/// the parse unless `skip_invalid` is set. Exact duplicates are collapsed after
/// all workbooks have been read, preserving first-seen order.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let mut sites = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;
    let mut workbook_count = 0;

    for file in &archive.files {
        if !is_xlsx(&file.name) {
            continue;
        }
        workbook_count += 1;

        let (band, band_warning) = band_for_file(&file.name);
        if let Some(message) = band_warning {
            // A workbook-level warning has no data row; row 0 marks the file.
            issues.push(ParseIssue::warning(file.name.clone(), 0, message));
        }
        let table = read_xlsx_table(&file.bytes)
            .map_err(|error| IngestError::Parse(format!("{}: {error}", file.name)))?;
        validate_headers(&file.name, &table.headers)?;

        for (index, row) in table.rows.iter().enumerate() {
            if reached_limit(rows_read, ctx.limit) {
                break;
            }
            rows_read += 1;

            match parse_row(&file.name, row, &band, ctx) {
                Ok((site, warning)) => {
                    if let Some(message) = warning {
                        issues.push(ParseIssue::warning(file.name.clone(), index + 1, message));
                    }
                    sites.push(site);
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

    if workbook_count == 0 {
        let entries = archive
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(IngestError::Parse(format!(
            "archive {} contains no XLSX files; entries: [{entries}]",
            archive.snapshot.filename
        )));
    }

    Ok(ParseResult {
        data: ParsedData::NetworkSites(deduplicate_network_sites(sites)),
        rows_read,
        rows_skipped,
        issues,
    })
}

/// A row-level parse failure: fatal unless `skip_invalid` is set.
type RowError = String;

fn parse_row(
    file: &str,
    row: &HashMap<String, Cell>,
    band: &Band,
    ctx: &ParseContext,
) -> std::result::Result<(NetworkSiteDraft, Option<String>), RowError> {
    let (location, coordinate_warning) = coordinates(row);

    let valid_from = date_value(row, "data wydania")?;
    let valid_to = date_value(row, "data ważności")?;
    let status = match valid_to {
        Some(valid_to) if valid_to < ctx.snapshot.snapshot_date => StationStatus::Expired,
        _ => StationStatus::Active,
    };

    let permit = text(row, "nr decyzji");
    // `NetworkSiteDraft` has no permit-status field; the decision kind is read
    // for completeness but is not persisted.
    let _decision_kind = text(row, "rodzaj decyzji");

    let mut site = NetworkSiteDraft::new(SourceType::Gsm, band.network_type);
    site.source_record_id = permit.clone();
    site.permit_number = permit;
    site.operator_name = text(row, "nazwa operatora");
    site.band_min_hz = band.min_hz;
    site.band_max_hz = band.max_hz;
    site.center_hz = band
        .min_hz
        .zip(band.max_hz)
        .map(|(min_hz, max_hz)| (min_hz + max_hz) / 2);
    site.site_ref = text(row, "idstacji");
    site.location = location;
    site.location_name = text(row, "miejscowość").or_else(|| text(row, "lokalizacja"));
    site.teryt_code = text(row, "teryt");
    site.status = status;
    site.valid_from = valid_from;
    site.valid_to = valid_to;
    site.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    site.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    site.source_file = Some(file.to_string());
    site.source_url = Some(ctx.snapshot.resource_url.clone());
    site.source_license = Some(ctx.snapshot.license.clone());
    site.retrieved_at = Some(ctx.now);

    Ok((site, coordinate_warning))
}

/// Parses the optional station coordinates, returning `None` plus a warning
/// when either column is missing or the pair is malformed.
fn coordinates(row: &HashMap<String, Cell>) -> (Option<Coordinate>, Option<String>) {
    let latitude = text(row, "szer geogr stacji");
    let longitude = text(row, "dł geogr stacji");
    let (Some(latitude), Some(longitude)) = (latitude, longitude) else {
        return (
            None,
            Some("missing coordinates (dł geogr stacji, szer geogr stacji)".to_string()),
        );
    };
    match parse_coordinate_dms(&latitude, &longitude) {
        Ok(location) => (Some(location), None),
        Err(error) => (
            None,
            Some(format!(
                "invalid coordinates (dł geogr stacji={longitude:?}, szer geogr stacji={latitude:?}): {error}"
            )),
        ),
    }
}

/// Derives the network type and band from a workbook basename.
///
/// The basename has its `.xlsx` extension dropped, is uppercased, and has
/// spaces and underscores removed before matching a known band prefix. An
/// unknown prefix yields [`NetworkType::Unknown`] without a band plus a
/// warning; it must not fail the workbook.
fn band_for_file(name: &str) -> (Band, Option<String>) {
    let basename = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = basename.to_ascii_lowercase();
    let stem = lower.strip_suffix(".xlsx").unwrap_or(&lower);
    let key: String = stem
        .to_uppercase()
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '_')
        .collect();

    for (prefix, network_type, min_hz, max_hz) in BANDS {
        if key.starts_with(prefix) {
            return (
                Band {
                    network_type,
                    min_hz,
                    max_hz,
                },
                None,
            );
        }
    }

    (
        Band {
            network_type: NetworkType::Unknown,
            min_hz: None,
            max_hz: None,
        },
        Some(format!(
            "file {name} has an unknown GSM network prefix; imported as UNKNOWN without a band"
        )),
    )
}

fn validate_headers(file: &str, headers: &[String]) -> Result<()> {
    let present: HashSet<&str> = headers.iter().map(String::as_str).collect();
    for required in REQUIRED_HEADERS {
        if !present.contains(required) {
            return Err(IngestError::Parse(format!(
                "file {file} is missing required GSM header {required:?}"
            )));
        }
    }
    Ok(())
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
    if trimmed.is_empty() || trimmed == "-" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Parses an optional date cell, accepting Excel dates and the source's text
/// formats.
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

fn is_xlsx(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".xlsx")
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
