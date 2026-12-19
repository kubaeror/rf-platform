//! FM Poland node source.
//!
//! `GET https://reflector.fm-poland.pl/api/` returns a `nodes` object keyed by
//! node name. HTTPS is required by default; plain `http://` needs the explicit
//! `FM_POLAND_ALLOW_INSECURE_HTTP=true` opt-in for upstreams that do not serve
//! TLS. The parser keeps nodes with finite coordinates (the network is
//! global), normalizes MHz strings to integer Hz, maps the source `Type` code to
//! a repeater kind, and hands the drafts to [`crate::db::upsert_repeaters`].
//!
//! A successful response always reconciles absent nodes to `OFFLINE`, including
//! an empty `nodes` object: the source genuinely lists no node. An HTTP error or
//! a malformed body returns `Err` before the writer is called, so a broken
//! upstream cannot mark the whole source offline. Every node value must be a
//! recognizable node object; one valid node plus junk is rejected rather than
//! treated as a successful poll with the junk nodes absent.

use anyhow::{Context, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ACCEPT, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER};
use serde_json::{Map, Value};

use crate::RunStats;
use crate::config::validate_fm_poland_url;
use crate::context::WorkerContext;
use crate::db::{GeoPoint, RepeaterDraft, repeater_row_hash, upsert_repeaters};
use crate::redact::short_error;

use super::{DEFAULT_ERROR_BACKOFF_SECS, next_allowed_at, sha256_hex};

/// FM Poland public node endpoint (HTTPS is preferred; plain HTTP requires an
/// explicit opt-in).
pub const API_URL: &str = "https://reflector.fm-poland.pl/api/";

/// `source_type` used in `live_repeaters` and `source_catalog`.
pub const SOURCE_TYPE: &str = "FM_POLAND";

/// Stable, redacted `fetch_cache.request_key` alias.
pub const REQUEST_KEY: &str = "fmpoland:api";

/// `live_repeaters.callsign` is `varchar(30)`.
const MAX_CALLSIGN_CHARS: usize = 30;
/// Upper bound for a repeater frequency (see the BrandMeister limit).
const MAX_FREQUENCY_HZ: i64 = 10_000_000_000;
/// Standard CTCSS tones top out at 254.1 Hz; 300 Hz is a safe upper bound.
const MAX_CTCSS_TENTHS_HZ: i32 = 3000;

/// Fetch the node list, parse it, and upsert it.
pub async fn run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    let url = ctx.config.fm_poland_url.clone();
    run_once_with_url(ctx, &url).await
}

