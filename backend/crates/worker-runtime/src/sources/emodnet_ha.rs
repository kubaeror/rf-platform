//! EMODnet Human Activities selected vector layers (Phase C12a).
//!
//! Four small Polish layers are ingested from the key-free
//! `ows.emodnet-humanactivities.eu` WFS:
//!
//! | dataset | feature type | filter | geometry |
//! |---|---|---|---|
//! | `windfarms` | `WIND_FARM_POINT` | `country='Poland'` | Point |
//! | `windfarmspoly` | `WIND_FARM_AREA` | `country='Poland'` | Polygon |
//! | `pipelines` | `PIPELINE` | `country='Poland'` | LineString |
//! | `portlocations` | `PORT_POINT` | `country='PL'` | Point |
//!
//! The layers are complementary: wind-farm points include planned and
//! construction projects, the polygons cover seven areas, pipelines are short
//! harbour connections, and the ports are six GISCO points. They are stored in
//! `external_maritime_features` with `source = 'EMODNET_HA'`; they are never
//! merged into SIPAM rows.
//!
//! Only factual attributes are stored: `name`, `status`, `power_mw`,
//! `n_turbines`, `area_sqkm`, `length_m`, `year`, `dist_coast`, and
//! `operator`. The WFS also carries `notes` and originator/place free text;
//! those keys are deliberately dropped.
//!
//! Every layer is fetched completely, validated against the EMODnet Baltic
//! envelope, upserted in its own transaction, and pruned only when it met its
//! fixed minimum and the new row count is at least half of the current rows. A
//! failed layer leaves its rows and prune untouched while healthy layers still
//! sync; the run then fails so source freshness records the partial failure.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;
use crate::sources::wfs;

pub const SOURCE: &str = "EMODNET_HA";
pub const DEFAULT_ENDPOINT: &str = "https://ows.emodnet-humanactivities.eu/wfs";
pub const REQUIRED_HOST: &str = "ows.emodnet-humanactivities.eu";
pub const USER_AGENT_VALUE: &str = "rf-platform-emodnet-ha/0.1";
pub const LICENSE: &str = "CC BY 4.0";
pub const ATTRIBUTION: &str = "This data was downloaded from the EMODnet Portal \
                               (https://emodnet.ec.europa.eu/en/). Data originator \
                               per layer. CC BY 4.0.";
pub const CONFIDENCE: &str = "MEDIUM";

/// WFS page size for every Human Activities layer. The layers are tiny (26/7/
/// 17/6 Polish features), so a single page is expected and pagination is only
/// a safety net.
pub const PAGE_SIZE: usize = 100;

/// Inclusive EMODnet Baltic envelope: `(min_lon, min_lat, max_lon, max_lat)`.
pub const ENVELOPE: (f64, f64, f64, f64) = (10.0, 53.0, 25.0, 56.5);

/// Factual scalar properties allowed in `attributes`. Everything else in the
/// WFS payload (notably `notes`, `source`, `from_loc`, `to_loc`, and shape
/// bookkeeping fields) is dropped.
const FACTUAL_KEYS: [&str; 9] = [
    "name",
    "status",
    "power_mw",
    "n_turbines",
    "area_sqkm",
    "length_m",
    "year",
    "dist_coast",
    "operator",
];

