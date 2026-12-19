//! UKE register of telecommunications entrepreneurs CSV adapter.
//!
//! `Rejestr przedsiębiorców telekomunikacyjnych` is published as a UTF-8 BOM,
//! semicolon-delimited, 23-column CSV that is refreshed in place. `nr_pt` is
//! the register number and stable key. `nip` is neither unique nor always a
//! Polish NIP (foreign register IDs are alphanumeric), so it is stored verbatim
//! as text. Entries deleted from the register are kept with `status =
//! 'removed'`; the adapter never prunes.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use reqwest::header::{
    ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER, USER_AGENT,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "UKE_TELECOM_OPERATORS";
const LICENSE: &str = "CC0 1.0";
const ATTRIBUTION: &str = "Urząd Komunikacji Elektronicznej";
const CONFIDENCE: &str = "HIGH";
const USER_AGENT_VALUE: &str = "rf-platform-uke-telecom-operators/0.1";
const BATCH_SIZE: usize = 1000;
const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;

/// The register's standard mobile-network label contains commas. It is a
/// single source token and must not be split by the `", "` list rule.
const MOBILE_NETWORK: &str = "Standardowa sieć komórkowa (np. 2G, 3G, 4G, 5G)";
const LIST_SENTINEL: &str = "\u{1f}";

#[derive(Debug, Clone, PartialEq)]
pub struct Operator {
    pub external_id: String,
    pub name: String,
    pub nip: Option<String>,
    pub legal_form: Option<String>,
    pub region: Option<String>,
    pub status: String,
    pub services: Vec<String>,
    pub networks: Vec<String>,
    pub website: Option<String>,
    pub entry_date: Option<NaiveDate>,
    pub removal_date: Option<NaiveDate>,
    pub entry_mode: Option<String>,
    pub raw: Value,
}

/// Parses the register CSV, dropping rows without a register number or name.
pub fn parse_csv(bytes: &[u8]) -> Result<Vec<Operator>> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b';')
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let source_headers = reader
        .headers()
        .context("UKE telecom operator CSV has no header")?;
    let headers: Vec<String> = source_headers.iter().map(normalize_header).collect();

    let nr_pt = find(&headers, "nr_pt").context("UKE telecom operator CSV has no nr_pt column")?;
    let nazwa_pt =
        find(&headers, "nazwa_pt").context("UKE telecom operator CSV has no nazwa_pt column")?;
    let entry_date = find(&headers, "data_wpisu_do_rejestru");
    let removal_date = find(&headers, "data_wykreslenia_z_rejestru");
    let nip = find(&headers, "nip");
    let legal_form = find(&headers, "forma_prawna");
    let region = find(&headers, "wojewodztwo");
    let services = find(&headers, "dzialalnosci_uslugi");
    let networks = find(&headers, "dzialalnosci_sieci");
    let website = find(&headers, "adres_strony_www");
    let entry_mode = find(&headers, "data_wplywu_wniosku_o_wpis");

    let mut operators = Vec::new();
    let mut skipped = 0usize;
    for record in reader.records() {
        let record = match record {
            Ok(record) => record,
            Err(error) => {
                skipped += 1;
                tracing::warn!(%error, "skipping malformed UKE telecom operator row");
                continue;
            }
        };
        let Some(external_id) = text(&record, Some(nr_pt)) else {
            skipped += 1;
            continue;
        };
        let Some(name) = text(&record, Some(nazwa_pt)) else {
            skipped += 1;
            continue;
        };

        let removal = text(&record, removal_date);
        let status = if removal.is_some() {
            "removed"
        } else {
            "active"
        };

        let mut raw = Map::with_capacity(headers.len());
        for (index, header) in headers.iter().enumerate() {
            let value = record
                .get(index)
                .map(str::trim)
                .filter(|value| !value.is_empty());
            raw.insert(
                header.clone(),
                value.map_or(Value::Null, |value| Value::String(value.to_string())),
            );
        }

        operators.push(Operator {
            external_id,
            name,
            nip: text(&record, nip),
            legal_form: text(&record, legal_form),
            region: text(&record, region),
            status: status.to_string(),
            services: split_list(text(&record, services), false),
            networks: split_list(text(&record, networks), true),
            website: normalize_website(text(&record, website)),
            entry_date: text(&record, entry_date).and_then(|value| parse_date(&value)),
            removal_date: removal.and_then(|value| parse_date(&value)),
            entry_mode: text(&record, entry_mode)
                .filter(|value| value == "Wpis z urzędu")
                .map(|_| "ex_officio".to_string()),
            raw: Value::Object(raw),
        });
    }

    if skipped > 0 {
        tracing::warn!(skipped, "skipped malformed UKE telecom operator rows");
    }
    Ok(operators)
}

