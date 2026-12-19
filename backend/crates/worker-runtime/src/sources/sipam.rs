//! SIPAM maritime spatial data (Phase C12a).
//!
//! SIPAM publishes the official Polish maritime zones, ports, restrictions,
//! traffic routes, wrecks, cables/pipelines, construction safety zones, and
//! offshore wind farms through a key-free WFS 2.0 service. The canonical host
//! is `ogc.sipam.gov.pl`; the older `sipam.gov.pl/geoserver/...` alias returns
//! an HTTP 200 HTML homepage and must never be parsed as an empty layer.
//!
//! The vector datasets are CC BY 3.0 PL. The WFS also carries CC BY-NC-SA
//! `description`, `comments`, `notes`, and `additional_description` free text;
//! this adapter never stores or republishes those fields. `attributes` holds
//! factual identifiers, codes, dates, status, dimensions, and area only.
//!
//! Every layer is fetched completely (all pages), validated against the
//! Poland/Baltic envelope, upserted in its own transaction, and pruned only
//! when the layer was complete and the new row count is at least half of the
//! current row count. A failed layer leaves its rows and prune untouched while
//! healthy layers still sync; the run then fails so source freshness records
//! the partial failure.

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

pub const SOURCE: &str = "SIPAM";
pub const DEFAULT_ENDPOINT: &str = "https://ogc.sipam.gov.pl/geoserver/SIPAM/ows";
pub const REQUIRED_HOST: &str = "ogc.sipam.gov.pl";
pub const USER_AGENT_VALUE: &str = "rf-platform-sipam/0.1";
pub const LICENSE: &str = "CC BY 3.0 PL";
pub const ATTRIBUTION: &str =
    "Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)";
pub const CONFIDENCE: &str = "HIGH";

/// Inclusive Poland/Baltic envelope: `(min_lon, min_lat, max_lon, max_lat)`.
pub const ENVELOPE: (f64, f64, f64, f64) = (13.0, 48.5, 25.0, 56.5);

/// Stable domain-ID fallbacks in their fixed preference order. `sys_uuid` is
/// always tried first. `baseline_id` and `coastline_id` are listed before
/// `document_id` because those two layers have no `sys_uuid` and a document
/// can cover more than one geometry.
pub const DOMAIN_ID_KEYS: [&str; 9] = [
    "eez_id",
    "port_id",
    "wreck_id",
    "restricted_zone_id",
    "traffic_route_id",
    "owf_id",
    "baseline_id",
    "coastline_id",
    "document_id",
];

