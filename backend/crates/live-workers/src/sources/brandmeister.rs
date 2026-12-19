//! BrandMeister repeater source.
//!
//! `GET /v2/device?repeater=true` returns a JSON array of DMR devices seen in
//! the last 30 days. The parser keeps Polish devices (callsign prefix or
//! bounding box), normalizes MHz strings to integer Hz, derives status from
//! `last_seen`, and hands the drafts to [`crate::db::upsert_repeaters`].
//!
//! A successful response always reconciles absent devices to `OFFLINE`. An
//! empty or malformed response is an error and never reaches the writer, so a
//! broken upstream cannot mark the whole source offline.

use std::collections::HashSet;

use anyhow::{Context, bail};
use chrono::{DateTime, NaiveDateTime, TimeDelta, Utc};
use reqwest::header::{ACCEPT, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER};
use serde_json::Value;

use crate::RunStats;
use crate::context::WorkerContext;
use crate::db::{GeoPoint, RepeaterDraft, repeater_row_hash, upsert_repeaters};
use crate::redact::short_error;

use super::{DEFAULT_ERROR_BACKOFF_SECS, next_allowed_at, sha256_hex};

/// BrandMeister public device endpoint for repeaters.
pub const DEVICE_URL: &str = "https://api.brandmeister.network/v2/device?repeater=true";

/// `source_type` used in `live_repeaters` and `source_catalog`.
pub const SOURCE_TYPE: &str = "BRANDMEISTER";

/// Stable, redacted `fetch_cache.request_key` alias. No query string or token
/// ever appears in the cache key.
pub const REQUEST_KEY: &str = "brandmeister:device:v2";

/// Devices not seen for this long are `OFFLINE`.
const ONLINE_WINDOW_SECS: i64 = 24 * 60 * 60;

/// Upper bound for a repeater frequency. The sources only publish VHF/UHF and
/// microwave links; 10 GHz is deliberately generous and keeps absurd values
/// (for example microhertz-as-hertz mistakes) out of the live tables.
const MAX_FREQUENCY_HZ: i64 = 10_000_000_000;

/// Poland bounding box with a small margin: `min_lon, min_lat, max_lon, max_lat`.
const POLAND_BBOX: (f64, f64, f64, f64) = (14.0, 48.9, 24.3, 55.0);

/// Callsign prefixes that identify a Polish amateur radio device.
const POLISH_PREFIXES: [&str; 6] = ["SP", "SQ", "SO", "SN", "HF", "3Z"];

/// Fetch the device list, parse it, and upsert it.
pub async fn run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    let url = ctx.config.brandmeister_url.clone();
    run_once_with_url(ctx, &url).await
}