/// Upserts every operator. Removed register entries are retained, so there is
/// no prune step and a shrunk snapshot cannot delete history.
pub async fn upsert(pool: &PgPool, operators: &[Operator], now: DateTime<Utc>) -> Result<RunStats> {
    // PostgreSQL rejects a single INSERT whose conflict target repeats, so
    // keep the last row per register number before batching.
    let mut by_id: BTreeMap<String, &Operator> = BTreeMap::new();
    for operator in operators {
        by_id.insert(operator.external_id.clone(), operator);
    }
    let unique: Vec<&Operator> = by_id.into_values().collect();

    let mut tx = pool.begin().await?;
    for chunk in unique.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_operators
                 (source, external_id, name, nip, status, services, raw, legal_form,
                  region, networks, website, entry_date, removal_date, entry_mode,
                  license, attribution, confidence, fetched_at, updated_at)
             ",
        );
        query.push_values(chunk, |mut row, operator| {
            row.push_bind(SOURCE)
                .push_bind(&operator.external_id)
                .push_bind(&operator.name)
                .push_bind(&operator.nip)
                .push_bind(&operator.status)
                .push_bind(json!(&operator.services))
                .push_bind(&operator.raw)
                .push_bind(&operator.legal_form)
                .push_bind(&operator.region)
                .push_bind(json!(&operator.networks))
                .push_bind(&operator.website)
                .push_bind(operator.entry_date)
                .push_bind(operator.removal_date)
                .push_bind(&operator.entry_mode)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(CONFIDENCE)
                .push_bind(now)
                .push_bind(now);
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 name = EXCLUDED.name, \
                 nip = EXCLUDED.nip, \
                 status = EXCLUDED.status, \
                 services = EXCLUDED.services, \
                 raw = EXCLUDED.raw, \
                 legal_form = EXCLUDED.legal_form, \
                 region = EXCLUDED.region, \
                 networks = EXCLUDED.networks, \
                 website = EXCLUDED.website, \
                 entry_date = EXCLUDED.entry_date, \
                 removal_date = EXCLUDED.removal_date, \
                 entry_mode = EXCLUDED.entry_mode, \
                 license = EXCLUDED.license, \
                 attribution = EXCLUDED.attribution, \
                 confidence = EXCLUDED.confidence, \
                 fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now()",
        );
        query.build().execute(&mut *tx).await?;
    }
    tx.commit().await?;

    Ok(RunStats {
        seen: unique.len() as i64,
        changed: unique.len() as i64,
        skipped: false,
    })
}

/// Fetches the register, honouring the source budget and conditional GET, then
/// upserts operator rows.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("UKE_TELECOM_OPERATORS has no bulk source URL"))?;
    let now = Utc::now();
    let request_key = http_cache::redacted_key("uke_telecom_operators", &["resource"]);
    let budget = fetch_runtime::reserve_budget(pool, SOURCE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "UKE_TELECOM_OPERATORS budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!("UKE_TELECOM_OPERATORS request is in cache backoff; skipping fetch");
        return Ok(Some(RunStats::default()));
    }
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, &request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(USER_AGENT_VALUE)
        .build()?;
    let mut request = client.get(url).header(USER_AGENT, USER_AGENT_VALUE);
    if let Some(etag) = conditional.etag.as_deref() {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = conditional.last_modified.as_deref() {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!(
                "UKE telecom operator request failed: {}",
                error.without_url()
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
                tracing::error!(%cache_error, "UKE telecom operator cache error write failed");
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
            &format!("UKE telecom operator HTTP {status}"),
            next,
        )
        .await?;
        anyhow::bail!("UKE telecom operator rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("UKE telecom operator HTTP {status}"),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await?;
        anyhow::bail!("UKE telecom operator fetch failed: HTTP {status}");
    }

    let processed = async {
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES)
        {
            anyhow::bail!("UKE telecom operator response exceeds the size limit");
        }
        let bytes = response.bytes().await.map_err(|error| {
            anyhow::anyhow!(
                "UKE telecom operator body read failed: {}",
                error.without_url()
            )
        })?;
        if bytes.len() as u64 > MAX_BODY_BYTES {
            anyhow::bail!("UKE telecom operator response exceeds the size limit");
        }
        let sha256 = hex::encode(Sha256::digest(&bytes));
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            fetch_runtime::record_not_modified(pool, SOURCE, &request_key, now).await?;
            return Ok::<_, anyhow::Error>(RunStats::default());
        }
        let operators = parse_csv(&bytes)?;
        if operators.is_empty() {
            anyhow::bail!("UKE telecom operator response contains no valid operator rows");
        }
        let stats = upsert(pool, &operators, now).await?;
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
        tracing::info!(seen = stats.seen, "UKE telecom operator import complete");
        Ok::<_, anyhow::Error>(stats)
    }
    .await;

    if let Err(error) = &processed {
        let message = format!(
            "UKE telecom operator response processing failed: {}",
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
            tracing::error!(%cache_error, "UKE telecom operator cache error write failed");
        }
        tracing::warn!(%error, "UKE telecom operator response processing failed");
    }

    processed.map(Some)
}

fn normalize_header(raw: &str) -> String {
    raw.trim_start_matches('\u{feff}').trim().to_string()
}

fn find(headers: &[String], name: &str) -> Option<usize> {
    headers.iter().position(|header| header == name)
}

fn text(record: &csv::StringRecord, column: Option<usize>) -> Option<String> {
    let value = record.get(column?)?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

/// Splits a `", "`-separated source list while keeping the standard mobile
/// network label intact.
fn split_list(value: Option<String>, protect_mobile_network: bool) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    let value = if protect_mobile_network {
        value.replace(MOBILE_NETWORK, LIST_SENTINEL)
    } else {
        value
    };
    value
        .split(", ")
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(|token| {
            if token == LIST_SENTINEL {
                MOBILE_NETWORK.to_string()
            } else {
                token.to_string()
            }
        })
        .collect()
}

fn normalize_website(value: Option<String>) -> Option<String> {
    let value = value?;
    if value == "." || value == "Nie posiada" {
        return None;
    }
    if value.to_ascii_lowercase().starts_with("www.") {
        Some(format!("https://{value}"))
    } else {
        Some(value)
    }
}

fn header_value(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}
