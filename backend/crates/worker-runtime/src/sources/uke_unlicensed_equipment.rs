//! UKE register of radio equipment used without a licence (B4).
//!
//! The source is a flat ZIP with four OOXML workbooks (one per mobile network
//! operator). Each workbook has a small `Wpisy` sheet (register entries) and a
//! very large `Warunki wykorzystania` sheet (station conditions, 766k rows in
//! total). Entries are collected and upserted first; station rows are streamed
//! from a blocking parser to the async writer through a bounded channel so the
//! whole sheet never has to be materialized in memory.
//!
//! Register entries are never pruned: the snapshot only contains `aktualny`
//! rows and a vanished entry would otherwise lose its history. Stations *are*
//! pruned when the new snapshot is at least half the size of the current
//! source, which protects against a truncated download.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use reqwest::header::{
    ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER, USER_AGENT,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;
use crate::xlsx_stream::{Cell, Workbook};

const SOURCE: &str = "UKE_UNLICENSED_EQUIPMENT";
const LICENSE: &str = "CC BY 4.0";
const ATTRIBUTION: &str = "Urząd Komunikacji Elektronicznej";
const CONFIDENCE: &str = "HIGH";
const USER_AGENT_VALUE: &str = "rf-platform-uke-unlicensed-equipment/0.1";
const ENTRY_BATCH_SIZE: usize = 500;
const STATION_BATCH_SIZE: usize = 500;
const STATION_CHANNEL_CAPACITY: usize = 8;
const DOWNLOAD_TIMEOUT_SECS: u64 = 600;
const MAX_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_EXTRACTED_BYTES: u64 = 4 * 1024 * 1024 * 1024;

const MIN_LON: f64 = 13.5;
const MAX_LON: f64 = 24.5;
const MIN_LAT: f64 = 48.5;
const MAX_LAT: f64 = 55.5;

const WPISY_HEADERS: [&str; 11] = [
    "Nr kolejny wpisu",
    "Data otrzymania wniosku",
    "Data dokonania wpisu",
    "Nazwa Podmiotu",
    "Adres podmiotu",
    "Forma prawna",
    "Nr decyzji w sprawie rezerwacji częstotliwości",
    "Przewidywana data rozpoczęcia używania",
    "Nr wpływu",
    "Nr alternatywny",
    "Status",
];

const WARUNKI_HEADERS: [&str; 35] = [
    "Nr alternatywny",
    "Numer operatora",
    "Data wniosku operatora",
    "Nr alternatywny wniosku",
    "Nr modyfikacji",
    "Rodzaj wniosku",
    "Id stacji",
    "Nazwa stacji",
    "Miejscowość",
    "Ulica",
    "Nr domu",
    "Dodatkowy opis lokalizacji",
    "Dł geogr.",
    "Szer. geogr.",
    "H terenu",
    "AAS",
    "NCC",
    "LAC",
    "MNC",
    "Kod GUS",
    "Rodzaj systemu komórki",
    "Typ komórki",
    "H anteny",
    "Polaryzacja",
    "ERP",
    "DSB",
    "Chka poz",
    "Chka pion",
    "Azymut",
    "Elewacja",
    "Dl geogr. śr.",
    "Szer. geogr. śr.",
    "R obszaru",
    "Urządzenia",
    "Dane kanału (P) lub lub dane zakresu (Z)",
];

/// One register entry from `Wpisy`.
#[derive(Debug, Clone, PartialEq)]
pub struct EquipmentEntry {
    pub external_id: String,
    pub entry_no: Option<String>,
    pub entity_name: String,
    pub entity_address: Option<String>,
    pub legal_form: Option<String>,
    pub status: String,
    pub decision_text: Option<String>,
    pub application_no: Option<String>,
    pub entry_date: Option<NaiveDate>,
    pub planned_use_start_date: Option<NaiveDate>,
    pub raw: Value,
}