/// Fetch from an explicit endpoint URL. Exposed for mock-HTTP tests; the
/// production path always uses [`DEVICE_URL`] from the validated config.
pub async fn run_once_with_url(ctx: &WorkerContext, url: &str) -> anyhow::Result<RunStats> {
    let now = Utc::now();
    let budget = fetch_runtime::reserve_budget(&ctx.pool, SOURCE_TYPE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "BrandMeister budget exhausted; skipping poll"
        );
        return Ok(RunStats::default());
    }

    let validators =
        fetch_runtime::conditional_headers(&ctx.pool, SOURCE_TYPE, REQUEST_KEY).await?;
    let outcome = fetch_body(
        &ctx.http,
        url,
        validators.etag.as_deref(),
        validators.last_modified.as_deref(),
    )
    .await;

    let fetched = match outcome {
        Ok(FetchOutcome::NotModified) => {
            fetch_runtime::record_not_modified(&ctx.pool, SOURCE_TYPE, REQUEST_KEY, now).await?;
            return Ok(RunStats::default());
        }
        Ok(FetchOutcome::Body(fetched)) => fetched,
        Ok(FetchOutcome::HttpError {
            status,
            retry_after,
        }) => {
            let message = format!("BrandMeister HTTP {}", status.as_u16());
            let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                fetch_runtime::ErrorStatus::RateLimited
            } else {
                fetch_runtime::ErrorStatus::Error
            };
            let next = next_allowed_at(now, retry_after.as_deref(), DEFAULT_ERROR_BACKOFF_SECS);
            fetch_runtime::record_error(
                &ctx.pool,
                SOURCE_TYPE,
                REQUEST_KEY,
                now,
                error_status,
                &message,
                Some(next),
            )
            .await?;
            bail!("BrandMeister fetch failed: {message}");
        }
        Err(error) => {
            let error = error.context(format!("fetching {url}"));
            let message = short_error(&error);
            let next = next_allowed_at(now, None, DEFAULT_ERROR_BACKOFF_SECS);
            fetch_runtime::record_error(
                &ctx.pool,
                SOURCE_TYPE,
                REQUEST_KEY,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(next),
            )
            .await?;
            return Err(error);
        }
    };

    let content_sha256 = sha256_hex(fetched.body.as_bytes());
    let drafts = match parse_devices(&fetched.body) {
        Ok(drafts) => drafts,
        Err(error) => {
            let message = short_error(&error);
            let next = next_allowed_at(now, None, DEFAULT_ERROR_BACKOFF_SECS);
            fetch_runtime::record_error(
                &ctx.pool,
                SOURCE_TYPE,
                REQUEST_KEY,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(next),
            )
            .await?;
            return Err(error);
        }
    };

    let stats = match upsert_repeaters(&ctx.pool, SOURCE_TYPE, &drafts, true).await {
        Ok(stats) => stats,
        Err(error) => {
            let message = short_error(&error);
            let next = next_allowed_at(now, None, DEFAULT_ERROR_BACKOFF_SECS);
            fetch_runtime::record_error(
                &ctx.pool,
                SOURCE_TYPE,
                REQUEST_KEY,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(next),
            )
            .await?;
            return Err(error);
        }
    };

    fetch_runtime::record_success(
        &ctx.pool,
        SOURCE_TYPE,
        REQUEST_KEY,
        now,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        &content_sha256,
    )
    .await?;

    Ok(stats)
}

struct FetchedBody {
    body: String,
    etag: Option<String>,
    last_modified: Option<String>,
}

enum FetchOutcome {
    NotModified,
    Body(FetchedBody),
    HttpError {
        status: reqwest::StatusCode,
        retry_after: Option<String>,
    },
}