const BATCH_SIZE: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryKind {
    Point,
    Polygon,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerSpec {
    pub dataset: &'static str,
    pub type_name: &'static str,
    pub feature_type: &'static str,
    pub cql_filter: &'static str,
    pub min_features: usize,
    pub geometry: GeometryKind,
}

pub const LAYERS: [LayerSpec; 4] = [
    LayerSpec {
        dataset: "windfarms",
        type_name: "emodnet:windfarms",
        feature_type: "WIND_FARM_POINT",
        cql_filter: "country='Poland'",
        min_features: 10,
        geometry: GeometryKind::Point,
    },
    LayerSpec {
        dataset: "windfarmspoly",
        type_name: "emodnet:windfarmspoly",
        feature_type: "WIND_FARM_AREA",
        cql_filter: "country='Poland'",
        min_features: 3,
        geometry: GeometryKind::Polygon,
    },
    LayerSpec {
        dataset: "pipelines",
        type_name: "emodnet:pipelines",
        feature_type: "PIPELINE",
        cql_filter: "country='Poland'",
        min_features: 5,
        geometry: GeometryKind::Line,
    },
    LayerSpec {
        dataset: "portlocations",
        type_name: "emodnet:portlocations",
        feature_type: "PORT_POINT",
        cql_filter: "country='PL'",
        min_features: 3,
        geometry: GeometryKind::Point,
    },
];

/// One normalized Human Activities row, ready for
/// `external_maritime_features`.
#[derive(Debug, Clone, PartialEq)]
pub struct HaFeature {
    pub dataset: &'static str,
    pub feature_type: &'static str,
    pub external_id: String,
    pub name: Option<String>,
    pub status: Option<String>,
    pub country: Option<String>,
    pub geometry: Value,
    /// Factual scalar properties only; never `notes` or originator free text.
    pub attributes: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedFeature {
    pub index: usize,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLayer {
    pub features: Vec<HaFeature>,
    pub skipped: Vec<SkippedFeature>,
}

/// Parses and validates every feature in one WFS page (or the complete
/// paginated layer). Invalid rows are skipped with a reason; the caller logs
/// them and decides whether the layer met its minimum.
pub fn parse_features(layer: LayerSpec, features: &[wfs::Feature]) -> ParsedLayer {
    let mut parsed = Vec::with_capacity(features.len());
    let mut skipped = Vec::new();
    for (index, feature) in features.iter().enumerate() {
        match normalize_feature(layer, feature) {
            Ok(feature) => parsed.push(feature),
            Err(reason) => skipped.push(SkippedFeature { index, reason }),
        }
    }
    ParsedLayer {
        features: parsed,
        skipped,
    }
}

fn normalize_feature(layer: LayerSpec, feature: &wfs::Feature) -> Result<HaFeature, String> {
    let country = text(&feature.properties, "country")
        .or_else(|| text(&feature.properties, "country_co"))
        .unwrap_or_else(|| "unknown".to_string());
    if !is_polish(&feature.properties) {
        return Err(format!(
            "country {country:?} is not Poland/PL for the EMODnet Human Activities layer"
        ));
    }

    let geometry = feature
        .geometry
        .as_ref()
        .ok_or_else(|| "geometry is null".to_string())?;
    validate_geometry(layer.geometry, geometry)?;

    let name = if layer.dataset == "portlocations" {
        text(&feature.properties, "portname").or_else(|| text(&feature.properties, "port"))
    } else {
        text(&feature.properties, "name")
    };
    let status = text(&feature.properties, "status");
    let external_id = pick_external_id(layer, feature, name.as_deref(), geometry);

    Ok(HaFeature {
        dataset: layer.dataset,
        feature_type: layer.feature_type,
        external_id,
        name,
        status,
        country: Some("PL".to_string()),
        geometry: geometry.clone(),
        attributes: factual_attributes(&feature.properties),
    })
}

fn is_polish(properties: &Map<String, Value>) -> bool {
    text(properties, "country").is_some_and(|country| {
        country.eq_ignore_ascii_case("Poland") || country.eq_ignore_ascii_case("PL")
    }) || text(properties, "country_co").is_some_and(|code| code.eq_ignore_ascii_case("PL"))
}

fn pick_external_id(
    layer: LayerSpec,
    feature: &wfs::Feature,
    name: Option<&str>,
    geometry: &Value,
) -> String {
    if layer.dataset == "portlocations"
        && let Some(port_id) = text(&feature.properties, "port_id")
    {
        return port_id;
    }
    if let Some(id) = feature
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        return format!("{}:{}", layer.dataset, id);
    }
    // A GeoServer feature id can disappear when the store is regenerated.
    // Retain the §5.2 fallback shape: name plus a stable geometry anchor.
    // Pipelines add the length because their sampled names are null and many
    // short harbour lines share a location.
    let name = name.unwrap_or("unnamed");
    if layer.geometry == GeometryKind::Line {
        return format!(
            "{}:{}:{}:{}",
            layer.dataset,
            name,
            length_m_text(&feature.properties),
            geometry_hash(geometry)
        );
    }
    let (lon, lat) = rounded_centroid(geometry).unwrap_or((0.0, 0.0));
    format!("{}:{name}:{lon:.5},{lat:.5}", layer.dataset)
}

fn length_m_text(properties: &Map<String, Value>) -> String {
    match properties.get("length_m") {
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::String(value)) if !value.trim().is_empty() => value.trim().to_string(),
        _ => "unknown".to_string(),
    }
}

/// A stable, rounded arithmetic mean of every position. This is only an ID
/// anchor for features whose GeoServer id vanished, not a geometric centroid
/// used for display.
fn rounded_centroid(geometry: &Value) -> Option<(f64, f64)> {
    let mut positions = Vec::new();
    collect_positions(geometry.get("coordinates")?, &mut positions);
    if positions.is_empty() {
        return None;
    }
    let count = positions.len() as f64;
    let lon = positions.iter().map(|(lon, _)| lon).sum::<f64>() / count;
    let lat = positions.iter().map(|(_, lat)| lat).sum::<f64>() / count;
    Some((
        (lon * 100_000.0).round() / 100_000.0,
        (lat * 100_000.0).round() / 100_000.0,
    ))
}

fn collect_positions(value: &Value, positions: &mut Vec<(f64, f64)>) {
    let Some(array) = value.as_array() else {
        return;
    };
    if array.len() >= 2
        && array[0].is_number()
        && array[1].is_number()
        && let (Some(lon), Some(lat)) = (array[0].as_f64(), array[1].as_f64())
    {
        positions.push((lon, lat));
        return;
    }
    for child in array {
        collect_positions(child, positions);
    }
}

fn text(properties: &Map<String, Value>, key: &str) -> Option<String> {
    properties
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn factual_attributes(properties: &Map<String, Value>) -> Value {
    let mut attributes = Map::new();
    for key in FACTUAL_KEYS {
        let Some(value) = properties.get(key) else {
            continue;
        };
        match value {
            Value::String(raw) => {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    attributes.insert(key.to_string(), Value::String(trimmed.to_string()));
                }
            }
            Value::Number(_) | Value::Bool(_) => {
                attributes.insert(key.to_string(), value.clone());
            }
            _ => {}
        }
    }
    Value::Object(attributes)
}

fn geometry_hash(geometry: &Value) -> String {
    let encoded = serde_json::to_vec(geometry).unwrap_or_default();
    hex::encode(Sha256::digest(&encoded))
}

fn validate_geometry(kind: GeometryKind, geometry: &Value) -> Result<(), String> {
    let object = geometry
        .as_object()
        .ok_or_else(|| "geometry is not an object".to_string())?;
    let geometry_type = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "geometry.type is missing".to_string())?;
    let coordinates = object
        .get("coordinates")
        .ok_or_else(|| "geometry.coordinates is missing".to_string())?;

    match kind {
        GeometryKind::Point => match geometry_type {
            "Point" => position(coordinates),
            other => Err(format!(
                "geometry type {other} is not a Point for the EMODnet Human Activities layer"
            )),
        },
        GeometryKind::Polygon => match geometry_type {
            "Polygon" => polygon(coordinates),
            "MultiPolygon" => multipolygon(coordinates),
            other => Err(format!(
                "geometry type {other} is not a Polygon/MultiPolygon for the EMODnet \
                 Human Activities layer"
            )),
        },
        GeometryKind::Line => match geometry_type {
            "LineString" => positions(coordinates, 2),
            "MultiLineString" => lines(coordinates),
            other => Err(format!(
                "geometry type {other} is not a LineString/MultiLineString for the \
                 EMODnet Human Activities layer"
            )),
        },
    }
}

