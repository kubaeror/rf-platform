//! OpenStreetMap communication-infrastructure adapter for `external_sites`.
//!
//! The worker queries the Overpass API once per voivodeship, clips every point
//! to the committed simplified Polish boundary, maps OSM tags to the external
//! site categories, and upserts the result as `source = 'OSM'`. The sixteen
//! bounding boxes overlap at their edges, so responses are de-duplicated by
//! `(type, id)`.
//!
//! OSM is ODbL 1.0. The adapter never writes `external_site_channels`: the
//! source has no systematic frequency/channel data.
//!
//! The embedded `osm_parks_poland.geojson` boundary is the simplified
//! 16-voivodeship GeoJSON from `ppatrzyk/polska-geojson` (MIT-style open data);
//! the simplified shape is only used to reject points outside Poland.

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ACCEPT_ENCODING, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "OSM";
const LICENSE: &str = "ODbL-1.0";
const ATTRIBUTION: &str = "© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)";
const CONFIDENCE: &str = "MEDIUM";
const USER_AGENT_VALUE: &str = "rf-platform-osm/0.1";
const BATCH_SIZE: usize = 500;
const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
const DEFAULT_REQUEST_DELAY: Duration = Duration::from_secs(3);

/// Public Overpass instances tried after the configured primary endpoint.
///
/// `overpass.kumi.systems` is deliberately absent: it is an alias of the same
/// Private.coffee backend. On 2026-12-04 both returned an HTML runtime-error
/// page (missing database). The Geofabrik-Europe mirror answered the full
/// per-voivodeship query (including mazowieckie in 76 s) and is tried first;
/// VK Maps served a small query but returned 504 on the full one, so it is a
/// second chance rather than the primary fallback.
pub const OVERPASS_FALLBACK_ENDPOINTS: [&str; 3] = [
    "https://ovp.dresel.systems/api/interpreter",
    "https://maps.vk.com/osm/tools/overpass/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
];

const QUERY_TEMPLATE: &str = r#"[out:json][timeout:240][maxsize:268435456][bbox:{bbox}];
(
  nwr["tower:type"="communication"];
  nwr["man_made"="communications_tower"];
  nwr["man_made"="antenna"];
  nwr["amenity"="repeater"];
  nwr["communication"="repeater"];
  nwr["amenity"="bts"];
  nwr["telecom"="exchange"];
);
out center tags;"#;

/// The sixteen voivodeship bounding boxes in Overpass order
/// `south,west,north,east` (not GeoJSON `west,south,east,north`).
pub const VOIVODESHIP_BBOXES: [(&str, &str); 16] = [
    ("śląskie", "49.394,18.035,51.098,19.964"),
    ("opolskie", "49.9725,16.9079,51.1941,18.6954"),
    ("wielkopolskie", "51.1037,15.7763,53.6559,19.1025"),
    ("zachodniopomorskie", "52.6247,14.1237,54.5696,16.9821"),
    ("świętokrzyskie", "50.1866,19.7044,51.3394,21.869"),
    ("kujawsko-pomorskie", "52.3321,17.2481,53.7811,19.7616"),
    ("podlaskie", "52.2799,21.6036,54.4104,23.9463"),
    ("dolnośląskie", "50.0963,14.8196,51.8048,17.7953"),
    ("podkarpackie", "49.002,21.1422,50.8205,23.5479"),
    ("małopolskie", "49.1787,19.0981,50.5192,21.4164"),
    ("pomorskie", "53.491,16.6991,54.8364,19.6487"),
    ("warmińsko-mazurskie", "53.1391,19.1293,54.4533,22.8061"),
    ("łódzkie", "50.8433,18.0745,52.3939,20.6593"),
    ("mazowieckie", "51.0131,19.2592,53.4809,23.1284"),
    ("lubelskie", "50.2518,21.6155,52.2878,24.1454"),
    ("lubuskie", "51.364,14.535,53.124,16.4162"),
];

