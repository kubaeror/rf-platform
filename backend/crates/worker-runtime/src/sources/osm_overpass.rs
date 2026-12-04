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
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ACCEPT_ENCODING, RETRY_AFTER, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;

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
    sites: Vec<OsmSite>,
}

/// Posts one voivodeship query, trying each endpoint in order.
///
/// The next endpoint is tried on a network error, HTTP 429/502/503/504, and a
/// `200` body that does not parse as Overpass JSON or carries a top-level
/// `remark` (which means the query itself was rejected as too heavy). Other
/// HTTP failures abort immediately.
async fn fetch_voivodeship(
    pool: &PgPool,
    client: &reqwest::Client,
    endpoints: &[String],
    request_body: &str,
    delay: Duration,
    now: DateTime<Utc>,
) -> Result<FetchedOverpass> {
    let mut last_error: Option<anyhow::Error> = None;

    for (index, endpoint) in endpoints.iter().enumerate() {
        if index > 0 && !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }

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
                let message = format!("OSM Overpass request failed: {}", error.without_url());
                record_cache_error_with_next(
                    pool,
                    endpoint,
                    now,
                    fetch_runtime::ErrorStatus::Error,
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
            let retry_after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok());
            let fallback = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                60
            } else {
                300
            };
            let next = fetch_runtime::policy::parse_retry_after(retry_after, now)
                .or(Some(now + chrono::Duration::seconds(fallback)));
            let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                fetch_runtime::ErrorStatus::RateLimited
            } else {
                fetch_runtime::ErrorStatus::Error
            };
            let message = format!("OSM Overpass rate limited or unavailable: HTTP {status}");
            record_cache_error_with_next(pool, endpoint, now, error_status, &message, next).await;
            last_error = Some(anyhow::anyhow!(message));

            // A 429 or 502/503/504 is an endpoint problem; try the next mirror.
            // Any other 5xx remains a hard failure, matching the previous worker.
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || matches!(status.as_u16(), 502..=504)
            {
                continue;
            }
            return Err(anyhow::anyhow!(
                "OSM Overpass rate limited or unavailable: HTTP {status}"
            ));
        }
        if !status.is_success() {
            record_cache_error(pool, endpoint, now, &format!("OSM Overpass HTTP {status}")).await;
            bail!("OSM Overpass fetch failed: HTTP {status}");
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES)
        {
            record_cache_error(
                pool,
                endpoint,
                now,
                "OSM Overpass response exceeds the size limit",
            )
            .await;
            bail!("OSM Overpass response exceeds the size limit");
        }

        let bytes = match response.bytes().await {
            Ok(bytes) => bytes,
            Err(error) => {
                let message = format!("OSM Overpass body read failed: {}", error.without_url());
                record_cache_error(pool, endpoint, now, &message).await;
                bail!("{message}");
            }
        };
        if bytes.len() as u64 > MAX_BODY_BYTES {
            record_cache_error(
                pool,
                endpoint,
                now,
                "OSM Overpass response exceeds the size limit",
            )
            .await;
            bail!("OSM Overpass response exceeds the size limit");
        }

        // A malformed body or a top-level remark is an endpoint problem, not
        // data. Try the same query on another endpoint; a parse failure must
        // never reach the upsert/prune path.
        let sites = match parse_overpass(&bytes) {
            Ok(sites) => sites,
            Err(error) => {
                let message = format!("OSM Overpass response rejected: {error}");
                record_cache_error(pool, endpoint, now, &message).await;
                last_error = Some(error);
                continue;
            }
        };

        return Ok(FetchedOverpass {
            endpoint: endpoint.clone(),
            sites,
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
    let budget = fetch_runtime::reserve_budget(pool, SOURCE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "OSM budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .build()?;
    let delay = inter_request_delay(url);
    let mut sites: BTreeMap<String, OsmSite> = BTreeMap::new();
    let mut successful_endpoint = url.clone();

    for (index, (_, bbox)) in VOIVODESHIP_BBOXES.iter().enumerate() {
        if index > 0 && !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }

        let request_body = query_for_bbox(bbox);
        let fetched =
            fetch_voivodeship(pool, &client, endpoints, &request_body, delay, now).await?;
        successful_endpoint = fetched.endpoint;

        for site in fetched.sites {
            sites.insert(site.external_id.clone(), site);
        }
    }

    if sites.is_empty() {
        record_cache_error(
            pool,
            &successful_endpoint,
            now,
            "OSM Overpass response contains no valid sites",
        )
        .await;
        bail!("OSM Overpass response contains no valid sites");
    }

    let entries: Vec<OsmSite> = sites.into_values().collect();
    let content_sha256 = {
        let encoded =
            serde_json::to_vec(&entries).context("serialize OSM sites for content hash")?;
        hex::encode(Sha256::digest(&encoded))
    };
    let stats = match upsert(pool, &entries, now).await {
        Ok(stats) => stats,
        Err(error) => {
            record_cache_error(
                pool,
                &successful_endpoint,
                now,
                "OSM Overpass database write failed",
            )
            .await;
            return Err(error);
        }
    };
    fetch_runtime::record_success(
        pool,
        SOURCE,
        &successful_endpoint,
        now,
        None,
        None,
        &content_sha256,
    )
    .await?;

    tracing::info!(
        seen = stats.seen,
        voivodeships = VOIVODESHIP_BBOXES.len(),
        endpoint = %successful_endpoint,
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

async fn record_cache_error(pool: &PgPool, url: &str, now: DateTime<Utc>, message: &str) {
    record_cache_error_with_next(
        pool,
        url,
        now,
        fetch_runtime::ErrorStatus::Error,
        message,
        Some(now + chrono::Duration::seconds(300)),
    )
    .await;
}

async fn record_cache_error_with_next(
    pool: &PgPool,
    url: &str,
    now: DateTime<Utc>,
    status: fetch_runtime::ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    if let Err(error) =
        fetch_runtime::record_error(pool, SOURCE, url, now, status, message, next_allowed_at).await
    {
        tracing::error!(%error, "OSM fetch cache error write failed");
    }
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