fn position(value: &Value) -> Result<(), String> {
    let array = value
        .as_array()
        .ok_or_else(|| "geometry position is not an array".to_string())?;
    if array.len() < 2 {
        return Err("geometry position needs longitude and latitude".to_string());
    }
    let lon = array[0]
        .as_f64()
        .ok_or_else(|| "geometry longitude is not a number".to_string())?;
    let lat = array[1]
        .as_f64()
        .ok_or_else(|| "geometry latitude is not a number".to_string())?;
    if !lon.is_finite() || !lat.is_finite() {
        return Err("geometry coordinate is not finite".to_string());
    }
    if !(ENVELOPE.0..=ENVELOPE.2).contains(&lon) || !(ENVELOPE.1..=ENVELOPE.3).contains(&lat) {
        return Err(format!(
            "coordinate ({lon}, {lat}) outside the EMODnet Baltic envelope"
        ));
    }
    Ok(())
}

fn positions(value: &Value, minimum: usize) -> Result<(), String> {
    let array = value
        .as_array()
        .ok_or_else(|| "geometry coordinates are not an array".to_string())?;
    if array.len() < minimum {
        return Err(format!(
            "geometry needs at least {minimum} positions, found {}",
            array.len()
        ));
    }
    for item in array {
        position(item)?;
    }
    Ok(())
}

