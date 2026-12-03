//! RadioID.net `user.csv` adapter for `callsign_directory`.

use anyhow::{Context, Result};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;

const BATCH_SIZE: usize = 1000;

#[derive(Debug, Clone, PartialEq)]
pub struct RadioIdEntry {
    pub dmr_id: i64,
    pub callsign: String,
    pub name: Option<String>,
    pub country: Option<String>,
}

#[derive(Debug, Default)]
pub struct ParseReport {
    pub entries: Vec<RadioIdEntry>,
    pub skipped: i64,
    pub errors: Vec<String>,
}

pub fn parse_csv(bytes: &[u8]) -> Result<ParseReport> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers: Vec<String> = reader
        .headers()
        .context("RadioID CSV has no header")?
        .iter()
        .map(normalize_header)
        .collect();

    let radio_id = find(&headers, &["radio_id", "dmr_id", "id"])
        .context("RadioID CSV has no RADIO_ID column")?;
    let callsign = find(&headers, &["callsign"]).context("RadioID CSV has no CALLSIGN column")?;
    let first_name = find(&headers, &["first_name"]);
    let last_name = find(&headers, &["last_name"]);
    let name = find(&headers, &["name"]);
    let country = find(&headers, &["country"]);

    let mut report = ParseReport::default();
    for (index, row) in reader.records().enumerate() {
        let row = match row {
            Ok(row) => row,
            Err(error) => {
                report.skipped += 1;
                report.errors.push(format!("row {}: {error}", index + 2));
                continue;
            }
        };
        let get = |column: Option<usize>| -> Option<&str> {
            column
                .and_then(|column| row.get(column))
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };
        let Some(dmr_id) = get(Some(radio_id)).and_then(|value| value.parse::<i64>().ok()) else {
            report.skipped += 1;
            continue;
        };
        if dmr_id <= 0 {
            report.skipped += 1;
            continue;
        }
        let Some(callsign) = get(Some(callsign)) else {
            report.skipped += 1;
            continue;
        };

        let combined = match (get(first_name), get(last_name)) {
            (None, None) => None,
            (Some(first), None) => Some(first.to_string()),
            (None, Some(last)) => Some(last.to_string()),
            (Some(first), Some(last)) => Some(format!("{first} {last}")),
        };
        report.entries.push(RadioIdEntry {
            dmr_id,
            callsign: callsign.to_string(),
            name: combined.or_else(|| get(name).map(str::to_string)),
            country: get(country).map(str::to_string),
        });
    }
    Ok(report)
}

pub async fn upsert(pool: &PgPool, entries: &[RadioIdEntry]) -> Result<RunStats> {
    let mut tx = pool.begin().await?;
    for chunk in entries.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO callsign_directory (source, dmr_id, callsign, name, country) ",
        );
        query.push_values(chunk, |mut row, entry| {
            row.push_bind("RADIOID")
                .push_bind(entry.dmr_id)
                .push_bind(&entry.callsign)
                .push_bind(&entry.name)
                .push_bind(&entry.country);
        });
        query.push(
            " ON CONFLICT (source, dmr_id) DO UPDATE SET \
                 callsign = EXCLUDED.callsign, \
                 name = EXCLUDED.name, \
                 country = EXCLUDED.country, \
                 updated_at = now()",
        );
        query.build().execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(RunStats {
        seen: entries.len() as i64,
        changed: entries.len() as i64,
    })
}

fn normalize_header(header: &str) -> String {
    header
        .trim_start_matches('\u{feff}')
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '-'], "_")
}

fn find(headers: &[String], aliases: &[&str]) -> Option<usize> {
    headers
        .iter()
        .position(|header| aliases.contains(&header.as_str()))
}