/// ASCII slugs aligned with [`VOIVODESHIP_BBOXES`], used in redacted keys.
pub const VOIVODESHIP_SLUGS: [&str; 16] = [
    "pl-slaskie",
    "pl-opolskie",
    "pl-wielkopolskie",
    "pl-zachodniopomorskie",
    "pl-swietokrzyskie",
    "pl-kujawsko-pomorskie",
    "pl-podlaskie",
    "pl-dolnoslaskie",
    "pl-podkarpackie",
    "pl-malopolskie",
    "pl-pomorskie",
    "pl-warminsko-mazurskie",
    "pl-lodzkie",
    "pl-mazowieckie",
    "pl-lubelskie",
    "pl-lubuskie",
];

/// Stable redacted endpoint alias; raw URLs and query strings never enter
/// `fetch_cache`.
pub fn endpoint_alias(endpoint: &str) -> String {
    let lower = endpoint.to_ascii_lowercase();
    if lower.contains("overpass-api.de") {
        return "overpass-api-de".to_string();
    }
    if lower.contains("ovp.dresel.systems") {
        return "dresel".to_string();
    }
    if lower.contains("maps.vk.com") {
        return "vk-maps".to_string();
    }
    if lower.contains("overpass.private.coffee") {
        return "private-coffee".to_string();
    }
    let hash = http_cache::sha256_hex(endpoint.as_bytes());
    let prefix = if is_loopback_endpoint(endpoint) {
        "mock"
    } else {
        "endpoint"
    };
    format!("{prefix}-{}", &hash[..8])
}