fn lines(value: &Value) -> Result<(), String> {
    let array = value
        .as_array()
        .ok_or_else(|| "geometry coordinates are not an array".to_string())?;
    if array.is_empty() {
        return Err("geometry has no lines".to_string());
    }
    for line in array {
        positions(line, 2)?;
    }
    Ok(())
}

fn polygon(value: &Value) -> Result<(), String> {
    let rings = value
        .as_array()
        .ok_or_else(|| "geometry polygon is not an array".to_string())?;
    if rings.is_empty() {
        return Err("geometry polygon has no rings".to_string());
    }
    for ring in rings {
        positions(ring, 4)?;
    }
    Ok(())
}

fn multipolygon(value: &Value) -> Result<(), String> {
    let polygons = value
        .as_array()
        .ok_or_else(|| "geometry multipolygon is not an array".to_string())?;
    if polygons.is_empty() {
        return Err("geometry multipolygon has no polygons".to_string());
    }
    for polygon_value in polygons {
        polygon(polygon_value)?;
    }
    Ok(())
}

/// Builds a layer page URL with `count=100`, `srsName=EPSG:4326`, and the
/// layer's country CQL filter. Pagination (`startIndex`) is handled by
/// [`wfs::fetch_features`].
pub fn layer_url(endpoint: &str, layer: LayerSpec) -> Result<String> {
    let mut url = reqwest::Url::parse(&wfs::layer_url(endpoint, layer.type_name, 0)?)
        .context("invalid EMODnet Human Activities layer URL")?;
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    {
        let mut query = url.query_pairs_mut();
        query.clear();
        for (key, value) in pairs {
            if key == "count" {
                query.append_pair("count", &PAGE_SIZE.to_string());
            } else if key != "CQL_FILTER" {
                query.append_pair(&key, &value);
            }
        }
        query.append_pair("CQL_FILTER", layer.cql_filter);
    }
    Ok(url.into())
}

/// Rejects any non-HTTPS production host other than the canonical EMODnet
/// Human Activities WFS. Loopback endpoints are allowed for the offline mock
/// server.
pub fn validate_endpoint(endpoint: &str) -> Result<()> {
    let url = reqwest::Url::parse(endpoint)
        .with_context(|| format!("invalid EMODnet Human Activities endpoint {endpoint:?}"))?;
    if is_loopback(&url) {
        return Ok(());
    }
    if url.scheme() != "https" {
        bail!(
            "EMODnet Human Activities endpoint must use https://{REQUIRED_HOST} \
             (got {endpoint:?})"
        );
    }
    if url.host_str() != Some(REQUIRED_HOST) {
        bail!("EMODnet Human Activities endpoint must use {REQUIRED_HOST}, not {endpoint:?}");
    }
    Ok(())
}