const BATCH_SIZE: usize = 500;
const NC_SA_KEYS: [&str; 4] = ["description", "comments", "notes", "additional_description"];
const COLUMN_KEYS: [&str; 5] = [
    "full_name",
    "short_name",
    "name",
    "geometry",
    "geometry_name",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerSpec {
    pub dataset: &'static str,
    pub feature_type: &'static str,
    /// Unique GeoServer sort expression used with `startIndex`. The first
    /// component is the human name and the second is the layer's stable ID.
    pub sort_by: &'static str,
}

/// The fourteen C12a SIPAM layers, their database feature types, and their
/// unique pagination sort expressions.
pub const LAYERS: [LayerSpec; 14] = [
    LayerSpec {
        dataset: "a_view_eez",
        feature_type: "EEZ",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_territorial_sea",
        feature_type: "TERRITORIAL_SEA",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_contiguous_zone",
        feature_type: "CONTIGUOUS_ZONE",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_baseline",
        feature_type: "BASELINE",
        sort_by: "full_name,baseline_id",
    },
    LayerSpec {
        dataset: "a_view_coastline",
        feature_type: "COASTLINE",
        sort_by: "full_name,coastline_id",
    },
    LayerSpec {
        dataset: "a_view_port",
        feature_type: "PORT",
        sort_by: "full_name,port_id",
    },
    LayerSpec {
        dataset: "a_view_roadstead",
        feature_type: "ROADSTEAD",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_marina",
        feature_type: "MARINA",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_restricted_zone",
        feature_type: "RESTRICTED_ZONE",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_traffic_route",
        feature_type: "TRAFFIC_ROUTE",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_wreck",
        feature_type: "WRECK",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_cable_pipeline_permit",
        feature_type: "CABLE_PIPELINE",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "a_view_construction_safety_zone",
        feature_type: "SAFETY_ZONE",
        sort_by: "full_name,sys_uuid",
    },
    LayerSpec {
        dataset: "Morskie_farmy_wiatrowe",
        feature_type: "WIND_FARM",
        sort_by: "full_name,sys_uuid",
    },
];

/// One normalized SIPAM row, ready for the `external_maritime_features`
/// upsert.
#[derive(Debug, Clone, PartialEq)]
pub struct SipamFeature {
    pub dataset: &'static str,
    pub feature_type: &'static str,
    pub external_id: String,
    pub name: Option<String>,
    pub name_short: Option<String>,
    pub status: Option<String>,
    pub country: Option<String>,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    pub geometry: Value,
    /// Factual scalar properties only; never the four CC BY-NC-SA keys.
    pub attributes: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedFeature {
    pub index: usize,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLayer {
    pub features: Vec<SipamFeature>,
    pub skipped: Vec<SkippedFeature>,
}

/// Parses and validates every feature in one WFS page (or the complete
/// paginated layer). Invalid rows are skipped with a reason; the caller logs
/// them and decides whether an all-invalid layer is a failure.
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

fn normalize_feature(layer: LayerSpec, feature: &wfs::Feature) -> Result<SipamFeature, String> {
    let geometry = feature
        .geometry
        .as_ref()
        .ok_or_else(|| "geometry is null".to_string())?;
    validate_geometry(geometry)?;
    let geometry_hash = geometry_hash(geometry);
    let external_id = pick_external_id(&feature.properties, layer, &geometry_hash);

    let name = text(&feature.properties, "full_name")
        .or_else(|| text(&feature.properties, "short_name"))
        .or_else(|| text(&feature.properties, "name"));
    let name_short = text(&feature.properties, "short_name");
    let status = text(&feature.properties, "legal_status")
        .or_else(|| text(&feature.properties, "status"))
        .or_else(|| text(&feature.properties, "status_group"));

    Ok(SipamFeature {
        dataset: layer.dataset,
        feature_type: layer.feature_type,
        external_id,
        name,
        name_short,
        status,
        country: Some("PL".to_string()),
        valid_from: timestamp(&feature.properties, "sys_version_start"),
        valid_to: timestamp(&feature.properties, "sys_version_end"),
        geometry: geometry.clone(),
        attributes: factual_attributes(&feature.properties),
    })
}

fn pick_external_id(
    properties: &Map<String, Value>,
    layer: LayerSpec,
    geometry_hash: &str,
) -> String {
    if let Some(uuid) = text(properties, "sys_uuid") {
        return uuid;
    }
    for key in DOMAIN_ID_KEYS {
        if let Some(value) = text(properties, key) {
            return value;
        }
    }
    // The GeoServer `feature.id` contains a store-generation suffix and is
    // deliberately never used as a durable identity.
    format!("{}:{geometry_hash}", layer.dataset)
}

fn text(properties: &Map<String, Value>, key: &str) -> Option<String> {
    properties
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn timestamp(properties: &Map<String, Value>, key: &str) -> Option<DateTime<Utc>> {
    text(properties, key)
        .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
        .map(|value| value.with_timezone(&Utc))
}

fn factual_attributes(properties: &Map<String, Value>) -> Value {
    let mut attributes = Map::new();
    for (key, value) in properties {
        if let Value::Number(number) = value
            && number.as_f64() == Some(-9999.0)
        {
            // SIPAM uses -9999 as its numeric null sentinel for unknown wreck
            // depth/dimensions. Never store it as a real measurement.
            continue;
        }
        if is_factual_key(key)
            && matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_))
        {
            attributes.insert(key.clone(), value.clone());
        }
    }
    Value::Object(attributes)
}

fn is_factual_key(key: &str) -> bool {
    if key.starts_with("sys_")
        || NC_SA_KEYS.contains(&key)
        || COLUMN_KEYS.contains(&key)
        || key == "location"
        || key == "additional_names"
    {
        return false;
    }
    matches!(
        key,
        "legal_status"
            | "status"
            | "status_group"
            | "closed"
            | "permanent"
            | "orientation"
            | "length"
            | "width"
            | "height"
            | "area"
            | "target_mw"
            | "operator"
            | "operator_code"
            | "turbine_count"
            | "number_of_turbines"
            | "n_turbines"
            | "n_rotorblades"
            | "rotor_diameter"
            | "area_calculated"
            | "area_official"
            | "target_year"
            | "date"
            | "foundation_technique"
            | "hammerblow_energy"
            | "version"
            | "diving_code"
            | "cultural_heritage"
    ) || key.ends_with("_id")
        || key.ends_with("_code")
        || key.ends_with("_type")
        || key.ends_with("_status")
        || key.ends_with("_category")
        || key.ends_with("_class")
        || key.ends_with("_date")
        || key.ends_with("_depth")
        || key.ends_with("_length")
        || key.ends_with("_width")
        || key.ends_with("_height")
        || key.ends_with("_area")
        || key.ends_with("_mw")
        || key.ends_with("_count")
        || key.ends_with("_m")
        || key.ends_with("_km")
        || key.ends_with("_ha")
}

fn geometry_hash(geometry: &Value) -> String {
    let encoded = serde_json::to_vec(geometry).unwrap_or_default();
    hex::encode(Sha256::digest(&encoded))
}

fn validate_geometry(geometry: &Value) -> Result<(), String> {
    let object = geometry
        .as_object()
        .ok_or_else(|| "geometry is not an object".to_string())?;
    let kind = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "geometry.type is missing".to_string())?;
    let coordinates = object
        .get("coordinates")
        .ok_or_else(|| "geometry.coordinates is missing".to_string())?;

    match kind {
        "Point" => position(coordinates)?,
        "MultiPoint" => positions(coordinates, 1)?,
        "LineString" => positions(coordinates, 2)?,
        "MultiLineString" => lines(coordinates)?,
        "Polygon" => polygon(coordinates)?,
        "MultiPolygon" => multipolygon(coordinates)?,
        other => return Err(format!("unsupported geometry type {other}")),
    }
    Ok(())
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
            "coordinate ({lon}, {lat}) outside the SIPAM envelope"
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

/// Builds a SIPAM page URL with the per-layer unique sort expression
/// GeoServer requires when `startIndex` is present on a view without a
/// primary key.
fn layer_page_url(endpoint: &str, layer: LayerSpec, start_index: usize) -> Result<String> {
    let type_name = format!("SIPAM:{}", layer.dataset);
    let mut url = reqwest::Url::parse(&wfs::layer_url(endpoint, &type_name, start_index)?)
        .context("invalid SIPAM layer URL")?;
    url.query_pairs_mut().append_pair("sortBy", layer.sort_by);
    Ok(url.into())
}

/// Rejects the old `sipam.gov.pl/geoserver/...` alias and any non-HTTPS host
/// other than the canonical WFS host. Loopback endpoints are allowed for the
/// offline mock server.
pub fn validate_endpoint(endpoint: &str) -> Result<()> {
    let url = reqwest::Url::parse(endpoint)
        .with_context(|| format!("invalid SIPAM endpoint {endpoint:?}"))?;
    if is_loopback(&url) {
        return Ok(());
    }
    if url.scheme() != "https" {
        bail!("SIPAM endpoint must use https://{REQUIRED_HOST} (got {endpoint:?})");
    }
    if url.host_str() != Some(REQUIRED_HOST) {
        bail!(
            "SIPAM endpoint must use {REQUIRED_HOST}, not {endpoint:?} \
             (the sipam.gov.pl alias serves an HTML homepage)"
        );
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

struct LayerOutcome {
    seen: i64,
    changed: i64,
    pruned: i64,
    unchanged: bool,
}

pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source SIPAM is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source SIPAM is not approved (licence status {})",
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
                    "SIPAM layer synced"
                );
            }
            Err(error) => {
                if let Some(budget) = http_cache::is_budget_exhausted(&error)
                    && budget.first_request
                {
                    tracing::info!(
                        next_allowed_at = ?budget.next_allowed_at,
                        "SIPAM budget exhausted; skipping run"
                    );
                    return Ok(Some(RunStats {
                        skipped: true,
                        ..RunStats::default()
                    }));
                }
                tracing::error!(
                    dataset = layer.dataset,
                    %error,
                    "SIPAM layer failed; keeping its previous rows and prune"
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
            "SIPAM partial sync: {} layer(s) failed: {}",
            failures.len(),
            failures.join("; ")
        );
    }

    tracing::info!(seen, changed, "SIPAM snapshot upserted");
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
    let url = layer_page_url(endpoint, layer, 0)?;
    let key_prefix = format!("sipam:{}:4326", layer.dataset);
    let cache = wfs::WfsCache {
        pool,
        source_key: SOURCE,
        key_prefix: &key_prefix,
        now: run_start,
        requests_started,
    };
    let collection = wfs::fetch_features(client, &url, USER_AGENT_VALUE, Some(&cache))
        .await
        .with_context(|| format!("SIPAM layer {} fetch failed", layer.dataset))?;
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
                "SIPAM feature skipped"
            );
        }
        if parsed.features.is_empty() {
            bail!(
                "SIPAM layer {} has no usable features ({} skipped)",
                layer.dataset,
                parsed.skipped.len()
            );
        }

        upsert_layer(
            pool,
            layer,
            &parsed.features,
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
    features: &[SipamFeature],
    run_start: DateTime<Utc>,
    license: &str,
    attribution: &str,
    source_url: &str,
) -> Result<(i64, i64)> {
    let mut by_id: BTreeMap<&str, &SipamFeature> = BTreeMap::new();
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
            "SIPAM layer {} produced {} duplicate external ID(s): {}; \
             refusing to collapse rows",
            layer.dataset,
            duplicate_ids.len(),
            duplicate_ids.join(", ")
        );
    }
    let unique: Vec<&SipamFeature> = by_id.into_values().collect();
    let mut rows = Vec::with_capacity(unique.len());
    for feature in &unique {
        let is_polygon = matches!(
            feature.geometry.get("type").and_then(Value::as_str),
            Some("Polygon" | "MultiPolygon")
        );
        rows.push((
            *feature,
            serde_json::to_string(&feature.geometry)?,
            is_polygon,
        ));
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
                 (source, dataset, external_id, feature_type, name, name_short,
                  status, country, valid_from, valid_to, geom, attributes, license,
                  attribution, source_url, confidence, fetched_at)
             ",
        );
        query.push_values(chunk, |mut row, (feature, geometry, is_polygon)| {
            row.push_bind(SOURCE)
                .push_bind(feature.dataset)
                .push_bind(&feature.external_id)
                .push_bind(feature.feature_type)
                .push_bind(feature.name.as_deref())
                .push_bind(feature.name_short.as_deref())
                .push_bind(feature.status.as_deref())
                .push_bind(feature.country.as_deref())
                .push_bind(feature.valid_from)
                .push_bind(feature.valid_to)
                .push("CASE WHEN ")
                .push_bind_unseparated(*is_polygon)
                .push_unseparated(
                    " THEN ST_Multi(ST_Force2D(ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON(",
                )
                .push_bind_unseparated(geometry.as_str())
                .push_unseparated(
                    "), 4326)))) ELSE ST_Force2D(ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON(",
                )
                .push_bind_unseparated(geometry.as_str())
                .push_unseparated("), 4326))) END")
                .push_bind(&feature.attributes)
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
                 name_short = EXCLUDED.name_short,
                 status = EXCLUDED.status,
                 country = EXCLUDED.country,
                 valid_from = EXCLUDED.valid_from,
                 valid_to = EXCLUDED.valid_to,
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

    let mut pruned = 0_i64;
    if current > 0 {
        if (unique.len() as i64) * 2 >= current {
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
                new = unique.len(),
                current,
                "SIPAM prune skipped: new row count is below half of the current rows"
            );
        }
    }

    tx.commit().await?;
    Ok((unique.len() as i64, pruned))
}
