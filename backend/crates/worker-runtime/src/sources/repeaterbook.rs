//! RepeaterBook CSV/JSON/ZIP adapter.
//!
//! Input is an admin-confirmed export. Rows become `external_sites` with
//! category `REPEATER`; the source is never allowed to write authoritative
//! UKE `stations`.

use std::io::{Cursor, Read};

use anyhow::{Context, Result};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;
use zip::ZipArchive;

use crate::heartbeat::RunStats;

const MAX_DECOMPRESSED_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Repeater {
    pub external_id: String,
    pub callsign: String,
    pub name: Option<String>,
    pub location: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub freq_tx_hz: i64,
    pub freq_rx_hz: Option<i64>,
    pub ctcss_hz: Option<f64>,
    pub mode: Option<String>,
}

#[derive(Debug, Default)]
pub struct ParseReport {
    pub repeaters: Vec<Repeater>,
    pub skipped: i64,
    pub errors: Vec<String>,
}

pub fn parse(bytes: &[u8], filename: &str) -> Result<ParseReport> {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        parse_zip(bytes)
    } else if lower.ends_with(".json") {
        parse_json(bytes)
    } else {
        parse_csv(bytes)
    }
}

fn parse_zip(bytes: &[u8]) -> Result<ParseReport> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).context("invalid ZIP archive")?;
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let name = entry.name()?.to_ascii_lowercase();
        if !(name.ends_with(".csv") || name.ends_with(".json")) {
            continue;
        }
        if entry.size() > MAX_DECOMPRESSED_BYTES {
            anyhow::bail!("ZIP entry {name} exceeds the decompression limit");
        }
        let mut data = Vec::new();
        entry
            .take(MAX_DECOMPRESSED_BYTES + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > MAX_DECOMPRESSED_BYTES {
            anyhow::bail!("ZIP entry {name} exceeds the decompression limit");
        }
        return if name.ends_with(".json") {
            parse_json(&data)
        } else {
            parse_csv(&data)
        };
    }
    anyhow::bail!("ZIP archive contains no CSV or JSON entry")
}

const FREQ_HZ_ALIASES: &[&str] = &["frequency_hz"];
const FREQ_MHZ_ALIASES: &[&str] = &["frequency", "freq", "output", "output_frequency"];
const INPUT_HZ_ALIASES: &[&str] = &["input_frequency_hz"];
const INPUT_MHZ_ALIASES: &[&str] = &["input", "input_frequency", "input_freq"];
const MIN_FREQ_HZ: f64 = 100_000.0;
const MAX_FREQ_HZ: f64 = 10_000_000_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrequencyUnit {
    Hz,
    Mhz,
}

fn parse_csv(bytes: &[u8]) -> Result<ParseReport> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers: Vec<String> = reader.headers()?.iter().map(normalize_header).collect();
    if !headers.iter().any(|h| is_callsign(h)) {
        anyhow::bail!("CSV has no callsign column");
    }
    let Some(frequency_index) =
        find_header(&headers, FREQ_HZ_ALIASES).or_else(|| find_header(&headers, FREQ_MHZ_ALIASES))
    else {
        anyhow::bail!("CSV has no frequency column");
    };
    let frequency_unit = header_unit(&headers, frequency_index);
    let input = find_header(&headers, INPUT_HZ_ALIASES)
        .or_else(|| find_header(&headers, INPUT_MHZ_ALIASES))
        .map(|index| (index, header_unit(&headers, index)));

    let mut report = ParseReport::default();
    for (row_index, row) in reader.records().enumerate() {
        let row = match row {
            Ok(row) => row,
            Err(error) => {
                report.skipped += 1;
                report
                    .errors
                    .push(format!("row {}: {error}", row_index + 2));
                continue;
            }
        };
        let get = |aliases: &[&str]| -> Option<&str> {
            find_header(&headers, aliases)
                .and_then(|index| row.get(index))
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };
        let frequency = row
            .get(frequency_index)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let input_value = input.and_then(|(index, _)| row.get(index));
        match build_repeater(
            get(&["external_id", "id"]),
            get(&["callsign", "call", "call_sign"]),
            frequency,
            frequency_unit,
            input_value,
            input.map(|(_, unit)| unit).unwrap_or(FrequencyUnit::Mhz),
            get(&["ctcss", "pl", "tone"]),
            get(&["mode"]),
            get(&["name", "description"]),
            get(&["location", "city"]),
            get(&["latitude", "lat"]),
            get(&["longitude", "lon", "lng"]),
        ) {
            Ok(Some(repeater)) => report.repeaters.push(repeater),
            Ok(None) => report.skipped += 1,
            Err(error) => {
                report.skipped += 1;
                report
                    .errors
                    .push(format!("row {}: {error}", row_index + 2));
            }
        }
    }
    Ok(report)
}