/// Conditional GET with status classification. Split out so the HTTP failure
/// paths are testable without reaching the real API. Response bodies are never
/// stored in `fetch_cache`; only callers hash them.
async fn fetch_body(
    client: &reqwest::Client,
    url: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
) -> anyhow::Result<FetchOutcome> {
    let mut request = client.get(url).header(ACCEPT, "application/json");
    if let Some(etag) = etag {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = last_modified {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }

    let response = request.send().await?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(FetchOutcome::NotModified);
    }
    if !status.is_success() {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        return Ok(FetchOutcome::HttpError {
            status,
            retry_after,
        });
    }

    let etag = response
        .headers()
        .get(ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let last_modified = response
        .headers()
        .get(LAST_MODIFIED)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = response.text().await?;

    Ok(FetchOutcome::Body(FetchedBody {
        body,
        etag,
        last_modified,
    }))
}

/// Parse a BrandMeister device array into Polish repeater drafts.
///
/// Devices are deduplicated by `id`; the first matching occurrence wins.
///
/// Every element of a non-empty array must be an object with a usable `id`.
/// A non-object or id-less element is an error: it cannot be distinguished
/// from an upstream shape change, and returning the recognizable subset would
/// let reconciliation mark every absent stored BrandMeister row `OFFLINE`. A
/// valid array of foreign devices is different: every element has an id and the
/// response legitimately yields `Ok(vec![])`.
pub fn parse_devices(body: &str) -> anyhow::Result<Vec<RepeaterDraft>> {
    let devices: Vec<Value> =
        serde_json::from_str(body).context("parsing the BrandMeister device array")?;

    if devices.is_empty() {
        bail!("the BrandMeister device array is empty; refusing to reconcile");
    }

    let mut seen = HashSet::new();
    let mut drafts = Vec::new();

    for (index, device) in devices.iter().enumerate() {
        let Some(source_id) = text_field(device, "id") else {
            bail!(
                "the BrandMeister device at index {index} is not a recognizable \
                 device object with a usable id; refusing to reconcile"
            );
        };

        let callsign = text_field(device, "callsign").map(|value| value.to_ascii_uppercase());
        let location = location(device);

        if !is_polish(callsign.as_deref(), location) {
            continue;
        }
        if !seen.insert(source_id.clone()) {
            continue;
        }

        drafts.push(draft(source_id, callsign, location, device));
    }

    Ok(drafts)
}

fn draft(
    source_id: String,
    callsign: Option<String>,
    location: Option<GeoPoint>,
    device: &Value,
) -> RepeaterDraft {
    let last_seen_at = last_seen(device);
    let name = text_field(device, "city").or_else(|| text_field(device, "priorityDescription"));

    let mut draft = RepeaterDraft {
        source_type: SOURCE_TYPE,
        source_id,
        callsign,
        name,
        // The endpoint is queried with `repeater=true`; the payload has no
        // separate kind field, so every row is a repeater.
        repeater_kind: "REPEATER",
        location,
        // BrandMeister has no separate location label; `city` feeds `name`.
        location_name: None,
        freq_tx_hz: frequency_hz(device, "tx"),
        freq_rx_hz: frequency_hz(device, "rx"),
        color_code: color_code(device),
        ctcss_tenths_hz: None,
        mode: Some("DMR".to_string()),
        status: status_for(last_seen_at),
        description: text_field(device, "description"),
        website: text_field(device, "website"),
        last_seen_at,
        raw: device.clone(),
        row_hash: String::new(),
    };
    draft.row_hash = repeater_row_hash(&draft);
    draft
}

fn is_polish(callsign: Option<&str>, location: Option<GeoPoint>) -> bool {
    if callsign.is_some_and(|callsign| {
        POLISH_PREFIXES
            .iter()
            .any(|prefix| callsign.starts_with(prefix))
    }) {
        return true;
    }

    location.is_some_and(|point| {
        let (min_lon, min_lat, max_lon, max_lat) = POLAND_BBOX;
        point.lon >= min_lon && point.lon <= max_lon && point.lat >= min_lat && point.lat <= max_lat
    })
}

/// Read a string field, accepting JSON numbers for ids and codes.
fn text_field(device: &Value, key: &str) -> Option<String> {
    let text = match device.get(key)? {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn location(device: &Value) -> Option<GeoPoint> {
    let lat = number_field(device, "lat")?;
    let lon = number_field(device, "lng")?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    Some(GeoPoint { lat, lon })
}

fn number_field(device: &Value, key: &str) -> Option<f64> {
    let value = match device.get(key)? {
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    value.is_finite().then_some(value)
}

fn frequency_hz(device: &Value, key: &str) -> Option<i64> {
    mhz_to_hz(number_field(device, key)?)
}

/// Convert an MHz value to rounded integer Hz, rejecting unusable values.
fn mhz_to_hz(mhz: f64) -> Option<i64> {
    if !mhz.is_finite() || mhz <= 0.0 {
        return None;
    }
    let hz = (mhz * 1_000_000.0).round();
    if !hz.is_finite() || hz <= 0.0 || hz > MAX_FREQUENCY_HZ as f64 {
        return None;
    }
    Some(hz as i64)
}

fn color_code(device: &Value) -> Option<i16> {
    let value = match device.get("colorcode")? {
        Value::String(text) => text.trim().parse::<i16>().ok()?,
        Value::Number(number) => i16::try_from(number.as_i64()?).ok()?,
        _ => return None,
    };
    // DMR color codes are 0–15.
    (0..=15).contains(&value).then_some(value)
}

fn last_seen(device: &Value) -> Option<DateTime<Utc>> {
    parse_last_seen(&text_field(device, "last_seen")?)
}

/// Parse a BrandMeister timestamp.
///
/// The API returns `YYYY-MM-DD HH:MM:SS` in UTC without a zone suffix; RFC 3339
/// is accepted as well so fixtures and future API changes keep working.
fn parse_last_seen(raw: &str) -> Option<DateTime<Utc>> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Some(parsed.with_timezone(&Utc));
    }

    const FORMATS: [&str; 3] = [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
    ];
    for format in FORMATS {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(raw, format) {
            return Some(parsed.and_utc());
        }
    }

    None
}

fn status_for(last_seen_at: Option<DateTime<Utc>>) -> &'static str {
    match last_seen_at {
        None => "UNKNOWN",
        Some(seen)
            if Utc::now().signed_duration_since(seen) <= TimeDelta::seconds(ONLINE_WINDOW_SECS) =>
        {
            "ONLINE"
        }
        Some(_) => "OFFLINE",
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use chrono::{Duration, Utc};
    use serde_json::{Value, json};

    use super::*;

    const FIXTURE: &str = include_str!("fixtures/brandmeister.json");

    /// Load the fixture and replace the first device's `last_seen` so the
    /// status assertions do not depend on the wall clock at fixture-writing
    /// time. `None` removes the field entirely.
    fn fixture_with_last_seen(last_seen: Option<String>) -> String {
        let mut devices: Value = serde_json::from_str(FIXTURE).expect("fixture is valid JSON");
        let first = devices
            .as_array_mut()
            .expect("fixture is an array")
            .first_mut()
            .expect("fixture has at least one device");
        let object = first.as_object_mut().expect("device is an object");
        match last_seen {
            Some(value) => {
                object.insert("last_seen".to_string(), Value::String(value));
            }
            None => {
                object.remove("last_seen");
            }
        }
        devices.to_string()
    }

    fn recent_last_seen() -> String {
        Utc::now().format("%Y-%m-%d %H:%M:%S").to_string()
    }

    #[test]
    fn parse_devices_maps_polish_brandmeister_repeater() {
        let drafts =
            parse_devices(&fixture_with_last_seen(Some(recent_last_seen()))).expect("parse");

        assert_eq!(drafts[0].freq_tx_hz, Some(439_375_000));
        assert_eq!(drafts[0].freq_rx_hz, Some(431_775_000));
        assert_eq!(drafts[0].callsign.as_deref(), Some("SP5ABC"));
        assert_eq!(drafts[0].status, "ONLINE");
        assert!(drafts.iter().all(|d| d.source_id != "gb7hh"));

        assert_eq!(drafts[0].source_type, "BRANDMEISTER");
        assert_eq!(drafts[0].source_id, "110123");
        assert_eq!(drafts[0].name.as_deref(), Some("Warszawa"));
        assert_eq!(drafts[0].repeater_kind, "REPEATER");
        assert_eq!(
            drafts[0].location,
            Some(GeoPoint {
                lat: 52.2297,
                lon: 21.0122,
            })
        );
        assert_eq!(drafts[0].color_code, Some(1));
        assert_eq!(drafts[0].mode.as_deref(), Some("DMR"));
        assert_eq!(drafts[0].description.as_deref(), Some("SR5WA Warszawa"));
        assert_eq!(drafts[0].website.as_deref(), Some("https://sp5abc.example"));
        assert!(drafts[0].last_seen_at.is_some());
        assert_eq!(drafts[0].raw["id"], "110123");
        assert_eq!(drafts[0].row_hash.len(), 64);
    }

    #[test]
    fn parse_devices_marks_offline_by_last_seen() {
        let stale = (Utc::now() - Duration::hours(25))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let drafts = parse_devices(&fixture_with_last_seen(Some(stale))).expect("parse");

        assert_eq!(drafts[0].status, "OFFLINE");
        assert!(drafts[0].last_seen_at.is_some());
    }

    #[test]
    fn parse_devices_marks_unknown_without_last_seen() {
        let drafts = parse_devices(&fixture_with_last_seen(None)).expect("parse");

        assert_eq!(drafts[0].status, "UNKNOWN");
        assert!(drafts[0].last_seen_at.is_none());

        let missing = drafts
            .iter()
            .find(|draft| draft.source_id == "260101")
            .expect("fixture keeps the device without last_seen");
        assert_eq!(missing.status, "UNKNOWN");
        assert!(missing.last_seen_at.is_none());
    }

    #[test]
    fn parse_devices_keeps_bbox_matches_without_callsign() {
        let drafts =
            parse_devices(&fixture_with_last_seen(Some(recent_last_seen()))).expect("parse");

        let hotspot = drafts
            .iter()
            .find(|draft| draft.source_id == "260102")
            .expect("device inside the Poland bbox is kept");
        assert_eq!(hotspot.callsign, None);
        assert_eq!(hotspot.name.as_deref(), Some("Border hotspot"));
        // Empty and zero MHz values are rejected, not stored as zero.
        assert_eq!(hotspot.freq_tx_hz, None);
        assert_eq!(hotspot.freq_rx_hz, None);
        // Out-of-range DMR color codes are rejected.
        assert_eq!(hotspot.color_code, None);
    }

    #[test]
    fn parse_devices_accepts_every_polish_prefix_outside_the_bbox() {
        let callsigns = ["SP1AA", "SQ1AA", "SO1AA", "SN1AA", "HF1AA", "3Z1AA"];
        let devices: Vec<Value> = callsigns
            .iter()
            .enumerate()
            .map(|(index, callsign)| {
                json!({
                    "id": format!("prefix-{index}"),
                    "callsign": callsign,
                    "tx": "145.2500",
                    "rx": "145.2500",
                    "lat": "40.0",
                    "lng": "10.0",
                    "last_seen": "2026-10-29 12:00:00"
                })
            })
            .collect();

        let drafts = parse_devices(&Value::Array(devices).to_string()).expect("parse");
        assert_eq!(drafts.len(), callsigns.len());
    }

    #[test]
    fn parse_devices_dedupes_by_device_id() {
        let body = json!([
            {
                "id": "duplicate",
                "callsign": "SP1AA",
                "tx": "145.2500",
                "rx": "145.2500",
                "lat": "52.0",
                "lng": "21.0"
            },
            {
                "id": "duplicate",
                "callsign": "SP2BB",
                "tx": "145.5000",
                "rx": "145.5000",
                "lat": "52.1",
                "lng": "21.1"
            }
        ])
        .to_string();

        let drafts = parse_devices(&body).expect("parse");
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].callsign.as_deref(), Some("SP1AA"));
    }

    #[test]
    fn parse_devices_rejects_empty_and_malformed_bodies() {
        let error = parse_devices("[]").expect_err("an empty payload must not reconcile");
        assert!(error.to_string().contains("empty"));

        let error = parse_devices("not json").expect_err("malformed payload");
        assert!(error.to_string().contains("parsing"));

        let error = parse_devices("{}").expect_err("an object is not a device array");
        assert!(error.to_string().contains("parsing"));
    }

    #[test]
    fn parse_devices_rejects_arrays_without_recognizable_devices() {
        // Every element must be an id-bearing object; otherwise the array
        // cannot be distinguished from an upstream shape change.
        for body in [
            "[{}]",
            "[null]",
            "[\"x\"]",
            "[{\"foo\":\"bar\"}]",
            "[{\"id\":\"\"}]",
            "[{}, null, \"x\"]",
        ] {
            let error = parse_devices(body)
                .expect_err("an array without recognizable devices must not reconcile");
            assert!(
                error.to_string().contains("recognizable device object"),
                "{body} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn parse_devices_rejects_junk_alongside_a_valid_device() {
        for junk in [json!({}), json!(null), json!({"id": ""})] {
            let body = json!([
                {
                    "id": "sp1aa",
                    "callsign": "SP1AA",
                    "tx": "145.2500",
                    "rx": "145.2500",
                    "lat": "52.0",
                    "lng": "21.0"
                },
                junk
            ])
            .to_string();

            let error =
                parse_devices(&body).expect_err("junk beside a valid device must not reconcile");
            assert!(
                error.to_string().contains("index 1"),
                "{body} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn parse_devices_returns_empty_for_foreign_only_responses() {
        // A valid response with real devices but no Polish match must still
        // reconcile, because the source genuinely does not list any Polish
        // repeater.
        let body = json!([
            {
                "id": "gb7hh",
                "callsign": "GB7HH",
                "city": "London",
                "tx": "430.9000",
                "rx": "438.5000",
                "lat": "51.5074",
                "lng": "-0.1278",
                "last_seen": "2026-10-29 11:00:00"
            }
        ])
        .to_string();

        let drafts = parse_devices(&body).expect("valid foreign-only response");
        assert!(
            drafts.is_empty(),
            "a valid foreign-only response must return Ok(vec![]) so reconciliation runs"
        );
    }

    #[test]
    fn parse_devices_rejects_junk_values_alongside_a_recognizable_device() {
        let body = json!([
            null,
            "x",
            {},
            {
                "id": "sp1aa",
                "callsign": "SP1AA",
                "tx": "145.2500",
                "rx": "145.2500",
                "lat": "52.0",
                "lng": "21.0"
            }
        ])
        .to_string();

        assert!(
            parse_devices(&body).is_err(),
            "junk elements beside a real device are a shape failure"
        );
    }

    #[test]
    fn parse_devices_rounds_mhz_to_integer_hz() {
        let body = json!([
            {
                "id": "precision",
                "callsign": "SP1AA",
                "tx": "145.2375",
                "rx": "145.23755",
                "lat": "52.0",
                "lng": "21.0"
            },
            {
                "id": "bad",
                "callsign": "SP2BB",
                "tx": "NaN",
                "rx": "-145.0",
                "lat": "52.0",
                "lng": "21.0"
            }
        ])
        .to_string();

        let drafts = parse_devices(&body).expect("parse");
        assert_eq!(drafts[0].freq_tx_hz, Some(145_237_500));
        assert_eq!(drafts[0].freq_rx_hz, Some(145_237_550));
        assert_eq!(drafts[1].freq_tx_hz, None);
        assert_eq!(drafts[1].freq_rx_hz, None);
    }

    #[test]
    fn row_hash_tracks_typed_fields_but_not_last_seen_or_status() {
        let recent =
            parse_devices(&fixture_with_last_seen(Some(recent_last_seen()))).expect("recent parse");
        let stale = parse_devices(&fixture_with_last_seen(Some(
            (Utc::now() - Duration::hours(25))
                .format("%Y-%m-%d %H:%M:%S")
                .to_string(),
        )))
        .expect("stale parse");

        assert_eq!(recent[0].row_hash, stale[0].row_hash);
        assert_ne!(recent[0].status, stale[0].status);

        let mut changed = recent[0].clone();
        changed.freq_tx_hz = Some(439_400_000);
        assert_ne!(recent[0].row_hash, repeater_row_hash(&changed));
    }

    #[test]
    fn row_hash_is_deterministic_and_keeps_location_precision() {
        let first =
            parse_devices(&fixture_with_last_seen(Some(recent_last_seen()))).expect("first parse");
        let second =
            parse_devices(&fixture_with_last_seen(Some(recent_last_seen()))).expect("second parse");
        assert_eq!(first[0].row_hash, second[0].row_hash);

        let mut moved = first[0].clone();
        let location = moved.location.expect("location");
        moved.location = Some(GeoPoint {
            lat: location.lat + 1e-9,
            lon: location.lon,
        });
        assert_ne!(first[0].row_hash, repeater_row_hash(&moved));
    }

    #[test]
    fn status_uses_a_precise_24_hour_boundary() {
        let now = Utc::now();

        assert_eq!(
            status_for(Some(now - TimeDelta::seconds(ONLINE_WINDOW_SECS - 1))),
            "ONLINE"
        );
        assert_eq!(
            status_for(Some(
                now - TimeDelta::seconds(ONLINE_WINDOW_SECS) - TimeDelta::milliseconds(500)
            )),
            "OFFLINE",
            "a sub-second overshoot must not be truncated into ONLINE"
        );
    }

    #[test]
    fn frequency_has_an_upper_bound() {
        assert_eq!(mhz_to_hz(10_000.0), Some(MAX_FREQUENCY_HZ));
        assert_eq!(mhz_to_hz(10_000.1), None);
        assert_eq!(mhz_to_hz(f64::MAX), None);
    }

    fn spawn_http_server(status: &'static str, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");

        thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });

        format!("http://{address}")
    }

    #[test]
    fn cache_key_is_a_stable_redacted_alias() {
        assert_eq!(REQUEST_KEY, "brandmeister:device:v2");
        assert!(!REQUEST_KEY.contains("://"));
        assert!(!REQUEST_KEY.contains('?'));
        assert!(!REQUEST_KEY.contains("repeater=true"));
    }

    #[tokio::test]
    async fn fetch_body_reports_304_200_and_http_errors() {
        let client = reqwest::Client::new();

        let ok = spawn_http_server("200 OK", "[]");
        match fetch_body(&client, &ok, None, None).await.expect("200") {
            FetchOutcome::Body(fetched) => assert_eq!(fetched.body, "[]"),
            _ => panic!("expected a body"),
        }

        let not_modified = spawn_http_server("304 Not Modified", "");
        assert!(matches!(
            fetch_body(&client, &not_modified, Some("\"v1\""), None)
                .await
                .expect("304"),
            FetchOutcome::NotModified
        ));

        let error = spawn_http_server("503 Service Unavailable", "down");
        match fetch_body(&client, &error, None, None)
            .await
            .expect("classified HTTP error")
        {
            FetchOutcome::HttpError { status, .. } => assert_eq!(status.as_u16(), 503),
            _ => panic!("expected an HTTP error"),
        }
    }
}
