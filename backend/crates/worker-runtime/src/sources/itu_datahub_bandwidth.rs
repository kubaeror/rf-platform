//! Offline ITU DataHub international bandwidth import (series 242/451).
//!
//! The official ITU DataHub v3 CSV download (`codesid=242`) contains
//! `International bandwidth usage, in Mbit/s` (SeriesID 242) and
//! `International bandwidth usage per inhabitant (bit/s)` (SeriesID 451),
//! plus related per-user/per-subscription series that are not part of this
//! source. The import keeps only the two approved indicators, years 2000-2100,
//! unique in-scope countries, and finite non-negative values. It never stores
//! Notes/Source free text, raw payloads, IP addresses, UUIDs or personal data.
//!
//! Data license: CC BY-NC-SA 3.0 IGO, non-commercial/research use only, with
//! attribution and share-alike for the derived database.

use std::collections::HashSet;

use anyhow::{Result, bail};
use sqlx::PgPool;

use crate::network_refs::ImportSummary;
use crate::sources::http_cache;
use crate::sources::worldbank_bandwidth::{
    WorldBankPoint, load_in_scope_iso3, map_points_to_scope, sync_country_bandwidth_points,
    validate_iso3, validate_points,
};

pub const SOURCE: &str = "ITU_DATAHUB_BANDWIDTH";
pub const DATASET_NAME: &str = "itu-datahub-bandwidth";
pub const INDICATORS: [&str; 2] = ["IT.NET.BNDW", "IT.NET.BNDW.PC"];

const SERIES_ID_BNDW: &str = "242";
const SERIES_ID_PC: &str = "451";
const EXPECTED_HEADER: [&str; 15] = [
    "SeriesID",
    "SeriesCode",
    "Series",
    "Unit",
    "Database",
    "Year",
    "AreaName",
    "AreaCode",
    "DisaggregationGroup",
    "Disaggregation1",
    "Disaggregation2",
    "Value",
    "Notes",
    "Source",
    "LastModifiedOn",
];

/// Parses an official ITU DataHub CSV export. The export's Notes/Source fields
/// can contain unquoted line breaks; only the first 12 structural columns are
/// read and rows for unrelated series IDs are ignored. Malformed rows for the
/// two target series fail closed.
pub fn parse_itu_datahub_csv(bytes: &[u8]) -> Result<Vec<WorldBankPoint>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers = reader
        .headers()
        .map_err(|_| anyhow::anyhow!("invalid ITU DataHub CSV header"))?
        .clone();
    if headers.len() != EXPECTED_HEADER.len() {
        bail!("ITU DataHub CSV must contain the expected export columns");
    }
    for (index, (actual, expected)) in headers.iter().zip(EXPECTED_HEADER).enumerate() {
        let normalized = if index == 0 {
            actual.trim_start_matches('\u{feff}')
        } else {
            actual
        };
        if normalized != expected {
            bail!("ITU DataHub CSV header does not match the export contract");
        }
    }

    let mut points = Vec::new();
    let mut seen = HashSet::new();
    for record in reader.records() {
        let record = record.map_err(|_| anyhow::anyhow!("malformed ITU DataHub CSV row"))?;
        let series_id = record.get(0).unwrap_or_default().trim();
        let (indicator, unit) = match series_id {
            SERIES_ID_BNDW => ("IT.NET.BNDW", "Mbps"),
            SERIES_ID_PC => ("IT.NET.BNDW.PC", "bps_per_user"),
            _ => continue,
        };
        if record.len() < 12 {
            bail!("malformed ITU DataHub CSV row for series {series_id}");
        }
        let year_text = record.get(5).unwrap_or_default().trim();
        let year: i16 = year_text
            .parse()
            .map_err(|_| anyhow::anyhow!("ITU DataHub row has an invalid year"))?;
        if year < 2000 {
            continue;
        }
        if year > 2100 {
            bail!("ITU DataHub row year is outside 2000-2100");
        }
        let country_iso3 = validate_iso3(record.get(7).unwrap_or_default())
            .ok_or_else(|| anyhow::anyhow!("ITU DataHub row has an invalid AreaCode"))?;
        let raw_value = record.get(11).unwrap_or_default().trim();
        let value: f64 = raw_value
            .parse()
            .map_err(|_| anyhow::anyhow!("ITU DataHub row has an invalid value"))?;
        if !value.is_finite() || value < 0.0 {
            bail!("ITU DataHub row value must be finite and non-negative");
        }
        if !seen.insert((country_iso3.clone(), year, indicator.to_string())) {
            bail!("duplicate ITU DataHub row for {country_iso3} {year} {indicator}");
        }
        points.push(WorldBankPoint {
            country_iso3,
            year,
            indicator: indicator.to_string(),
            value,
            unit: unit.to_string(),
        });
    }
    if points.is_empty() {
        bail!("ITU DataHub CSV contains no usable bandwidth points");
    }
    Ok(points)
}

fn dataset_version(points: &[WorldBankPoint]) -> Result<String> {
    let min = points
        .iter()
        .map(|point| point.year)
        .min()
        .ok_or_else(|| anyhow::anyhow!("ITU DataHub export has no points"))?;
    let max = points
        .iter()
        .map(|point| point.year)
        .max()
        .ok_or_else(|| anyhow::anyhow!("ITU DataHub export has no points"))?;
    Ok(format!("{min}:{max}"))
}

fn require_both_indicators(points: &[WorldBankPoint]) -> Result<()> {
    for indicator in INDICATORS {
        if !points.iter().any(|point| point.indicator == indicator) {
            bail!("missing ITU DataHub points for indicator {indicator}");
        }
    }
    Ok(())
}

/// Offline import for the ITU DataHub CSV export. Dry runs parse, validate and
/// count unique in-scope points without writing. Writes require the approved
/// and enabled source gate and commit the rows plus the import audit atomically.
pub async fn import_itu_datahub_export(
    pool: &PgPool,
    bytes: &[u8],
    dry_run: bool,
) -> Result<ImportSummary> {
    let points = parse_itu_datahub_csv(bytes)?;
    validate_points(&points)?;
    require_both_indicators(&points)?;
    if dry_run {
        let mut conn = pool.acquire().await?;
        let scope = load_in_scope_iso3(&mut conn).await?;
        let mapped = map_points_to_scope(&points, &scope);
        return Ok(ImportSummary {
            accepted: mapped.len(),
            ..Default::default()
        });
    }
    if !http_cache::source_gate_open(pool, SOURCE).await? {
        bail!("source gate blocked: {SOURCE}");
    }
    let dataset_version = dataset_version(&points)?;
    let file_sha256 = http_cache::sha256_hex(bytes);
    let stats = sync_country_bandwidth_points(
        pool,
        SOURCE,
        DATASET_NAME,
        &dataset_version,
        &points,
        Some(file_sha256.as_str()),
        &INDICATORS,
    )
    .await?;
    Ok(ImportSummary {
        accepted: usize::try_from(stats.changed.max(0)).unwrap_or(0),
        ..Default::default()
    })
}