/// Fetch from an explicit endpoint URL after enforcing HTTPS (or the explicit
/// `FM_POLAND_ALLOW_INSECURE_HTTP=true` opt-in).
pub async fn run_once_with_url(ctx: &WorkerContext, url: &str) -> anyhow::Result<RunStats> {
    validate_fm_poland_url(url, ctx.config.fm_poland_allow_insecure_http)?;
    let now = Utc::now();
    let budget = fetch_runtime::reserve_budget(&ctx.pool, SOURCE_TYPE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "FM Poland budget exhausted; skipping poll"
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
            let message = format!("FM Poland HTTP {}", status.as_u16());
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
            bail!("FM Poland fetch failed: {message}");
        }
        Err(error) => {
            let error = error.context("fetching FM Poland node list");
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
    let drafts = match parse_nodes(&fetched.body) {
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
/// paths are testable without reaching the real API.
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

/// Parse an FM Poland `nodes` response into repeater drafts.
///
/// Nodes without finite, in-range `LAT`/`LONG` are skipped: they cannot be
/// mapped. Nodes outside Poland are kept because the network is global.
///
/// A body without a `nodes` object is an error. Every node value must be an
/// object containing at least one known node field; a `null`, scalar, array,
/// empty object, or object with only unknown fields is an error. Such a partial
/// or changed shape cannot be distinguished from a broken upstream, and
/// returning the recognizable subset would let reconciliation mark every absent
/// FM Poland row `OFFLINE`. A valid object of nodes that all lack coordinates is
/// different: every value is still recognizable and legitimately yields
/// `Ok(vec![])`. An empty `nodes` object always yields `Ok(vec![])` so
/// reconciliation still runs.
pub fn parse_nodes(body: &str) -> anyhow::Result<Vec<RepeaterDraft>> {
    let root: Value = serde_json::from_str(body).context("parsing the FM Poland response")?;
    let nodes = root
        .get("nodes")
        .and_then(Value::as_object)
        .context("the FM Poland response has no `nodes` object; refusing to reconcile")?;

    for (key, value) in nodes {
        if key.trim().is_empty() {
            bail!("the FM Poland response contains a blank node key; refusing to reconcile");
        }
        if !is_node_object(value) {
            bail!(
                "the FM Poland node {key:?} is not a recognizable node object; \
                 refusing to reconcile"
            );
        }
    }

    let observed_at = Utc::now();
    let mut drafts = Vec::with_capacity(nodes.len());

    for (key, value) in nodes {
        let source_id = key.trim();
        if source_id.is_empty() {
            continue;
        }
        let Some(node) = value.as_object() else {
            continue;
        };
        let Some(location) = location(node) else {
            continue;
        };

        drafts.push(draft(source_id, node, location, observed_at));
    }

    Ok(drafts)
}

fn draft(
    source_id: &str,
    node: &Map<String, Value>,
    location: GeoPoint,
    observed_at: DateTime<Utc>,
) -> RepeaterDraft {
    let location_name = text_field(node, "Location");

    let mut draft = RepeaterDraft {
        source_type: SOURCE_TYPE,
        source_id: source_id.to_string(),
        // The node key may be a callsign or a network name; it is the only
        // stable identifier the source exposes.
        callsign: callsign(source_id),
        // `name` is the city/description column; FM Poland exposes `Location`.
        name: location_name.clone(),
        repeater_kind: repeater_kind(type_code(node)),
        location: Some(location),
        location_name: location_name.clone(),
        freq_tx_hz: frequency_hz(node, "TXFREQ"),
        freq_rx_hz: frequency_hz(node, "RXFREQ"),
        // FM Poland is an FM/SvxLink network; DMR color codes do not apply.
        color_code: None,
        ctcss_tenths_hz: ctcss_tenths_hz(node),
        mode: text_field(node, "Mode"),
        // Every node present in a successful response is online. Absent nodes
        // are reconciled to `OFFLINE` by the writer.
        status: "ONLINE",
        // The design maps `Location` to `description` as well as
        // `location_name`; the source has no separate notes field.
        description: location_name,
        website: text_field(node, "Website"),
        last_seen_at: Some(observed_at),
        raw: Value::Object(node.clone()),
        row_hash: String::new(),
    };
    draft.row_hash = repeater_row_hash(&draft);
    draft
}

/// Whether a `nodes` value looks like an FM Poland node object.
///
/// Recognizability means the object carries at least one known node field, not
/// that the node is usable: a node without coordinates is still recognizable
/// and is skipped later. Every value must pass this check; a single valid node
/// alongside a `null`, scalar, array, or empty object means the upstream shape
/// changed and the poll must not reconcile.
fn is_node_object(value: &Value) -> bool {
    const NODE_FIELDS: [&str; 11] = [
        "LAT",
        "LONG",
        "TXFREQ",
        "RXFREQ",
        "Mode",
        "Type",
        "Location",
        "Website",
        "CTCSS",
        "LinkedTo",
        "DefaultTG",
    ];

    value
        .as_object()
        .is_some_and(|node| NODE_FIELDS.iter().any(|key| node.contains_key(*key)))
}

fn callsign(source_id: &str) -> Option<String> {
    if source_id.chars().count() <= MAX_CALLSIGN_CHARS {
        Some(source_id.to_string())
    } else {
        // Keep the full key in `source_id`; the narrower callsign column must
        // not fail the whole poll.
        None
    }
}

/// Map the FM Poland `Type` code to a repeater kind.
fn repeater_kind(raw: Option<i64>) -> &'static str {
    match raw {
        Some(1 | 2) => "HOTSPOT",
        Some(3) => "REPEATER",
        Some(4) => "NODE",
        Some(5) => "VOIP",
        _ => "UNKNOWN",
    }
}

/// Read the numeric `Type` code, accepting JSON numbers and numeric strings.
///
/// The source sometimes serializes integral codes as floating-point values
/// (`3.0`); those must behave exactly like `3`.
fn type_code(node: &Map<String, Value>) -> Option<i64> {
    match node.get("Type")? {
        Value::Number(number) => {
            if let Some(value) = number.as_i64() {
                return Some(value);
            }
            let value = number.as_f64()?;
            integral_code(value)
        }
        Value::String(text) => integral_code(text.trim().parse::<f64>().ok()?),
        _ => None,
    }
}

fn integral_code(value: f64) -> Option<i64> {
    if !value.is_finite()
        || value.fract() != 0.0
        || value < i64::MIN as f64
        || value > i64::MAX as f64
    {
        return None;
    }
    Some(value as i64)
}

/// Read a string field, accepting JSON numbers for ids and codes.
fn text_field(node: &Map<String, Value>, key: &str) -> Option<String> {
    let text = match node.get(key)? {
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

fn location(node: &Map<String, Value>) -> Option<GeoPoint> {
    let lat = number_field(node, "LAT")?;
    let lon = number_field(node, "LONG")?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    Some(GeoPoint { lat, lon })
}

fn number_field(node: &Map<String, Value>, key: &str) -> Option<f64> {
    let value = match node.get(key)? {
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    value.is_finite().then_some(value)
}

fn frequency_hz(node: &Map<String, Value>, key: &str) -> Option<i64> {
    mhz_to_hz(number_field(node, key)?)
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

/// Convert a CTCSS tone in Hz to tenths of a hertz (`100.0` → `1000`).
fn ctcss_tenths_hz(node: &Map<String, Value>) -> Option<i32> {
    let hz = number_field(node, "CTCSS")?;
    if !hz.is_finite() || hz <= 0.0 {
        return None;
    }
    let tenths = (hz * 10.0).round();
    if !tenths.is_finite() || tenths <= 0.0 || tenths > MAX_CTCSS_TENTHS_HZ as f64 {
        return None;
    }
    Some(tenths as i32)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use serde_json::{Value, json};
    use sqlx::PgPool;

    use super::*;

    const FIXTURE: &str = include_str!("fixtures/fm_poland.json");

    fn draft_for<'a>(drafts: &'a [RepeaterDraft], source_id: &str) -> &'a RepeaterDraft {
        drafts
            .iter()
            .find(|draft| draft.source_id == source_id)
            .unwrap_or_else(|| panic!("missing draft for {source_id}"))
    }

    #[test]
    fn parse_nodes_maps_coordinated_node() {
        let drafts = parse_nodes(FIXTURE).expect("parse");

        assert_eq!(drafts.len(), 1);
        let draft = draft_for(&drafts, "HF2K");
        assert_eq!(draft.source_type, "FM_POLAND");
        assert_eq!(draft.freq_tx_hz, Some(145_250_000));
        assert_eq!(draft.freq_rx_hz, Some(145_250_000));
        assert_eq!(draft.ctcss_tenths_hz, Some(1000));
        assert_eq!(draft.repeater_kind, "REPEATER");
        assert_eq!(draft.status, "ONLINE");
        assert!(draft.last_seen_at.is_some());
        assert!(
            drafts.iter().all(|draft| draft.source_id != "NOCOORD"),
            "nodes without coordinates must be skipped"
        );
    }

    #[test]
    fn parse_nodes_maps_metadata_and_source_identity() {
        let drafts = parse_nodes(FIXTURE).expect("parse");
        let draft = draft_for(&drafts, "HF2K");

        assert_eq!(draft.callsign.as_deref(), Some("HF2K"));
        assert_eq!(draft.name.as_deref(), Some("Elbląg"));
        assert_eq!(draft.location_name.as_deref(), Some("Elbląg"));
        assert_eq!(draft.description.as_deref(), Some("Elbląg"));
        assert_eq!(draft.mode.as_deref(), Some("WIDE FM"));
        assert_eq!(draft.website.as_deref(), Some("http://www.fm-poland.pl"));
        assert_eq!(draft.color_code, None);
        assert_eq!(
            draft.location,
            Some(GeoPoint {
                lat: 54.1604817,
                lon: 19.4107178,
            })
        );
        assert_eq!(draft.raw["Type"], "3");
        assert_eq!(draft.raw["Location"], "Elbląg");
        assert_eq!(draft.row_hash.len(), 64);
    }

    #[test]
    fn parse_nodes_keeps_nodes_outside_poland() {
        let body = json!({
            "nodes": {
                "AI4NJ": {
                    "LAT": "26.0076716",
                    "LONG": "-80.1575505",
                    "TXFREQ": "445.0",
                    "RXFREQ": "445.0",
                    "Mode": "WIDE FM",
                    "Type": "3",
                    "Location": "Hollywood FL"
                }
            }
        })
        .to_string();

        let drafts = parse_nodes(&body).expect("parse");
        assert_eq!(drafts.len(), 1);
        assert_eq!(
            drafts[0].location,
            Some(GeoPoint {
                lat: 26.0076716,
                lon: -80.1575505,
            })
        );
    }

    #[test]
    fn parse_nodes_skips_nodes_without_finite_coordinates() {
        let body = json!({
            "nodes": {
                "MISSING": {"TXFREQ": "145.25"},
                "EMPTY": {"LAT": "", "LONG": ""},
                "NAN": {"LAT": "NaN", "LONG": "21.0"},
                "INF": {"LAT": "52.0", "LONG": "inf"},
                "LAT_RANGE": {"LAT": "91.0", "LONG": "21.0"},
                "LON_RANGE": {"LAT": "52.0", "LONG": "-181.0"},
                "OK": {"LAT": "52.0", "LONG": "21.0"}
            }
        })
        .to_string();

        let drafts = parse_nodes(&body).expect("parse");
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].source_id, "OK");
    }

    #[test]
    fn parse_nodes_maps_every_type_code() {
        let node = |kind: Value| json!({"LAT": "52.0", "LONG": "21.0", "Type": kind});
        let body = json!({
            "nodes": {
                "ONE": node(json!("1")),
                "TWO": node(json!("2")),
                "THREE": node(json!("3")),
                "FOUR": node(json!("4")),
                "FIVE": node(json!("5")),
                "SIX": node(json!("6")),
                "EMPTY": node(json!("")),
                "NUMERIC": json!({"LAT": "52.0", "LONG": "21.0", "Type": 4}),
                "FLOAT": json!({"LAT": "52.0", "LONG": "21.0", "Type": 3.0}),
                "STRING_FLOAT": json!({"LAT": "52.0", "LONG": "21.0", "Type": "3.0"}),
                "MISSING": json!({"LAT": "52.0", "LONG": "21.0"})
            }
        })
        .to_string();

        let drafts = parse_nodes(&body).expect("parse");
        assert_eq!(draft_for(&drafts, "ONE").repeater_kind, "HOTSPOT");
        assert_eq!(draft_for(&drafts, "TWO").repeater_kind, "HOTSPOT");
        assert_eq!(draft_for(&drafts, "THREE").repeater_kind, "REPEATER");
        assert_eq!(draft_for(&drafts, "FOUR").repeater_kind, "NODE");
        assert_eq!(draft_for(&drafts, "FIVE").repeater_kind, "VOIP");
        assert_eq!(draft_for(&drafts, "SIX").repeater_kind, "UNKNOWN");
        assert_eq!(draft_for(&drafts, "EMPTY").repeater_kind, "UNKNOWN");
        assert_eq!(draft_for(&drafts, "NUMERIC").repeater_kind, "NODE");
        assert_eq!(
            draft_for(&drafts, "FLOAT").repeater_kind,
            "REPEATER",
            "a numeric 3.0 Type must behave like 3"
        );
        assert_eq!(draft_for(&drafts, "STRING_FLOAT").repeater_kind, "REPEATER");
        assert_eq!(draft_for(&drafts, "MISSING").repeater_kind, "UNKNOWN");
    }

    #[test]
    fn parse_nodes_rounds_mhz_and_rejects_unusable_frequencies_and_ctcss() {
        let body = json!({
            "nodes": {
                "PRECISE": {
                    "LAT": "52.0",
                    "LONG": "21.0",
                    "TXFREQ": "145.2375",
                    "RXFREQ": "145.23755",
                    "CTCSS": "88.5"
                },
                "BAD": {
                    "LAT": "52.0",
                    "LONG": "21.0",
                    "TXFREQ": "0",
                    "RXFREQ": "-145.0",
                    "CTCSS": "0"
                },
                "NAN": {
                    "LAT": "52.0",
                    "LONG": "21.0",
                    "TXFREQ": "NaN",
                    "RXFREQ": "inf",
                    "CTCSS": "NaN"
                },
                "EMPTY": {
                    "LAT": "52.0",
                    "LONG": "21.0",
                    "TXFREQ": "",
                    "RXFREQ": "",
                    "CTCSS": ""
                },
                "NUMERIC": {
                    "LAT": 52.0,
                    "LONG": 21.0,
                    "TXFREQ": 145.25,
                    "RXFREQ": 145.25,
                    "CTCSS": 100.0
                },
                "TOOHIGH": {
                    "LAT": "52.0",
                    "LONG": "21.0",
                    "TXFREQ": "10001.0",
                    "RXFREQ": "145.25",
                    "CTCSS": "300.1"
                },
                "MAXIMUM": {
                    "LAT": "52.0",
                    "LONG": "21.0",
                    "TXFREQ": "10000.0",
                    "RXFREQ": "145.25",
                    "CTCSS": "300.0"
                }
            }
        })
        .to_string();

        let drafts = parse_nodes(&body).expect("parse");

        let precise = draft_for(&drafts, "PRECISE");
        assert_eq!(precise.freq_tx_hz, Some(145_237_500));
        assert_eq!(precise.freq_rx_hz, Some(145_237_550));
        assert_eq!(precise.ctcss_tenths_hz, Some(885));

        for source_id in ["BAD", "NAN", "EMPTY"] {
            let draft = draft_for(&drafts, source_id);
            assert_eq!(draft.freq_tx_hz, None, "{source_id} tx");
            assert_eq!(draft.freq_rx_hz, None, "{source_id} rx");
            assert_eq!(draft.ctcss_tenths_hz, None, "{source_id} ctcss");
        }

        let too_high = draft_for(&drafts, "TOOHIGH");
        assert_eq!(too_high.freq_tx_hz, None);
        assert_eq!(too_high.freq_rx_hz, Some(145_250_000));
        assert_eq!(too_high.ctcss_tenths_hz, None);

        let maximum = draft_for(&drafts, "MAXIMUM");
        assert_eq!(maximum.freq_tx_hz, Some(10_000_000_000));
        assert_eq!(maximum.ctcss_tenths_hz, Some(3000));

        let numeric = draft_for(&drafts, "NUMERIC");
        assert_eq!(numeric.freq_tx_hz, Some(145_250_000));
        assert_eq!(numeric.freq_rx_hz, Some(145_250_000));
        assert_eq!(numeric.ctcss_tenths_hz, Some(1000));
    }

    #[test]
    fn parse_nodes_accepts_an_empty_nodes_object() {
        let drafts = parse_nodes(r#"{"nodes":{}}"#).expect("empty nodes object");
        assert!(
            drafts.is_empty(),
            "an empty nodes object must parse to Ok(vec![]) so reconciliation runs"
        );
    }

    #[test]
    fn parse_nodes_rejects_malformed_bodies() {
        for body in [
            "not json",
            "[]",
            "null",
            "{}",
            r#"{"nodes":[]}"#,
            r#"{"nodes":null}"#,
            r#"{"nodes":"x"}"#,
        ] {
            let error = parse_nodes(body).expect_err("malformed body must not reconcile");
            assert!(
                error.to_string().contains("FM Poland"),
                "{body:?} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn parse_nodes_rejects_a_nodes_object_without_node_objects() {
        // A non-empty object of junk would otherwise parse to an empty draft
        // list, and `run_once` would reconcile every stored node offline.
        for body in [
            r#"{"nodes":{"A":null,"B":"x","C":[]}}"#,
            r#"{"nodes":{"A":{},"B":{}}}"#,
        ] {
            let error = parse_nodes(body).expect_err("no node objects must not reconcile");
            assert!(
                error.to_string().contains("not a recognizable node object"),
                "{body} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn parse_nodes_rejects_a_blank_node_key() {
        let body = json!({
            "nodes": {
                "": {
                    "LAT": "52.0",
                    "LONG": "21.0",
                    "Mode": "FM",
                    "Type": "3"
                }
            }
        })
        .to_string();

        let error = parse_nodes(&body).expect_err("blank node keys must not reconcile");
        assert!(
            error.to_string().contains("blank node key"),
            "the blank key should be named: {error}"
        );
    }

    #[test]
    fn parse_nodes_rejects_junk_alongside_a_valid_node() {
        // One good node plus a shape-changed value must fail the whole poll:
        // accepting the subset would mark every absent stored node offline.
        let body = json!({
            "nodes": {
                "HF2K": {
                    "LAT": "54.1604817",
                    "LONG": "19.4107178",
                    "TXFREQ": "145.25",
                    "Mode": "WIDE FM",
                    "Type": "3"
                },
                "JUNK": {}
            }
        })
        .to_string();

        let error = parse_nodes(&body).expect_err("junk beside a valid node must not reconcile");
        assert!(
            error.to_string().contains("JUNK"),
            "the offending node should be named: {error}"
        );
    }

    #[test]
    fn parse_nodes_rejects_null_array_and_scalar_values() {
        for junk in [
            json!(null),
            json!(["LAT", "52.0"]),
            json!("node"),
            json!(42),
        ] {
            let body = json!({
                "nodes": {
                    "REAL": {"LAT": "52.0", "LONG": "21.0"},
                    "JUNK": junk
                }
            })
            .to_string();

            let error = parse_nodes(&body).expect_err("non-object node values must not reconcile");
            assert!(
                error.to_string().contains("JUNK"),
                "{body} produced an unrelated error: {error}"
            );
        }
    }

    #[test]
    fn parse_nodes_accepts_a_recognizable_node_without_coordinates() {
        let body = json!({
            "nodes": {
                "NOCOORD": {"TXFREQ": "145.25", "Mode": "VOIP", "LinkedTo": "HF2K"}
            }
        })
        .to_string();

        let drafts = parse_nodes(&body).expect("a node without coordinates is recognizable");
        assert!(
            drafts.is_empty(),
            "the valid node must be skipped, not turn the response into an error"
        );
    }

    #[test]
    fn parse_nodes_keeps_long_node_keys_but_drops_the_callsign() {
        let long_key = "N".repeat(MAX_CALLSIGN_CHARS + 1);
        let body = format!(r#"{{"nodes":{{"{long_key}":{{"LAT":"52.0","LONG":"21.0"}}}}}}"#);

        let drafts = parse_nodes(&body).expect("parse");
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].source_id, long_key);
        assert_eq!(
            drafts[0].callsign, None,
            "the narrower callsign column must not fail the poll"
        );
    }

    #[test]
    fn parse_nodes_rejects_junk_values_alongside_real_nodes() {
        let body = json!({
            "nodes": {
                "JUNK": null,
                "REAL": {"LAT": "52.0", "LONG": "21.0"}
            }
        })
        .to_string();

        assert!(
            parse_nodes(&body).is_err(),
            "a null node value beside a real node is a shape failure"
        );
    }

    #[test]
    fn row_hash_tracks_typed_fields_but_not_last_seen() {
        let first = parse_nodes(FIXTURE).expect("first parse");
        let second = parse_nodes(FIXTURE).expect("second parse");
        assert_eq!(
            first[0].row_hash, second[0].row_hash,
            "last_seen_at must not affect the row hash"
        );

        let mut changed = first[0].clone();
        changed.freq_tx_hz = Some(145_300_000);
        assert_ne!(first[0].row_hash, repeater_row_hash(&changed));

        let mut moved = first[0].clone();
        let location = moved.location.expect("location");
        moved.location = Some(GeoPoint {
            lat: location.lat + 1e-9,
            lon: location.lon,
        });
        assert_ne!(
            first[0].row_hash,
            repeater_row_hash(&moved),
            "full location precision must affect the hash"
        );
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
    fn endpoint_prefers_https_and_cache_key_is_a_stable_alias() {
        assert!(API_URL.starts_with("https://"));
        assert_eq!(REQUEST_KEY, "fmpoland:api");
        assert!(!REQUEST_KEY.contains("://"));
        assert!(!REQUEST_KEY.contains('?'));
    }

    #[tokio::test]
    async fn fetch_body_reports_304_200_and_http_errors() {
        let client = reqwest::Client::new();

        let ok = spawn_http_server("200 OK", r#"{"nodes":{}}"#);
        match fetch_body(&client, &ok, None, None).await.expect("200") {
            FetchOutcome::Body(fetched) => assert_eq!(fetched.body, r#"{"nodes":{}}"#),
            _ => panic!("expected a body"),
        }

        let not_modified = spawn_http_server("304 Not Modified", "");
        assert!(matches!(
            fetch_body(&client, &not_modified, Some("\"v1\""), None)
                .await
                .expect("304"),
            FetchOutcome::NotModified
        ));

        let error = spawn_http_server("500 Internal Server Error", "down");
        match fetch_body(&client, &error, None, None)
            .await
            .expect("classified HTTP error")
        {
            FetchOutcome::HttpError { status, .. } => assert_eq!(status.as_u16(), 500),
            _ => panic!("expected an HTTP error"),
        }
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn empty_nodes_object_reconciles_fm_poland_rows_offline(pool: PgPool) {
        let drafts = parse_nodes(FIXTURE).expect("parse");
        let stats = upsert_repeaters(&pool, SOURCE_TYPE, &drafts, true)
            .await
            .expect("insert");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        // A successful poll with no nodes must mark the absent node OFFLINE.
        let empty = parse_nodes(r#"{"nodes":{}}"#).expect("empty nodes object");
        let stats = upsert_repeaters(&pool, SOURCE_TYPE, &empty, true)
            .await
            .expect("reconcile");
        assert_eq!(
            stats,
            RunStats {
                seen: 0,
                changed: 1
            }
        );

        let (status,): (String,) = sqlx::query_as(
            "SELECT status FROM live_repeaters \
             WHERE source_type = 'FM_POLAND' AND source_id = 'HF2K'",
        )
        .fetch_one(&pool)
        .await
        .expect("reconciled row");
        assert_eq!(status, "OFFLINE");

        let history: Vec<(String, String)> = sqlx::query_as(
            "SELECT change_kind, status FROM live_repeater_history \
             WHERE source_type = 'FM_POLAND' AND source_id = 'HF2K' ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .expect("history rows");
        assert_eq!(
            history,
            vec![
                ("NEW".to_string(), "ONLINE".to_string()),
                ("OFFLINE".to_string(), "OFFLINE".to_string()),
            ]
        );

        // A second empty poll must not append another OFFLINE history row.
        let stats = upsert_repeaters(&pool, SOURCE_TYPE, &empty, true)
            .await
            .expect("second reconcile");
        assert_eq!(stats.changed, 0);
        let history: Vec<(String, String)> = sqlx::query_as(
            "SELECT change_kind, status FROM live_repeater_history \
             WHERE source_type = 'FM_POLAND' AND source_id = 'HF2K' ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .expect("history rows after second reconcile");
        assert_eq!(history.len(), 2, "{history:?}");
    }
}