fn parse_json(bytes: &[u8]) -> Result<ParseReport> {
    let value: Value = serde_json::from_slice(bytes).context("invalid JSON")?;
    let rows = match &value {
        Value::Array(rows) => rows.as_slice(),
        Value::Object(object) => object
            .get("repeaters")
            .or_else(|| object.get("data"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| anyhow::anyhow!("JSON object has no repeaters/data array"))?,
        _ => anyhow::bail!("JSON must be an array or an object with repeaters/data"),
    };

    let mut report = ParseReport::default();
    for (index, row) in rows.iter().enumerate() {
        let get = |aliases: &[&str]| -> Option<&str> {
            aliases.iter().find_map(|alias| {
                row.get(*alias)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            })
        };
        let (frequency, frequency_unit) = json_frequency(row, FREQ_HZ_ALIASES, FREQ_MHZ_ALIASES);
        let (input, input_unit) = json_frequency(row, INPUT_HZ_ALIASES, INPUT_MHZ_ALIASES);
        match build_repeater(
            get_number(row, &["external_id", "id"]).as_deref(),
            get(&["callsign", "call", "call_sign"]),
            frequency.as_deref(),
            frequency_unit,
            input.as_deref(),
            input_unit,
            get_number(row, &["ctcss", "pl", "tone"]).as_deref(),
            get(&["mode"]),
            get(&["name", "description"]),
            get(&["location", "city"]),
            get_number(row, &["latitude", "lat"]).as_deref(),
            get_number(row, &["longitude", "lon", "lng"]).as_deref(),
        ) {
            Ok(Some(repeater)) => report.repeaters.push(repeater),
            Ok(None) => report.skipped += 1,
            Err(error) => {
                report.skipped += 1;
                report.errors.push(format!("row {}: {error}", index + 1));
            }
        }
    }
    Ok(report)
}

fn json_frequency(
    row: &Value,
    hz_aliases: &[&str],
    mhz_aliases: &[&str],
) -> (Option<String>, FrequencyUnit) {
    if let Some(value) = get_number(row, hz_aliases) {
        (Some(value), FrequencyUnit::Hz)
    } else {
        (get_number(row, mhz_aliases), FrequencyUnit::Mhz)
    }
}

fn get_number(row: &Value, aliases: &[&str]) -> Option<String> {
    aliases.iter().find_map(|alias| {
        let value = row.get(*alias)?;
        if let Some(number) = value.as_number() {
            Some(number.to_string())
        } else {
            value.as_str().map(str::to_string)
        }
    })
}

fn find_header(headers: &[String], aliases: &[&str]) -> Option<usize> {
    headers
        .iter()
        .position(|header| aliases.contains(&header.as_str()))
}

fn header_unit(headers: &[String], index: usize) -> FrequencyUnit {
    if headers[index].ends_with("_hz") {
        FrequencyUnit::Hz
    } else {
        FrequencyUnit::Mhz
    }
}

#[allow(clippy::too_many_arguments)]
fn build_repeater(
    external_id: Option<&str>,
    callsign: Option<&str>,
    frequency: Option<&str>,
    frequency_unit: FrequencyUnit,
    input: Option<&str>,
    input_unit: FrequencyUnit,
    ctcss: Option<&str>,
    mode: Option<&str>,
    name: Option<&str>,
    location: Option<&str>,
    latitude: Option<&str>,
    longitude: Option<&str>,
) -> Result<Option<Repeater>> {
    let Some(callsign) = callsign else {
        return Ok(None);
    };
    let Some(frequency) = frequency else {
        return Ok(None);
    };
    let Some(freq_tx_hz) = parse_frequency_hz(frequency, frequency_unit) else {
        return Ok(None);
    };
    let freq_rx_hz = input.and_then(|value| parse_frequency_hz(value, input_unit));
    let ctcss_hz = ctcss.and_then(parse_ctcss);
    let (lat, lon) = parse_location(latitude, longitude);

    Ok(Some(Repeater {
        external_id: external_id
            .map(str::to_string)
            .unwrap_or_else(|| format!("{callsign}:{freq_tx_hz}")),
        callsign: callsign.to_string(),
        name: name.map(str::to_string),
        location: location.map(str::to_string),
        lat,
        lon,
        freq_tx_hz,
        freq_rx_hz,
        ctcss_hz,
        mode: mode.map(str::to_string),
    }))
}

fn parse_frequency_hz(raw: &str, unit: FrequencyUnit) -> Option<i64> {
    let value: f64 = raw.trim().parse().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let hz = match unit {
        FrequencyUnit::Hz => value,
        // RepeaterBook normally exports MHz. Keep accepting unambiguous Hz
        // values in a `frequency` column, but never let 1296.000 MHz become
        // 1296 Hz.
        FrequencyUnit::Mhz => {
            if value >= 100_000.0 {
                value
            } else {
                value * 1_000_000.0
            }
        }
    }
    .round();
    (MIN_FREQ_HZ..=MAX_FREQ_HZ)
        .contains(&hz)
        .then_some(hz as i64)
}

fn parse_ctcss(raw: &str) -> Option<f64> {
    let value: f64 = raw.trim().parse().ok()?;
    (value.is_finite() && value > 0.0).then_some(value)
}

fn parse_location(lat: Option<&str>, lon: Option<&str>) -> (Option<f64>, Option<f64>) {
    let Some(lat) = lat.and_then(|value| value.parse::<f64>().ok()) else {
        return (None, None);
    };
    let Some(lon) = lon.and_then(|value| value.parse::<f64>().ok()) else {
        return (None, None);
    };
    if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
        (Some(lat), Some(lon))
    } else {
        (None, None)
    }
}