/// One station/sector/band row from `Warunki wykorzystania`.
#[derive(Debug, Clone, PartialEq)]
pub struct EquipmentStation {
    pub external_id: String,
    pub equipment_external_id: String,
    pub operator_no: Option<String>,
    pub station_id: Option<String>,
    pub modification_no: Option<String>,
    pub request_type: Option<String>,
    pub application_date: Option<NaiveDate>,
    pub station_name: Option<String>,
    pub city: Option<String>,
    pub street: Option<String>,
    pub house_no: Option<String>,
    pub gus_code: Option<String>,
    pub system_type: Option<String>,
    pub cell_type: Option<String>,
    pub antenna_height_m: Option<f64>,
    pub polarization: Option<String>,
    pub erp: Option<f64>,
    pub azimuth_deg: Option<f64>,
    pub elevation_deg: Option<f64>,
    pub area_radius_km: Option<f64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub equipment: Value,
    pub frequency_specs: Value,
    pub raw: Value,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ParseStats {
    pub entries: usize,
    pub stations: usize,
    pub quarantined_frequency_tokens: usize,
    pub skipped_rows: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StationParseStats {
    pub stations: usize,
    pub quarantined_frequency_tokens: usize,
    pub skipped_rows: usize,
}

struct ExtractedWorkbook {
    name: String,
    file: NamedTempFile,
}

/// Extracted inner workbooks. Keeping them on disk lets the entry pass and the
/// station pass reuse the same extracted files without unzipping twice.
pub struct EquipmentArchive {
    workbooks: Vec<ExtractedWorkbook>,
}

impl EquipmentArchive {
    /// Extracts every `*.xlsx` member of the outer ZIP to a temporary file.
    pub fn open(zip_path: &Path) -> Result<Self> {
        let file = File::open(zip_path)
            .with_context(|| format!("could not open UKE equipment ZIP {zip_path:?}"))?;
        let mut archive = zip::ZipArchive::new(BufReader::new(file))
            .context("invalid UKE equipment ZIP archive")?;
        let mut workbooks = Vec::new();
        let mut extracted_bytes = 0u64;

        for index in 0..archive.len() {
            let mut member = archive
                .by_index(index)
                .with_context(|| format!("could not read UKE equipment ZIP member {index}"))?;
            if member.is_dir() {
                continue;
            }
            let name = member
                .name()
                .with_context(|| format!("invalid UKE equipment ZIP member {index}"))?
                .into_owned();
            if !name.to_ascii_lowercase().ends_with(".xlsx") {
                continue;
            }
            let size = member.size();
            extracted_bytes = extracted_bytes
                .checked_add(size)
                .ok_or_else(|| anyhow!("UKE equipment archive size overflow"))?;
            if extracted_bytes > MAX_EXTRACTED_BYTES {
                bail!("UKE equipment archive exceeds the extracted size limit");
            }

            let mut temp = NamedTempFile::new()
                .context("could not create a temporary file for an inner XLSX")?;
            std::io::copy(&mut member, temp.as_file_mut())
                .with_context(|| format!("could not extract {name:?} from the UKE archive"))?;
            tracing::info!(file = %name, bytes = size, "extracted UKE equipment workbook");
            workbooks.push(ExtractedWorkbook { name, file: temp });
        }

        if workbooks.is_empty() {
            bail!("UKE equipment archive contains no XLSX workbooks");
        }
        Ok(Self { workbooks })
    }

    /// Reads all `Wpisy` rows. The sheet is small enough to collect.
    pub fn parse_entries(&self) -> Result<Vec<EquipmentEntry>> {
        let mut entries = Vec::new();
        for workbook in &self.workbooks {
            let file = File::open(workbook.file.path())
                .with_context(|| format!("could not reopen extracted {}", workbook.name))?;
            let mut xlsx = Workbook::open(BufReader::new(file))
                .with_context(|| format!("invalid workbook {}", workbook.name))?;
            let mut columns: Option<EntryColumns> = None;

            xlsx.for_each_row("Wpisy", |index, cells| {
                if columns.is_none() {
                    columns = Some(EntryColumns::new(&cells)?);
                    return Ok(());
                }
                let columns = columns.as_ref().expect("columns initialized");
                if cells.iter().all(Cell::is_empty) {
                    return Ok(());
                }
                if let Some(entry) = columns.parse(&cells) {
                    entries.push(entry);
                } else {
                    tracing::warn!(
                        workbook = %workbook.name,
                        row = index,
                        "skipping UKE equipment entry without an alternative number or name"
                    );
                }
                Ok(())
            })?;
        }
        Ok(entries)
    }

    /// Streams `Warunki wykorzystania` rows one at a time.
    pub fn for_each_station<F>(&self, mut f: F) -> Result<StationParseStats>
    where
        F: FnMut(EquipmentStation) -> Result<()>,
    {
        let mut stats = StationParseStats::default();
        for workbook in &self.workbooks {
            let file = File::open(workbook.file.path())
                .with_context(|| format!("could not reopen extracted {}", workbook.name))?;
            let mut xlsx = Workbook::open(BufReader::new(file))
                .with_context(|| format!("invalid workbook {}", workbook.name))?;
            let mut columns: Option<StationColumns> = None;

            xlsx.for_each_row("Warunki wykorzystania", |index, cells| {
                if columns.is_none() {
                    columns = Some(StationColumns::new(&cells)?);
                    return Ok(());
                }
                let columns = columns.as_ref().expect("columns initialized");
                if cells.iter().all(Cell::is_empty) {
                    return Ok(());
                }
                match columns.parse(&cells) {
                    Some((station, quarantined)) => {
                        stats.stations += 1;
                        stats.quarantined_frequency_tokens += quarantined;
                        f(station)?;
                    }
                    None => {
                        stats.skipped_rows += 1;
                        tracing::warn!(
                            workbook = %workbook.name,
                            row = index,
                            "skipping UKE equipment station without an alternative number or station id"
                        );
                    }
                }
                Ok(())
            })?;
        }
        Ok(stats)
    }

    /// Streams stations in bounded batches suitable for one SQL statement.
    pub fn for_each_station_batched<F>(
        &self,
        batch_size: usize,
        mut f: F,
    ) -> Result<StationParseStats>
    where
        F: FnMut(Vec<EquipmentStation>) -> Result<()>,
    {
        let batch_size = batch_size.max(1);
        let mut batch = Vec::with_capacity(batch_size);
        let stats = self.for_each_station(|station| {
            batch.push(station);
            if batch.len() >= batch_size {
                f(std::mem::take(&mut batch))?;
                batch.reserve(batch_size);
            }
            Ok(())
        })?;
        if !batch.is_empty() {
            f(batch)?;
        }
        Ok(stats)
    }
}

/// Parses an equipment ZIP with callbacks: every entry is emitted first, then
/// stations are streamed one by one.
pub fn parse_workbook<F, G>(
    zip_path: &Path,
    mut on_entry: F,
    mut on_station: G,
) -> Result<ParseStats>
where
    F: FnMut(EquipmentEntry) -> Result<()>,
    G: FnMut(EquipmentStation) -> Result<()>,
{
    let archive = EquipmentArchive::open(zip_path)?;
    let entries = archive.parse_entries()?;
    let mut stats = ParseStats {
        entries: entries.len(),
        ..ParseStats::default()
    };
    for entry in entries {
        on_entry(entry)?;
    }
    let station_stats = archive.for_each_station(&mut on_station)?;
    stats.stations = station_stats.stations;
    stats.quarantined_frequency_tokens = station_stats.quarantined_frequency_tokens;
    stats.skipped_rows = station_stats.skipped_rows;
    Ok(stats)
}

struct EntryColumns {
    entry_no: Option<usize>,
    entry_date: Option<usize>,
    entity_name: usize,
    entity_address: Option<usize>,
    legal_form: Option<usize>,
    decision_text: Option<usize>,
    planned_use_start_date: Option<usize>,
    application_no: Option<usize>,
    external_id: usize,
}

impl EntryColumns {
    fn new(header: &[Cell]) -> Result<Self> {
        let find = |name: &str| find_header(header, name);
        let external_id = find("Nr alternatywny")
            .ok_or_else(|| anyhow!("UKE equipment Wpisy sheet has no Nr alternatywny column"))?;
        let entity_name = find("Nazwa Podmiotu")
            .ok_or_else(|| anyhow!("UKE equipment Wpisy sheet has no Nazwa Podmiotu column"))?;
        Ok(Self {
            entry_no: find("Nr kolejny wpisu"),
            entry_date: find("Data dokonania wpisu"),
            entity_name,
            entity_address: find("Adres podmiotu"),
            legal_form: find("Forma prawna"),
            decision_text: find("Nr decyzji w sprawie rezerwacji częstotliwości"),
            planned_use_start_date: find("Przewidywana data rozpoczęcia używania"),
            application_no: find("Nr wpływu"),
            external_id,
        })
    }

    fn parse(&self, cells: &[Cell]) -> Option<EquipmentEntry> {
        let external_id = cell_text(cells.get(self.external_id))?;
        let entity_name = cell_text(cells.get(self.entity_name))?;
        let raw = raw_row(&WPISY_HEADERS, cells);
        Some(EquipmentEntry {
            external_id,
            entry_no: self.entry_no.and_then(|index| cell_text(cells.get(index))),
            entity_name,
            entity_address: self
                .entity_address
                .and_then(|index| cell_text(cells.get(index))),
            legal_form: self
                .legal_form
                .and_then(|index| cell_text(cells.get(index))),
            status: "aktualny".to_string(),
            decision_text: self
                .decision_text
                .and_then(|index| cell_text(cells.get(index))),
            application_no: self
                .application_no
                .and_then(|index| cell_text(cells.get(index))),
            entry_date: self
                .entry_date
                .and_then(|index| cell_date(cells.get(index))),
            planned_use_start_date: self
                .planned_use_start_date
                .and_then(|index| cell_date(cells.get(index))),
            raw,
        })
    }
}

struct StationColumns {
    external_id: usize,
    operator_no: Option<usize>,
    application_date: Option<usize>,
    modification_no: Option<usize>,
    request_type: Option<usize>,
    station_id: usize,
    station_name: Option<usize>,
    city: Option<usize>,
    street: Option<usize>,
    house_no: Option<usize>,
    longitude: usize,
    latitude: usize,
    gus_code: Option<usize>,
    system_type: Option<usize>,
    cell_type: Option<usize>,
    antenna_height: Option<usize>,
    polarization: Option<usize>,
    erp: Option<usize>,
    azimuth: Option<usize>,
    elevation: Option<usize>,
    area_radius: Option<usize>,
    equipment: Option<usize>,
    frequency_start: usize,
}

impl StationColumns {
    fn new(header: &[Cell]) -> Result<Self> {
        let find = |name: &str| find_header(header, name);
        let external_id = find("Nr alternatywny")
            .ok_or_else(|| anyhow!("UKE equipment Warunki sheet has no Nr alternatywny column"))?;
        let station_id = find("Id stacji")
            .ok_or_else(|| anyhow!("UKE equipment Warunki sheet has no Id stacji column"))?;
        let longitude = find("Dł geogr.")
            .ok_or_else(|| anyhow!("UKE equipment Warunki sheet has no Dł geogr. column"))?;
        let latitude = find("Szer. geogr.")
            .ok_or_else(|| anyhow!("UKE equipment Warunki sheet has no Szer. geogr. column"))?;
        let frequency_start =
            find("Dane kanału (P) lub lub dane zakresu (Z)").unwrap_or(header.len());
        Ok(Self {
            external_id,
            operator_no: find("Numer operatora"),
            application_date: find("Data wniosku operatora"),
            modification_no: find("Nr modyfikacji"),
            request_type: find("Rodzaj wniosku"),
            station_id,
            station_name: find("Nazwa stacji"),
            city: find("Miejscowość"),
            street: find("Ulica"),
            house_no: find("Nr domu"),
            longitude,
            latitude,
            gus_code: find("Kod GUS"),
            system_type: find("Rodzaj systemu komórki"),
            cell_type: find("Typ komórki"),
            antenna_height: find("H anteny"),
            polarization: find("Polaryzacja"),
            erp: find("ERP"),
            azimuth: find("Azymut"),
            elevation: find("Elewacja"),
            area_radius: find("R obszaru"),
            equipment: find("Urządzenia"),
            frequency_start,
        })
    }

    fn parse(&self, cells: &[Cell]) -> Option<(EquipmentStation, usize)> {
        let equipment_external_id = cell_text(cells.get(self.external_id))?;
        let station_id = cell_text(cells.get(self.station_id))?;
        let modification_no = self
            .modification_no
            .and_then(|index| cell_text(cells.get(index)));
        let system_type = self
            .system_type
            .and_then(|index| cell_text(cells.get(index)));
        let longitude = cell_coordinate(cells.get(self.longitude), MIN_LON, MAX_LON);
        let latitude = cell_coordinate(cells.get(self.latitude), MIN_LAT, MAX_LAT);
        let (frequency_specs, quarantined) = parse_frequency_specs(cells, self.frequency_start);
        let frequency_json = Value::Array(frequency_specs);
        let external_id = station_external_id(
            &equipment_external_id,
            &station_id,
            modification_no.as_deref(),
            system_type.as_deref(),
            longitude,
            latitude,
            &frequency_json,
        );

        let mut raw = raw_row(&WARUNKI_HEADERS, cells);
        if !quarantined.is_empty()
            && let Value::Object(map) = &mut raw
        {
            map.insert(
                "quarantined_frequency_tokens".to_string(),
                Value::Array(
                    quarantined
                        .iter()
                        .map(|token| Value::String(token.clone()))
                        .collect(),
                ),
            );
        }

        let station = EquipmentStation {
            external_id,
            equipment_external_id,
            operator_no: self
                .operator_no
                .and_then(|index| cell_text(cells.get(index))),
            station_id: Some(station_id),
            modification_no,
            request_type: self
                .request_type
                .and_then(|index| cell_text(cells.get(index))),
            application_date: self
                .application_date
                .and_then(|index| cell_date(cells.get(index))),
            station_name: self
                .station_name
                .and_then(|index| cell_text(cells.get(index))),
            city: self.city.and_then(|index| cell_text(cells.get(index))),
            street: self.street.and_then(|index| cell_text(cells.get(index))),
            house_no: self.house_no.and_then(|index| cell_text(cells.get(index))),
            gus_code: self.gus_code.and_then(|index| gus_code(cells.get(index))),
            system_type,
            cell_type: self.cell_type.and_then(|index| cell_text(cells.get(index))),
            antenna_height_m: self
                .antenna_height
                .and_then(|index| cell_number(cells.get(index))),
            polarization: self
                .polarization
                .and_then(|index| cell_text(cells.get(index))),
            erp: self.erp.and_then(|index| cell_number(cells.get(index))),
            azimuth_deg: self.azimuth.and_then(|index| cell_number(cells.get(index))),
            elevation_deg: self
                .elevation
                .and_then(|index| cell_number(cells.get(index))),
            area_radius_km: self
                .area_radius
                .and_then(|index| cell_number(cells.get(index))),
            latitude,
            longitude,
            equipment: self
                .equipment
                .map(|index| parse_equipment(cells.get(index)))
                .unwrap_or_else(|| Value::Array(Vec::new())),
            frequency_specs: frequency_json,
            raw,
        };
        Some((station, quarantined.len()))
    }
}

fn find_header(header: &[Cell], name: &str) -> Option<usize> {
    header.iter().position(|cell| {
        cell.as_text()
            .is_some_and(|value| normalize_header(&value) == name)
    })
}

fn normalize_header(raw: &str) -> String {
    raw.replace(['\u{feff}', '\u{a0}'], " ").trim().to_string()
}

fn cell_text(cell: Option<&Cell>) -> Option<String> {
    let value = cell?.as_text()?.replace('\u{a0}', " ");
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn cell_number(cell: Option<&Cell>) -> Option<f64> {
    let value = cell?.as_f64()?;
    value.is_finite().then_some(value)
}

fn cell_date(cell: Option<&Cell>) -> Option<NaiveDate> {
    let cell = cell?;
    if let Some(serial) = cell.as_f64() {
        if serial.is_finite() && serial >= 1.0 {
            let days = serial.floor() as i64;
            let epoch = NaiveDate::from_ymd_opt(1899, 12, 30)?;
            return epoch.checked_add_signed(chrono::Duration::days(days));
        }
        return None;
    }
    let value = cell.as_text()?;
    let value = value.trim();
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(value, "%d.%m.%Y"))
        .ok()
}

fn gus_code(cell: Option<&Cell>) -> Option<String> {
    let value = cell_text(cell)?;
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    Some(format!("{digits:0>7}"))
}

/// Parses packed DDMMSS (`195949` -> 19.9969444) and rejects points outside the
/// supplied bounding box.
fn cell_coordinate(cell: Option<&Cell>, min: f64, max: f64) -> Option<f64> {
    let raw = cell?.as_f64()?;
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    let packed = raw.round() as i64;
    let degrees = packed / 10_000;
    let minutes = (packed / 100) % 100;
    let seconds = packed % 100;
    if !(0..60).contains(&minutes) || !(0..60).contains(&seconds) {
        return None;
    }
    let value = degrees as f64 + minutes as f64 / 60.0 + seconds as f64 / 3600.0;
    (min..=max).contains(&value).then_some(value)
}

fn parse_equipment(cell: Option<&Cell>) -> Value {
    let Some(text) = cell_text(cell) else {
        return Value::Array(Vec::new());
    };
    let mut equipment = Vec::new();
    for item in text.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let mut parts = item.splitn(2, '|');
        let model = parts.next().unwrap_or_default().trim();
        let manufacturer = parts
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if model.is_empty() {
            continue;
        }
        equipment.push(json!({
            "model": model,
            "manufacturer": manufacturer,
        }));
    }
    Value::Array(equipment)
}

fn parse_frequency_specs(cells: &[Cell], start: usize) -> (Vec<Value>, Vec<String>) {
    let mut specs = Vec::new();
    let mut quarantined = Vec::new();
    for cell in cells.iter().skip(start) {
        let Some(text) = cell.as_text() else {
            continue;
        };
        let token = text.trim();
        if token.is_empty() {
            continue;
        }
        match parse_frequency_token(token) {
            Some(spec) => specs.push(spec),
            None => quarantined.push(token.to_string()),
        }
    }
    (specs, quarantined)
}

fn parse_frequency_token(raw: &str) -> Option<Value> {
    let mut prefix = raw.chars();
    let kind = prefix.next()?;
    if prefix.next()? != ',' {
        return None;
    }
    let fields: Vec<&str> = raw.split(',').map(str::trim).collect();
    match kind {
        'Z' if fields.len() == 8 => {
            let mut numbers = [0.0f64; 6];
            for (slot, field) in numbers.iter_mut().zip(&fields[1..7]) {
                *slot = field.parse::<f64>().ok()?;
                if !slot.is_finite() {
                    return None;
                }
            }
            if fields[7].is_empty() {
                return None;
            }
            Some(json!({
                "type": "Z",
                "low1": numbers[0],
                "high1": numbers[1],
                "low2": numbers[2],
                "high2": numbers[3],
                "center1": numbers[4],
                "center2": numbers[5],
                "flag": fields[7],
            }))
        }
        'P' if fields.len() == 3 => {
            if fields[1].is_empty() || fields[2].is_empty() {
                return None;
            }
            Some(json!({
                "type": "P",
                "channel": fields[1],
                "flag": fields[2],
            }))
        }
        _ => None,
    }
}

fn station_external_id(
    equipment_external_id: &str,
    station_id: &str,
    modification_no: Option<&str>,
    system_type: Option<&str>,
    longitude: Option<f64>,
    latitude: Option<f64>,
    frequency_specs: &Value,
) -> String {
    let longitude = longitude
        .map(|value| format!("{value:.7}"))
        .unwrap_or_default();
    let latitude = latitude
        .map(|value| format!("{value:.7}"))
        .unwrap_or_default();
    let frequency = serde_json::to_string(frequency_specs).unwrap_or_default();
    let input = format!(
        "{}|{}|{}|{}|{}|{}|{}",
        equipment_external_id,
        station_id,
        modification_no.unwrap_or_default(),
        system_type.unwrap_or_default(),
        longitude,
        latitude,
        frequency,
    );
    hex::encode(Sha256::digest(input.as_bytes()))
}

fn raw_row(headers: &[&str], cells: &[Cell]) -> Value {
    let mut raw = Map::new();
    for (index, header) in headers.iter().enumerate() {
        let Some(cell) = cells.get(index) else {
            continue;
        };
        let value = cell.to_json();
        if !value.is_null() {
            raw.insert((*header).to_string(), value);
        }
    }
    Value::Object(raw)
}

/// Upserts register entries and returns the number of unique rows.
pub async fn upsert_entries(
    pool: &PgPool,
    entries: &[EquipmentEntry],
    now: DateTime<Utc>,
) -> Result<usize> {
    let mut by_id: BTreeMap<&str, &EquipmentEntry> = BTreeMap::new();
    for entry in entries {
        by_id.insert(&entry.external_id, entry);
    }
    let unique: Vec<&EquipmentEntry> = by_id.into_values().collect();

    let mut tx = pool.begin().await?;
    for chunk in unique.chunks(ENTRY_BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_equipment
                 (source, external_id, entity_name, entity_address, legal_form, status,
                  decision_text, application_no, entry_date, planned_use_start_date,
                  license, attribution, confidence, raw, fetched_at, updated_at)
             ",
        );
        query.push_values(chunk, |mut row, entry| {
            row.push_bind(SOURCE)
                .push_bind(&entry.external_id)
                .push_bind(&entry.entity_name)
                .push_bind(&entry.entity_address)
                .push_bind(&entry.legal_form)
                .push_bind(&entry.status)
                .push_bind(&entry.decision_text)
                .push_bind(&entry.application_no)
                .push_bind(entry.entry_date)
                .push_bind(entry.planned_use_start_date)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(CONFIDENCE)
                .push_bind(&entry.raw)
                .push_bind(now)
                .push_bind(now);
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 entity_name = EXCLUDED.entity_name, \
                 entity_address = EXCLUDED.entity_address, \
                 legal_form = EXCLUDED.legal_form, \
                 status = EXCLUDED.status, \
                 decision_text = EXCLUDED.decision_text, \
                 application_no = EXCLUDED.application_no, \
                 entry_date = EXCLUDED.entry_date, \
                 planned_use_start_date = EXCLUDED.planned_use_start_date, \
                 license = EXCLUDED.license, \
                 attribution = EXCLUDED.attribution, \
                 confidence = EXCLUDED.confidence, \
                 raw = EXCLUDED.raw, \
                 fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now()",
        );
        query.build().execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(unique.len())
}

pub async fn load_entry_ids(pool: &PgPool) -> Result<HashMap<String, Uuid>> {
    let rows: Vec<(String, Uuid)> =
        sqlx::query_as("SELECT external_id, id FROM external_equipment WHERE source = $1")
            .bind(SOURCE)
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StationBatchStats {
    pub written: usize,
    pub orphans: usize,
}

/// Upserts one bounded batch of stations. Stations whose register entry is not
/// in `entry_ids` are counted and skipped instead of failing the import.
pub async fn upsert_station_batch(
    pool: &PgPool,
    entry_ids: &HashMap<String, Uuid>,
    stations: &[EquipmentStation],
    now: DateTime<Utc>,
) -> Result<StationBatchStats> {
    let mut by_id: BTreeMap<&str, (&Uuid, &EquipmentStation)> = BTreeMap::new();
    let mut stats = StationBatchStats::default();
    for station in stations {
        let Some(equipment_id) = entry_ids.get(&station.equipment_external_id) else {
            stats.orphans += 1;
            continue;
        };
        by_id.insert(&station.external_id, (equipment_id, station));
    }
    let rows: Vec<(&Uuid, &EquipmentStation)> = by_id.into_values().collect();
    if rows.is_empty() {
        return Ok(stats);
    }

    let mut query = QueryBuilder::<Postgres>::new(
        "INSERT INTO external_equipment_stations
             (equipment_id, source, external_id, operator_no, station_id, station_name,
              city, street, house_no, gus_code, system_type, cell_type, antenna_height_m,
              polarization, erp, azimuth_deg, elevation_deg, area_radius_km, latitude,
              longitude, location, equipment, frequency_specs, raw, fetched_at, updated_at)
         ",
    );
    query.push_values(&rows, |mut row, (equipment_id, station)| {
        row.push_bind(**equipment_id)
            .push_bind(SOURCE)
            .push_bind(&station.external_id)
            .push_bind(&station.operator_no)
            .push_bind(&station.station_id)
            .push_bind(&station.station_name)
            .push_bind(&station.city)
            .push_bind(&station.street)
            .push_bind(&station.house_no)
            .push_bind(&station.gus_code)
            .push_bind(&station.system_type)
            .push_bind(&station.cell_type)
            .push_bind(station.antenna_height_m)
            .push_bind(&station.polarization)
            .push_bind(station.erp)
            .push_bind(station.azimuth_deg)
            .push_bind(station.elevation_deg)
            .push_bind(station.area_radius_km)
            .push_bind(station.latitude)
            .push_bind(station.longitude);
        match (station.longitude, station.latitude) {
            (Some(longitude), Some(latitude)) => {
                row.push("ST_SetSRID(ST_MakePoint(")
                    .push_bind_unseparated(longitude)
                    .push_unseparated(", ")
                    .push_bind_unseparated(latitude)
                    .push_unseparated("), 4326)::geography");
            }
            _ => {
                row.push("NULL");
            }
        }
        row.push_bind(&station.equipment)
            .push_bind(&station.frequency_specs)
            .push_bind(&station.raw)
            .push_bind(now)
            .push_bind(now);
    });
    query.push(
        " ON CONFLICT (source, external_id) DO UPDATE SET \
             equipment_id = EXCLUDED.equipment_id, \
             operator_no = EXCLUDED.operator_no, \
             station_id = EXCLUDED.station_id, \
             station_name = EXCLUDED.station_name, \
             city = EXCLUDED.city, \
             street = EXCLUDED.street, \
             house_no = EXCLUDED.house_no, \
             gus_code = EXCLUDED.gus_code, \
             system_type = EXCLUDED.system_type, \
             cell_type = EXCLUDED.cell_type, \
             antenna_height_m = EXCLUDED.antenna_height_m, \
             polarization = EXCLUDED.polarization, \
             erp = EXCLUDED.erp, \
             azimuth_deg = EXCLUDED.azimuth_deg, \
             elevation_deg = EXCLUDED.elevation_deg, \
             area_radius_km = EXCLUDED.area_radius_km, \
             latitude = EXCLUDED.latitude, \
             longitude = EXCLUDED.longitude, \
             location = EXCLUDED.location, \
             equipment = EXCLUDED.equipment, \
             frequency_specs = EXCLUDED.frequency_specs, \
             raw = EXCLUDED.raw, \
             fetched_at = EXCLUDED.fetched_at, \
             updated_at = now()",
    );
    query.build().execute(pool).await?;
    stats.written = rows.len();
    Ok(stats)
}

/// Refreshes the denormalized station count for every entry of this source.
pub async fn update_station_counts(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "UPDATE external_equipment
         SET station_count = (
             SELECT count(*)::integer
             FROM external_equipment_stations station
             WHERE station.equipment_id = external_equipment.id
         )
         WHERE source = $1",
    )
    .bind(SOURCE)
    .execute(pool)
    .await?;
    Ok(())
}

/// Deletes stations missing from the new snapshot, but only when the snapshot is
/// at least half as large as the current source. Returns the number of pruned
/// rows.
pub async fn prune_stations(
    pool: &PgPool,
    run_start: DateTime<Utc>,
    new_stations: usize,
    existing_stations: i64,
) -> Result<u64> {
    if existing_stations == 0 {
        return Ok(0);
    }
    if (new_stations as i64) * 2 < existing_stations {
        tracing::warn!(
            new_stations,
            existing_stations,
            "skipping UKE equipment station prune: snapshot is smaller than half the current rows"
        );
        return Ok(0);
    }
    let pruned = sqlx::query(
        "DELETE FROM external_equipment_stations
         WHERE source = $1 AND fetched_at < $2",
    )
    .bind(SOURCE)
    .bind(run_start)
    .execute(pool)
    .await?
    .rows_affected();
    if pruned > 0 {
        tracing::info!(pruned, "pruned stale UKE equipment stations");
    }
    Ok(pruned)
}

/// Convenience upsert for small snapshots and tests. Production uses the
/// streaming path in [`run`].
pub async fn upsert(
    pool: &PgPool,
    entries: &[EquipmentEntry],
    stations: &[EquipmentStation],
    run_start: DateTime<Utc>,
) -> Result<RunStats> {
    let entry_count = upsert_entries(pool, entries, run_start).await?;
    let entry_ids = load_entry_ids(pool).await?;
    let existing: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_equipment_stations WHERE source = $1")
            .bind(SOURCE)
            .fetch_one(pool)
            .await?;

    let mut written = 0usize;
    let mut orphans = 0usize;
    for batch in stations.chunks(STATION_BATCH_SIZE) {
        let stats = upsert_station_batch(pool, &entry_ids, batch, run_start).await?;
        written += stats.written;
        orphans += stats.orphans;
    }
    let pruned = prune_stations(pool, run_start, written, existing).await?;
    update_station_counts(pool).await?;
    tracing::info!(
        entries = entry_count,
        stations = written,
        orphans,
        pruned,
        "UKE equipment snapshot upserted"
    );

    Ok(RunStats {
        seen: (entry_count + written) as i64,
        changed: (entry_count + written) as i64,
        skipped: false,
    })
}

/// Downloads the equipment ZIP, streams it to a temporary file while hashing,
/// parses the extracted workbooks and imports them.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow!("UKE_UNLICENSED_EQUIPMENT has no bulk source URL"))?;
    let now = Utc::now();
    let request_key = http_cache::redacted_key("uke_unlicensed_equipment", &["resource"]);
    let budget = fetch_runtime::reserve_budget(pool, SOURCE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "UKE_UNLICENSED_EQUIPMENT budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!("UKE_UNLICENSED_EQUIPMENT request is in cache backoff; skipping fetch");
        return Ok(Some(RunStats::default()));
    }
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, &request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(DOWNLOAD_TIMEOUT_SECS))
        .user_agent(USER_AGENT_VALUE)
        .build()?;
    let mut request = client.get(url).header(USER_AGENT, USER_AGENT_VALUE);
    if let Some(etag) = conditional.etag.as_deref() {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = conditional.last_modified.as_deref() {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }

    let mut response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("UKE equipment request failed: {}", error.without_url());
            if let Err(cache_error) = http_cache::record_error(
                pool,
                SOURCE,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await
            {
                tracing::error!(%cache_error, "UKE equipment cache error write failed");
            }
            anyhow::bail!("{message}");
        }
    };
    let status = response.status();
    let etag = header_value(&response, ETAG);
    let last_modified = header_value(&response, LAST_MODIFIED);

    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, SOURCE, &request_key, now).await?;
        return Ok(Some(RunStats::default()));
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok());
        let next = fetch_runtime::policy::parse_retry_after(retry_after, now)
            .or(Some(now + chrono::Duration::seconds(60)));
        let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            fetch_runtime::ErrorStatus::RateLimited
        } else {
            fetch_runtime::ErrorStatus::Error
        };
        http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            error_status,
            &format!("UKE equipment HTTP {status}"),
            next,
        )
        .await?;
        anyhow::bail!("UKE equipment rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("UKE equipment HTTP {status}"),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await?;
        anyhow::bail!("UKE equipment fetch failed: HTTP {status}");
    }

    let processed = async {
        if response
            .content_length()
            .is_some_and(|length| length > MAX_ARCHIVE_BYTES)
        {
            bail!("UKE equipment response exceeds the size limit");
        }

        let download = NamedTempFile::new()
            .context("could not create a temporary file for the UKE equipment ZIP")?;
        let std_file = download
            .as_file()
            .try_clone()
            .context("could not clone the UKE equipment temporary file")?;
        let mut output = tokio::fs::File::from_std(std_file);
        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|error| {
            anyhow::anyhow!("UKE equipment body read failed: {}", error.without_url())
        })? {
            downloaded = downloaded
                .checked_add(chunk.len() as u64)
                .ok_or_else(|| anyhow!("UKE equipment download size overflow"))?;
            if downloaded > MAX_ARCHIVE_BYTES {
                bail!("UKE equipment response exceeds the size limit");
            }
            hasher.update(&chunk);
            output
                .write_all(&chunk)
                .await
                .context("could not write the UKE equipment ZIP to disk")?;
        }
        output
            .flush()
            .await
            .context("could not flush the UKE equipment ZIP to disk")?;
        drop(output);
        let sha256 = hex::encode(hasher.finalize());
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            fetch_runtime::record_not_modified(pool, SOURCE, &request_key, now).await?;
            return Ok::<_, anyhow::Error>(RunStats::default());
        }
        let zip_path = download.path().to_path_buf();

        let archive = tokio::task::spawn_blocking(move || EquipmentArchive::open(&zip_path))
            .await
            .context("UKE equipment extraction task panicked")??;
        let (archive, entries) = tokio::task::spawn_blocking(move || {
            let entries = archive.parse_entries()?;
            Ok::<_, anyhow::Error>((archive, entries))
        })
        .await
        .context("UKE equipment entry parse task panicked")??;
        if entries.is_empty() {
            bail!("UKE equipment archive contains no valid register entries");
        }
        let entry_count = upsert_entries(pool, &entries, now).await?;
        drop(entries);
        let entry_ids = load_entry_ids(pool).await?;
        let existing: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM external_equipment_stations WHERE source = $1",
        )
        .bind(SOURCE)
        .fetch_one(pool)
        .await?;

        let (sender, mut receiver) =
            tokio::sync::mpsc::channel::<Vec<EquipmentStation>>(STATION_CHANNEL_CAPACITY);
        let producer = tokio::task::spawn_blocking(move || {
            archive.for_each_station_batched(STATION_BATCH_SIZE, |batch| {
                sender
                    .blocking_send(batch)
                    .map_err(|_| anyhow!("UKE equipment station consumer stopped"))
            })
        });

        let mut written = 0usize;
        let mut orphans = 0usize;
        let mut consumer_error = None;
        while let Some(batch) = receiver.recv().await {
            match upsert_station_batch(pool, &entry_ids, &batch, now).await {
                Ok(stats) => {
                    written += stats.written;
                    orphans += stats.orphans;
                }
                Err(error) => {
                    consumer_error = Some(error);
                    break;
                }
            }
        }
        drop(receiver);
        let producer_result = producer
            .await
            .context("UKE equipment station parse task panicked")?;
        if let Some(error) = consumer_error {
            return Err(error);
        }
        let station_stats = producer_result?;
        if orphans > 0 {
            tracing::warn!(
                orphans,
                "skipped UKE equipment stations whose register entry is missing"
            );
        }

        let pruned = prune_stations(pool, now, written, existing).await?;
        update_station_counts(pool).await?;
        fetch_runtime::record_success(
            pool,
            SOURCE,
            &request_key,
            now,
            etag.as_deref(),
            last_modified.as_deref(),
            &sha256,
        )
        .await?;
        tracing::info!(
            entries = entry_count,
            stations = written,
            parsed_stations = station_stats.stations,
            orphans,
            pruned,
            quarantined = station_stats.quarantined_frequency_tokens,
            skipped_rows = station_stats.skipped_rows,
            "UKE equipment import complete"
        );

        Ok::<_, anyhow::Error>(RunStats {
            seen: (entry_count + written) as i64,
            changed: (entry_count + written) as i64,
            skipped: false,
        })
    }
    .await;

    if let Err(error) = &processed {
        let message = format!(
            "UKE equipment response processing failed: {}",
            http_cache::without_url_message(error)
        );
        if let Err(cache_error) = http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await
        {
            tracing::error!(%cache_error, "UKE equipment cache error write failed");
        }
        tracing::warn!(%error, "UKE equipment response processing failed");
    }

    processed.map(Some)
}

fn header_value(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}