/// Per-query, per-endpoint cache key: `osm:overpass:{slug}:{alias}`.
pub fn cache_request_key(voivodeship_index: usize, endpoint: &str) -> String {
    let slug = VOIVODESHIP_SLUGS
        .get(voivodeship_index)
        .copied()
        .unwrap_or("unknown");
    http_cache::redacted_key("osm", &["overpass", slug, &endpoint_alias(endpoint)])
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OsmSite {
    pub external_id: String,
    pub category: String,
    pub name: Option<String>,
    pub operator: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub tags: Value,
}

#[derive(Debug, Deserialize)]
struct OverpassResponse {
    #[serde(default)]
    remark: Option<String>,
    #[serde(default)]
    elements: Vec<OverpassElement>,
}

#[derive(Debug, Deserialize)]
struct OverpassElement {
    #[serde(rename = "type")]
    kind: String,
    id: i64,
    #[serde(default)]
    lat: Option<f64>,
    #[serde(default)]
    lon: Option<f64>,
    #[serde(default)]
    center: Option<OverpassCenter>,
    #[serde(default)]
    tags: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct OverpassCenter {
    lat: f64,
    lon: f64,
}

#[derive(Debug, Deserialize)]
struct FeatureCollection {
    features: Vec<GeoJsonFeature>,
}

#[derive(Debug, Deserialize)]
struct GeoJsonFeature {
    geometry: Geometry,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum Geometry {
    Polygon {
        coordinates: Vec<Vec<Vec<f64>>>,
    },
    MultiPolygon {
        coordinates: Vec<Vec<Vec<Vec<f64>>>>,
    },
}

/// A parsed Polish boundary: every polygon is an outer ring followed by holes.
struct PolandClip {
    polygons: Vec<Vec<Vec<(f64, f64)>>>,
}

/// Builds the Overpass query for one bounding box.
pub fn query_for_bbox(bbox: &str) -> String {
    QUERY_TEMPLATE.replace("{bbox}", bbox)
}

/// Parses an Overpass response, clips to Poland, maps categories, and
/// de-duplicates repeated elements from overlapping voivodeship bboxes.
///
/// An HTTP-200 response with a top-level `remark` is an Overpass runtime error,
/// not data, and is rejected here.
pub fn parse_overpass(body: &[u8]) -> Result<Vec<OsmSite>> {
    let response: OverpassResponse =
        serde_json::from_slice(body).context("invalid OSM Overpass JSON")?;

    if let Some(remark) = response
        .remark
        .as_deref()
        .map(str::trim)
        .filter(|remark| !remark.is_empty())
    {
        bail!("OSM Overpass remark: {remark}");
    }

    let clip = poland_clip();
    let mut sites: BTreeMap<String, OsmSite> = BTreeMap::new();

    for element in response.elements {
        if !matches!(element.kind.as_str(), "node" | "way" | "relation") {
            continue;
        }

        let coordinates = match element.kind.as_str() {
            "node" => element.lat.zip(element.lon),
            "way" | "relation" => element.center.map(|center| (center.lat, center.lon)),
            _ => None,
        };
        let Some((lat, lon)) = coordinates else {
            continue;
        };
        if !lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
        {
            continue;
        }
        if !clip.contains(lon, lat) {
            continue;
        }
        // These are known OSM false positives for this theme: a village or a
        // hairdresser carrying a `tower:type=communication` flag.
        if element.tags.contains_key("place") || element.tags.contains_key("shop") {
            continue;
        }

        let external_id = format!("{}/{}", element.kind, element.id);
        let name = tag_value(&element.tags, "name");
        let operator = tag_value(&element.tags, "operator");
        let category = category_for(&element.tags);
        let tags = site_tags(&element.kind, element.id, &element.tags);

        sites.insert(
            external_id.clone(),
            OsmSite {
                external_id,
                category: category.to_string(),
                name,
                operator,
                lat,
                lon,
                tags,
            },
        );
    }

    Ok(sites.into_values().collect())
}

/// Upserts every OSM site and prunes rows that disappeared from a complete
/// snapshot.
///
/// The prune only runs when the new snapshot has at least as many rows as the
/// source currently holds (the hotspot adapter's 50% guard). A caller must only
/// invoke this after every voivodeship request succeeded; a partial response
/// never reaches the prune path.
pub async fn upsert(
    pool: &PgPool,
    sites: &[OsmSite],
    run_start: DateTime<Utc>,
) -> Result<RunStats> {
    let mut by_id: BTreeMap<String, &OsmSite> = BTreeMap::new();
    for site in sites {
        by_id.insert(site.external_id.clone(), site);
    }
    let unique: Vec<&OsmSite> = by_id.into_values().collect();

    let mut tx = pool.begin().await?;
    for chunk in unique.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_sites
                 (source, external_id, category, name, operator, tags, license,
                  attribution, confidence, location, fetched_at, updated_at)
             ",
        );
        query.push_values(chunk, |mut row, site| {
            row.push_bind(SOURCE)
                .push_bind(&site.external_id)
                .push_bind(&site.category)
                .push_bind(&site.name)
                .push_bind(&site.operator)
                .push_bind(&site.tags)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(CONFIDENCE)
                .push("ST_SetSRID(ST_MakePoint(")
                .push_bind_unseparated(site.lon)
                .push_unseparated(", ")
                .push_bind_unseparated(site.lat)
                .push_unseparated("), 4326)::geography")
                .push("now()")
                .push("now()");
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 category = EXCLUDED.category, \
                 name = EXCLUDED.name, \
                 operator = EXCLUDED.operator, \
                 tags = EXCLUDED.tags, \
                 license = EXCLUDED.license, \
                 attribution = EXCLUDED.attribution, \
                 confidence = EXCLUDED.confidence, \
                 location = EXCLUDED.location, \
                 fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now()",
        );
        query.build().execute(&mut *tx).await?;
    }

    if !unique.is_empty() {
        let existing: i64 =
            sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = $1")
                .bind(SOURCE)
                .fetch_one(&mut *tx)
                .await?;
        if (unique.len() as i64) * 2 >= existing {
            let pruned = sqlx::query(
                "DELETE FROM external_sites
                 WHERE source = $1 AND fetched_at < $2",
            )
            .bind(SOURCE)
            .bind(run_start)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if pruned > 0 {
                tracing::info!(pruned, "pruned stale OSM sites");
            }
        } else {
            tracing::warn!(
                new_entries = unique.len(),
                existing,
                "skipping OSM prune: snapshot is smaller than half the current rows"
            );
        }
    }

    tx.commit().await?;
    Ok(RunStats {
        seen: unique.len() as i64,
        changed: unique.len() as i64,
        skipped: false,
    })
}

/// Builds the endpoint chain: the configured primary endpoint followed by the
/// public fallbacks. Loopback endpoints (the integration-test mock or a local
/// mirror) never chain to the public internet.
pub fn endpoint_chain(primary: &str) -> Vec<String> {
    let mut endpoints = vec![primary.to_string()];
    if !is_loopback_endpoint(primary) {
        for endpoint in OVERPASS_FALLBACK_ENDPOINTS {
            if endpoint != primary && !endpoints.iter().any(|known| known == endpoint) {
                endpoints.push(endpoint.to_string());
            }
        }
    }
    endpoints
}

struct FetchedOverpass {
    endpoint: String,
    queries: Vec<QueryFetch>,
}

struct QueryFetch {
    request_key: String,
    sites: Option<Vec<OsmSite>>,
    body: Option<Vec<u8>>,
    unchanged: bool,
}

/// Posts one voivodeship query, trying each endpoint in order.
///
/// OSM Overpass POST is the documented conditional-GET exception: no
/// `If-None-Match`/`If-Modified-Since` headers are sent; instead the response
/// body hash is stored per query and endpoint, and identical bodies skip the
/// parse/upsert path.
#[allow(clippy::too_many_arguments)]
async fn fetch_voivodeship(
    pool: &PgPool,
    client: &reqwest::Client,
    endpoints: &[String],
    query_index: usize,
    voivodeship: &str,
    request_body: &str,
    delay: Duration,
    now: DateTime<Utc>,
    requests_started: &AtomicUsize,
) -> Result<FetchedOverpass> {
    let mut last_error: Option<anyhow::Error> = None;

    for (index, endpoint) in endpoints.iter().enumerate() {
        if index > 0 && !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let request_key = cache_request_key(query_index, endpoint);
        let first_request = requests_started.fetch_add(1, Ordering::SeqCst) == 0;
        http_cache::reserve_request_budget(pool, SOURCE, &request_key, now, first_request).await?;
        let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;

        let response = match client
            .post(endpoint)
            .header(USER_AGENT, USER_AGENT_VALUE)
            .header(ACCEPT_ENCODING, "gzip")
            .form(&[("data", request_body)])
            .send()
            .await
        {
            Ok(response) => response,
            Err(error) => {
                let message = format!(
                    "OSM Overpass request failed: {}",
                    http_cache::without_url_message(&anyhow::Error::new(error))
                );
                http_cache::log_record_error_keep_budget(
                    pool,
                    SOURCE,
                    &request_key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                last_error = Some(anyhow::anyhow!(message));
                continue;
            }
        };

        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            let fallback = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                60
            } else {
                300
            };
            let next = http_cache::retry_after_at(response.headers(), now, fallback);
            let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                http_cache::ErrorStatus::RateLimited
            } else {
                http_cache::ErrorStatus::Error
            };
            let message =
                format!("OSM Overpass {voivodeship} rate limited or unavailable: HTTP {status}");
            http_cache::log_record_error_keep_budget(
                pool,
                SOURCE,
                &request_key,
                now,
                error_status,
                &message,
                Some(next),
            )
            .await;
            last_error = Some(anyhow::anyhow!(message));

            if status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || matches!(status.as_u16(), 502..=504)
            {
                continue;
            }
            return Err(anyhow::anyhow!(
                "OSM Overpass {voivodeship} rate limited or unavailable: HTTP {status}"
            ));
        }
        if !status.is_success() {
            let message = format!("OSM Overpass {voivodeship} HTTP {status}");
            http_cache::log_record_error_keep_budget(
                pool,
                SOURCE,
                &request_key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("OSM Overpass fetch failed: {message}");
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES)
        {
            let message = "OSM Overpass response exceeds the size limit";
            http_cache::log_record_error_keep_budget(
                pool,
                SOURCE,
                &request_key,
                now,
                http_cache::ErrorStatus::Error,
                message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }

        let bytes = match response.bytes().await {
            Ok(bytes) => bytes,
            Err(error) => {
                let message = format!(
                    "OSM Overpass body read failed: {}",
                    http_cache::without_url_message(&anyhow::Error::new(error))
                );
                http_cache::log_record_error_keep_budget(
                    pool,
                    SOURCE,
                    &request_key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("{message}");
            }
        };
        if bytes.len() as u64 > MAX_BODY_BYTES {
            let message = "OSM Overpass response exceeds the size limit";
            http_cache::log_record_error_keep_budget(
                pool,
                SOURCE,
                &request_key,
                now,
                http_cache::ErrorStatus::Error,
                message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
        let sha256 = http_cache::sha256_hex(&bytes);
        let unchanged = previous_hash.as_deref() == Some(sha256.as_str());
        if unchanged {
            http_cache::record_success(pool, SOURCE, &request_key, now, None, None, &sha256)
                .await?;
            return Ok(FetchedOverpass {
                endpoint: endpoint.clone(),
                queries: vec![QueryFetch {
                    request_key,
                    sites: None,
                    body: Some(bytes.to_vec()),
                    unchanged: true,
                }],
            });
        }

        let sites = match parse_overpass(&bytes) {
            Ok(sites) => sites,
            Err(error) => {
                let message = format!("OSM Overpass response rejected: {error}");
                http_cache::log_record_error_keep_budget(
                    pool,
                    SOURCE,
                    &request_key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                last_error = Some(error);
                continue;
            }
        };
        http_cache::record_success(pool, SOURCE, &request_key, now, None, None, &sha256).await?;
        return Ok(FetchedOverpass {
            endpoint: endpoint.clone(),
            queries: vec![QueryFetch {
                request_key,
                sites: Some(sites),
                body: None,
                unchanged: false,
            }],
        });
    }

    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("OSM Overpass has no endpoint")))
}

/// Fetches all sixteen voivodeship extracts, then upserts and prunes.
///
/// Each voivodeship is retried across the fallback endpoints on network
/// errors, throttling, and malformed responses. If every endpoint fails, the
/// run aborts before any database write: the previous snapshot stays.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("OSM has no bulk source URL"))?;
    run_with_endpoints(pool, &endpoint_chain(url)).await
}

/// Runs the worker against an explicit endpoint chain. Used by the fallback
/// integration test; production always goes through [`run`].
pub async fn run_with_endpoints(pool: &PgPool, endpoints: &[String]) -> Result<Option<RunStats>> {
    let url = endpoints
        .first()
        .ok_or_else(|| anyhow::anyhow!("OSM has no Overpass endpoint"))?;
    let now = Utc::now();
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let requests_started = AtomicUsize::new(0);

    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .build()?;
    let delay = inter_request_delay(url);
    let mut queries: Vec<QueryFetch> = Vec::with_capacity(VOIVODESHIP_BBOXES.len());
    let mut all_unchanged = true;
    let mut last_endpoint = String::new();

    for (index, (voivodeship, bbox)) in VOIVODESHIP_BBOXES.iter().enumerate() {
        if index > 0 && !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }

        let request_body = query_for_bbox(bbox);
        let fetched = match fetch_voivodeship(
            pool,
            &client,
            endpoints,
            index,
            voivodeship,
            &request_body,
            delay,
            now,
            &requests_started,
        )
        .await
        {
            Ok(fetched) => fetched,
            Err(error) => {
                if let Some(budget) = http_cache::is_budget_exhausted(&error)
                    && budget.first_request
                {
                    tracing::info!(
                        next_allowed_at = ?budget.next_allowed_at,
                        "OSM budget exhausted; skipping fetch"
                    );
                    return Ok(Some(RunStats {
                        skipped: true,
                        ..RunStats::default()
                    }));
                }
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error);
            }
        };
        last_endpoint = fetched.endpoint;
        for query in fetched.queries {
            if !query.unchanged {
                all_unchanged = false;
            }
            queries.push(query);
        }
    }

    let first_key = queries
        .first()
        .map(|query| query.request_key.clone())
        .unwrap_or_else(|| "osm:overpass:pl-slaskie:unknown".to_string());

    if all_unchanged && queries.len() == VOIVODESHIP_BBOXES.len() {
        let existing: i64 =
            sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = $1")
                .bind(SOURCE)
                .fetch_one(pool)
                .await?;
        tracing::info!(
            seen = existing,
            voivodeships = queries.len(),
            endpoint = %last_endpoint,
            "OSM Overpass content unchanged; skipping parse/upsert"
        );
        return Ok(Some(RunStats {
            seen: existing,
            changed: 0,
            skipped: false,
        }));
    }

    let mut sites: BTreeMap<String, OsmSite> = BTreeMap::new();
    for query in queries {
        let parsed = if let Some(sites) = query.sites {
            sites
        } else if let Some(body) = query.body {
            match parse_overpass(&body) {
                Ok(sites) => sites,
                Err(error) => {
                    let message = format!("OSM Overpass response rejected: {error}");
                    http_cache::log_record_error_keep_budget(
                        pool,
                        SOURCE,
                        &query.request_key,
                        now,
                        http_cache::ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                    let _ =
                        http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                    return Err(error);
                }
            }
        } else {
            continue;
        };
        for site in parsed {
            sites.insert(site.external_id.clone(), site);
        }
    }
    if sites.is_empty() {
        let message = "OSM Overpass response contains no valid sites";
        http_cache::log_record_error_keep_budget(
            pool,
            SOURCE,
            &first_key,
            now,
            http_cache::ErrorStatus::Error,
            message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        bail!("{message}");
    }

    let entries: Vec<OsmSite> = sites.into_values().collect();
    let stats = match upsert(pool, &entries, now).await {
        Ok(stats) => stats,
        Err(error) => {
            let message = format!(
                "OSM Overpass database write failed: {}",
                http_cache::without_url_message(&error)
            );
            http_cache::log_record_error_keep_budget(
                pool,
                SOURCE,
                &first_key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
    };
    tracing::info!(
        seen = stats.seen,
        voivodeships = VOIVODESHIP_BBOXES.len(),
        endpoint = %last_endpoint,
        "OSM Overpass import complete"
    );
    Ok(Some(stats))
}

/// The politeness pause between the sixteen sequential Overpass requests.
///
/// The public Overpass instances ask scripts to use one connection and to
/// space requests; the research recommends 3–5 s. A loopback endpoint (the
/// integration-test mock server or a local mirror) does not need the pause.
fn inter_request_delay(url: &str) -> Duration {
    if is_loopback_endpoint(url) {
        Duration::ZERO
    } else {
        DEFAULT_REQUEST_DELAY
    }
}

fn is_loopback_endpoint(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    rest.starts_with("127.0.0.1:") || rest.starts_with("localhost:") || rest.starts_with("[::1]:")
}

fn tag_value(tags: &BTreeMap<String, String>, key: &str) -> Option<String> {
    tags.get(key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn category_for(tags: &BTreeMap<String, String>) -> &'static str {
    let get = |key: &str| tags.get(key).map(String::as_str);

    if matches!(get("amenity"), Some("repeater"))
        || matches!(get("communication"), Some("repeater"))
    {
        "REPEATER"
    } else if matches!(get("amenity"), Some("bts")) {
        "BTS"
    } else if matches!(get("man_made"), Some("antenna")) {
        "ANTENNA"
    } else if matches!(get("tower:type"), Some("communication"))
        || matches!(
            get("man_made"),
            Some("tower" | "mast" | "communications_tower" | "chimney" | "water_tower")
        )
    {
        "TOWER"
    } else {
        "OTHER"
    }
}

/// Keeps the measured/structural OSM tags and drops unrelated media and
/// contact metadata. Provenance keys are added for every element.
fn site_tags(kind: &str, id: i64, tags: &BTreeMap<String, String>) -> Value {
    const TAG_KEYS: [&str; 14] = [
        "name",
        "short_name",
        "alt_name",
        "operator",
        "operator:short",
        "operator:wikidata",
        "height",
        "man_made",
        "building",
        "colour",
        "material",
        "start_date",
        "power",
        "structure",
    ];
    const TAG_PREFIXES: [&str; 5] = ["communication:", "tower:", "railway:", "ref:", "addr:"];

    let mut map = Map::new();
    map.insert("osm_type".to_string(), json!(kind));
    map.insert("osm_id".to_string(), json!(id));
    map.insert(
        "osm_url".to_string(),
        json!(format!("https://www.openstreetmap.org/{kind}/{id}")),
    );

    for (key, value) in tags {
        let keep = TAG_KEYS.contains(&key.as_str())
            || key == "ref"
            || key == "source"
            || key == "source:height"
            || key == "description"
            || key == "amenity"
            || key == "telecom"
            || key == "communication"
            || TAG_PREFIXES.iter().any(|prefix| key.starts_with(prefix));
        if keep {
            map.insert(key.clone(), json!(value));
        }
    }

    Value::Object(map)
}

fn poland_clip() -> &'static PolandClip {
    static CLIP: OnceLock<PolandClip> = OnceLock::new();
    CLIP.get_or_init(|| {
        let collection: FeatureCollection =
            serde_json::from_str(include_str!("osm_parks_poland.geojson"))
                .expect("embedded Poland boundary GeoJSON is valid");
        let mut polygons = Vec::new();
        for feature in collection.features {
            match feature.geometry {
                Geometry::Polygon { coordinates } => {
                    polygons.push(rings_to_polygon(&coordinates));
                }
                Geometry::MultiPolygon { coordinates } => {
                    polygons.extend(coordinates.iter().map(|rings| rings_to_polygon(rings)));
                }
            }
        }
        assert!(!polygons.is_empty(), "Poland boundary has no polygons");
        PolandClip { polygons }
    })
}

fn rings_to_polygon(rings: &[Vec<Vec<f64>>]) -> Vec<Vec<(f64, f64)>> {
    rings
        .iter()
        .map(|ring| {
            ring.iter()
                .filter_map(|point| match point.as_slice() {
                    [lon, lat, ..] => Some((*lon, *lat)),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

impl PolandClip {
    fn contains(&self, lon: f64, lat: f64) -> bool {
        self.polygons.iter().any(|rings| {
            let Some(outer) = rings.first() else {
                return false;
            };
            point_in_ring(lon, lat, outer)
                && !rings[1..].iter().any(|hole| point_in_ring(lon, lat, hole))
        })
    }
}

/// Ray-casting point-in-polygon. Coordinates are `(x, y)` = `(lon, lat)`.
fn point_in_ring(x: f64, y: f64, ring: &[(f64, f64)]) -> bool {
    if ring.len() < 3 {
        return false;
    }

    let mut inside = false;
    let mut previous = ring.len() - 1;
    for current in 0..ring.len() {
        let (current_x, current_y) = ring[current];
        let (previous_x, previous_y) = ring[previous];

        if (current_y > y) != (previous_y > y)
            && x < (previous_x - current_x) * (y - current_y) / (previous_y - current_y) + current_x
        {
            inside = !inside;
        }
        previous = current;
    }

    inside
}