fn normalize_header(header: &str) -> String {
    header
        .trim_start_matches('\u{feff}')
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '-'], "_")
}

fn is_callsign(header: &str) -> bool {
    matches!(header, "callsign" | "call" | "call_sign")
}

/// Upsert parsed repeaters and replace each site's channels in one transaction.
pub async fn upsert(
    pool: &PgPool,
    repeaters: &[Repeater],
    license: &str,
    attribution: &str,
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;
    let mut changed = 0_i64;

    for repeater in repeaters {
        let tags = json!({
            "callsign": repeater.callsign,
            "mode": repeater.mode,
        });
        let (site_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO external_sites
                 (source, external_id, category, name, operator, location, tags,
                  license, attribution, confidence, fetched_at, updated_at)
             VALUES
                 ('REPEATERBOOK', $1, 'REPEATER', $2, $3,
                  CASE WHEN $4::float8 IS NULL OR $5::float8 IS NULL THEN NULL
                       ELSE ST_SetSRID(ST_MakePoint($5, $4), 4326)::geography END,
                  $6::jsonb, $7, $8, 'MEDIUM', now(), now())
             ON CONFLICT (source, external_id) DO UPDATE
             SET name = EXCLUDED.name,
                 operator = EXCLUDED.operator,
                 location = EXCLUDED.location,
                 tags = EXCLUDED.tags,
                 license = EXCLUDED.license,
                 attribution = EXCLUDED.attribution,
                 confidence = EXCLUDED.confidence,
                 fetched_at = now(),
                 updated_at = now()
             RETURNING id",
        )
        .bind(&repeater.external_id)
        .bind(&repeater.name)
        .bind(&repeater.callsign)
        .bind(repeater.lat)
        .bind(repeater.lon)
        .bind(tags)
        .bind(license)
        .bind(attribution)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query("DELETE FROM external_site_channels WHERE site_id = $1")
            .bind(site_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO external_site_channels
                 (site_id, freq_tx_hz, freq_rx_hz, mode, ctcss_hz, status)
             VALUES ($1, $2, $3, $4, $5, 'UNKNOWN')",
        )
        .bind(site_id)
        .bind(repeater.freq_tx_hz)
        .bind(repeater.freq_rx_hz)
        .bind(&repeater.mode)
        .bind(repeater.ctcss_hz)
        .execute(&mut *tx)
        .await?;
        changed += 1;
    }

    tx.commit().await?;
    Ok(RunStats {
        seen: repeaters.len() as i64,
        changed,
        skipped: false,
    })
}