fn is_loopback(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.parse::<std::net::IpAddr>()
        .map(|address| address.is_loopback())
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Run
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct GeometrySkip {
    index: usize,
    external_id: String,
    reason: String,
}

/// PostGIS is the authority on what survives `ST_MakeValid`. Normalize every
/// parsed feature into the layer's target geometry family and return the rows
/// that became null, empty, or a different shape. Those rows are logged and
/// skipped instead of being stored as empty geometry.
async fn filter_degenerate_geometry(
    pool: &PgPool,
    features: Vec<HaFeature>,
    kind: GeometryKind,
) -> Result<(Vec<HaFeature>, Vec<GeometrySkip>)> {
    if features.is_empty() {
        return Ok((features, Vec::new()));
    }
    let (extract, allowed, expected) = match kind {
        GeometryKind::Point => (1_i32, vec!["POINT".to_string()], "Point"),
        GeometryKind::Polygon => (
            3_i32,
            vec!["POLYGON".to_string(), "MULTIPOLYGON".to_string()],
            "Polygon/MultiPolygon",
        ),
        GeometryKind::Line => (
            2_i32,
            vec!["LINESTRING".to_string(), "MULTILINESTRING".to_string()],
            "LineString/MultiLineString",
        ),
    };
    let indices: Vec<i64> = (0..features.len() as i64).collect();
    let geojson: Vec<String> = features
        .iter()
        .map(|feature| serde_json::to_string(&feature.geometry))
        .collect::<std::result::Result<_, _>>()?;
    let bad: Vec<(i64, String, bool)> = sqlx::query_as(
        "SELECT v.idx,
                coalesce(GeometryType(v.geom), 'unknown') AS kind,
                v.geom IS NULL OR ST_IsEmpty(v.geom) AS empty
         FROM (
             SELECT u.idx,
                    ST_CollectionExtract(
                        ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON(u.geojson), 4326)),
                        $3
                    ) AS geom
             FROM unnest($1::bigint[], $2::text[]) AS u(idx, geojson)
         ) v
         WHERE v.geom IS NULL
            OR ST_IsEmpty(v.geom)
            OR NOT (GeometryType(v.geom) = ANY($4::text[]))",
    )
    .bind(&indices)
    .bind(&geojson)
    .bind(extract)
    .bind(&allowed)
    .fetch_all(pool)
    .await?;

    let bad: BTreeMap<usize, String> = bad
        .into_iter()
        .map(|(index, geometry_type, empty)| {
            let reason = if empty {
                format!("geometry became empty after ST_MakeValid; expected {expected}")
            } else {
                format!("geometry became {geometry_type} after ST_MakeValid; expected {expected}")
            };
            (index as usize, reason)
        })
        .collect();

    let mut usable = Vec::with_capacity(features.len().saturating_sub(bad.len()));
    let mut skipped = Vec::with_capacity(bad.len());
    for (index, feature) in features.into_iter().enumerate() {
        match bad.get(&index) {
            Some(reason) => skipped.push(GeometrySkip {
                index,
                external_id: feature.external_id,
                reason: reason.clone(),
            }),
            None => usable.push(feature),
        }
    }
    Ok((usable, skipped))
}

struct LayerOutcome {
    seen: i64,
    changed: i64,
    pruned: i64,
    unchanged: bool,
}

pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    run_inner(pool, policy)
        .await
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

async fn run_inner(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source EMODNET_HA is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source EMODNET_HA is not approved (licence status {})",
            policy.license_status
        );
    }

    let endpoint = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);
    validate_endpoint(endpoint)?;

    let now = Utc::now();
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let requests_started = AtomicUsize::new(0);

    let client = wfs::client(USER_AGENT_VALUE)?;
    let license = policy.license.as_deref().unwrap_or(LICENSE);
    let attribution = policy.attribution.as_deref().unwrap_or(ATTRIBUTION);

    let mut seen = 0_i64;
    let mut changed = 0_i64;
    let mut failures: Vec<String> = Vec::new();

    for layer in LAYERS {
        match sync_layer(
            pool,
            &client,
            endpoint,
            layer,
            now,
            license,
            attribution,
            &requests_started,
        )
        .await
        {
            Ok(outcome) => {
                seen += outcome.seen;
                changed += outcome.changed;
                tracing::info!(
                    dataset = layer.dataset,
                    seen = outcome.seen,
                    changed = outcome.changed,
                    pruned = outcome.pruned,
                    unchanged = outcome.unchanged,
                    "EMODNET_HA layer synced"
                );
            }
            Err(error) => {
                if let Some(budget) = http_cache::is_budget_exhausted(&error)
                    && budget.first_request
                {
                    tracing::info!(
                        next_allowed_at = ?budget.next_allowed_at,
                        "EMODNET_HA budget exhausted; skipping run"
                    );
                    return Ok(Some(RunStats {
                        skipped: true,
                        ..RunStats::default()
                    }));
                }
                tracing::error!(
                    dataset = layer.dataset,
                    %error,
                    "EMODNET_HA layer failed; keeping its previous rows and prune"
                );
                let budget_exhausted = http_cache::is_budget_exhausted(&error).is_some();
                failures.push(format!("{}: {error:#}", layer.dataset));
                if budget_exhausted {
                    break;
                }
            }
        }
    }

    if !failures.is_empty() {
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        bail!(
            "EMODNET_HA partial sync: {} layer(s) failed: {}",
            failures.len(),
            failures.join("; ")
        );
    }

    tracing::info!(seen, changed, "EMODNET_HA snapshot upserted");
    Ok(Some(RunStats {
        seen,
        changed,
        skipped: false,
    }))
}

#[allow(clippy::too_many_arguments)]
async fn sync_layer(
    pool: &PgPool,
    client: &reqwest::Client,
    endpoint: &str,
    layer: LayerSpec,
    run_start: DateTime<Utc>,
    license: &str,
    attribution: &str,
    requests_started: &AtomicUsize,
) -> Result<LayerOutcome> {
    let url = layer_url(endpoint, layer)?;
    let key_prefix = format!("emodnet_ha:{}:pl", layer.dataset);
    let cache = wfs::WfsCache {
        pool,
        source_key: SOURCE,
        key_prefix: &key_prefix,
        now: run_start,
        requests_started,
    };
    let collection = wfs::fetch_features(client, &url, USER_AGENT_VALUE, Some(&cache))
        .await
        .with_context(|| format!("EMODNET_HA layer {} fetch failed", layer.dataset))?;
    if collection.unchanged {
        return Ok(LayerOutcome {
            seen: collection.features.len() as i64,
            changed: 0,
            pruned: 0,
            unchanged: true,
        });
    }

    let processed = async {
        let parsed = parse_features(layer, &collection.features);
        for skip in &parsed.skipped {
            tracing::warn!(
                dataset = layer.dataset,
                index = skip.index,
                reason = %skip.reason,
                "EMODNET_HA feature skipped"
            );
        }
        let parsed_skipped = parsed.skipped.len();
        let (features, geometry_skips) =
            filter_degenerate_geometry(pool, parsed.features, layer.geometry).await?;
        for skip in &geometry_skips {
            tracing::warn!(
                dataset = layer.dataset,
                index = skip.index,
                external_id = %skip.external_id,
                reason = %skip.reason,
                "EMODNET_HA feature skipped after geometry normalization"
            );
        }
        if features.len() < layer.min_features {
            bail!(
                "EMODNET_HA layer {} returned {} usable feature(s); at least {} are \
                 required ({} skipped, {} degenerate geometry)",
                layer.dataset,
                features.len(),
                layer.min_features,
                parsed_skipped,
                geometry_skips.len()
            );
        }

        upsert_layer(
            pool,
            layer,
            &features,
            run_start,
            license,
            attribution,
            &url,
        )
        .await
    }
    .await;
    let (changed, pruned) = match processed {
        Ok(result) => result,
        Err(error) => {
            for key in &collection.request_keys {
                http_cache::log_record_error(
                    pool,
                    SOURCE,
                    key,
                    run_start,
                    http_cache::ErrorStatus::Error,
                    &http_cache::without_url_message(&error),
                    Some(run_start + chrono::Duration::seconds(300)),
                )
                .await;
            }
            return Err(error);
        }
    };

    Ok(LayerOutcome {
        seen: collection.features.len() as i64,
        changed,
        pruned,
        unchanged: false,
    })
}

async fn upsert_layer(
    pool: &PgPool,
    layer: LayerSpec,
    features: &[HaFeature],
    run_start: DateTime<Utc>,
    license: &str,
    attribution: &str,
    source_url: &str,
) -> Result<(i64, i64)> {
    let mut by_id: BTreeMap<&str, &HaFeature> = BTreeMap::new();
    let mut duplicate_ids: Vec<&str> = Vec::new();
    for feature in features {
        if by_id.insert(&feature.external_id, feature).is_some() {
            duplicate_ids.push(&feature.external_id);
        }
    }
    if !duplicate_ids.is_empty() {
        duplicate_ids.sort_unstable();
        duplicate_ids.dedup();
        bail!(
            "EMODNET_HA layer {} produced {} duplicate external ID(s): {}; \
             refusing to collapse rows",
            layer.dataset,
            duplicate_ids.len(),
            duplicate_ids.join(", ")
        );
    }
    let unique: Vec<&HaFeature> = by_id.into_values().collect();
    let mut rows = Vec::with_capacity(unique.len());
    for feature in &unique {
        rows.push((*feature, serde_json::to_string(&feature.geometry)?));
    }

    let mut tx = pool.begin().await?;
    let current: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_maritime_features
         WHERE source = $1 AND dataset = $2",
    )
    .bind(SOURCE)
    .bind(layer.dataset)
    .fetch_one(&mut *tx)
    .await?;

    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_maritime_features
                 (source, dataset, external_id, feature_type, name, status,
                  country, geom, attributes, license, attribution, source_url,
                  confidence, fetched_at)
             ",
        );
        query.push_values(chunk, |mut row, (feature, geometry)| {
            row.push_bind(SOURCE)
                .push_bind(feature.dataset)
                .push_bind(&feature.external_id)
                .push_bind(feature.feature_type)
                .push_bind(feature.name.as_deref())
                .push_bind(feature.status.as_deref())
                .push_bind(feature.country.as_deref());
            match layer.geometry {
                GeometryKind::Point => {
                    row.push(
                        "ST_Force2D(ST_CollectionExtract(ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON(",
                    )
                    .push_bind_unseparated(geometry.as_str())
                    .push_unseparated("), 4326)), 1))");
                }
                GeometryKind::Polygon => {
                    row.push(
                        "ST_Multi(ST_Force2D(ST_CollectionExtract(ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON(",
                    )
                    .push_bind_unseparated(geometry.as_str())
                    .push_unseparated("), 4326)), 3)))");
                }
                GeometryKind::Line => {
                    row.push(
                        "ST_Multi(ST_Force2D(ST_CollectionExtract(ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON(",
                    )
                    .push_bind_unseparated(geometry.as_str())
                    .push_unseparated("), 4326)), 2)))");
                }
            }
            row.push_bind(&feature.attributes)
                .push_bind(license)
                .push_bind(attribution)
                .push_bind(source_url)
                .push_bind(CONFIDENCE)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, dataset, external_id) DO UPDATE SET
                 feature_type = EXCLUDED.feature_type,
                 name = EXCLUDED.name,
                 status = EXCLUDED.status,
                 country = EXCLUDED.country,
                 geom = EXCLUDED.geom,
                 attributes = EXCLUDED.attributes,
                 license = EXCLUDED.license,
                 attribution = EXCLUDED.attribution,
                 source_url = EXCLUDED.source_url,
                 confidence = EXCLUDED.confidence,
                 fetched_at = EXCLUDED.fetched_at,
                 retired_at = NULL",
        );
        query.build().execute(&mut *tx).await?;
    }

    let new_count = unique.len() as i64;
    let mut pruned = 0_i64;
    if current > 0 {
        if new_count >= layer.min_features as i64 && new_count * 2 >= current {
            pruned = sqlx::query(
                "DELETE FROM external_maritime_features
                 WHERE source = $1 AND dataset = $2 AND fetched_at < $3",
            )
            .bind(SOURCE)
            .bind(layer.dataset)
            .bind(run_start)
            .execute(&mut *tx)
            .await?
            .rows_affected() as i64;
        } else {
            tracing::warn!(
                dataset = layer.dataset,
                new = new_count,
                current,
                "EMODNET_HA prune skipped: new row count is below the layer \
                 minimum or half of the current rows"
            );
        }
    }

    tx.commit().await?;
    Ok((new_count, pruned))
}
