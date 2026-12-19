//! EMODnet Seabed Habitats EUSeaMap 2025 (EUNIS 2019, 800 m) (Phase C12a).
//!
//! The `emodnet_view:eusm2025_eunis2019_800` WFS layer is the only habitat
//! product ingested. The HELCOM layer (`eusm2025_helcom_800`) is deliberately
//! never requested: its sampled features returned `geometry:null`.
//!
//! The layer is a modelled predictive map, not a survey, so every row is
//! stored with `confidence = 'MEDIUM'`. Features are fetched for the Polish
//! Baltic bbox (`14.2,53.8,19.0,54.9,EPSG:4326`) with `count=500` pagination,
//! validated against the EMODnet Baltic envelope, and written as
//! `MultiPolygon`. Null or invalid geometry is skipped and logged; a layer
//! with fewer than [`MIN_FEATURES`] usable polygons is a failure and leaves
//! the previous rows untouched.

use std::collections::BTreeMap;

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

pub const SOURCE: &str = "EMODNET_HABITATS";
pub const DEFAULT_ENDPOINT: &str =
    "https://ows.emodnet-seabedhabitats.eu/geoserver/emodnet_view/wfs";
pub const REQUIRED_HOST: &str = "ows.emodnet-seabedhabitats.eu";
pub const USER_AGENT_VALUE: &str = "rf-platform-emodnet-habitats/0.1";
pub const LICENSE: &str = "CC BY 4.0";
pub const ATTRIBUTION: &str = "Licensed under CC-BY 4.0 from the European Marine \
                               Observation and Data Network (EMODnet) Seabed Habitats \
                               initiative (https://emodnet.ec.europa.eu/en/seabed-habitats), \
                               funded by the European Commission.";
pub const DATASET_VERSION: &str = "EUSeaMap_2025";
pub const LAYER: &str = "emodnet_view:eusm2025_eunis2019_800";
pub const HELCOM_LAYER: &str = "emodnet_view:eusm2025_helcom_800";
pub const BBOX: &str = "14.2,53.8,19.0,54.9,EPSG:4326";
pub const CACHE_KEY_PREFIX: &str = "emodnet_habitats:wfs:eusm2025_eunis2019_800:pl:bbox";

/// Explicit per-run request cap for WFS pagination and retries.
pub const MAX_REQUESTS_PER_RUN: usize = 20;
pub const CONFIDENCE: &str = "MEDIUM";

/// Inclusive Poland/Baltic envelope: `(min_lon, min_lat, max_lon, max_lat)`.
pub const ENVELOPE: (f64, f64, f64, f64) = (10.0, 53.0, 25.0, 56.5);

/// Below this many usable habitats the source snapshot is treated as a
/// failure instead of a valid (possibly empty) layer.
pub const MIN_FEATURES: usize = 300;

const BATCH_SIZE: usize = 500;

/// One normalized EUSeaMap habitat polygon, ready for
/// `external_seabed_habitats`.
#[derive(Debug, Clone, PartialEq)]
pub struct Habitat {
    pub external_id: String,
    pub eunis2019_code: Option<String>,
    pub eunis2019_description: Option<String>,
    pub eunis_level2: Option<String>,
    pub substrate: Option<String>,
    pub biozone: Option<String>,
    pub energy_class: Option<String>,
    pub salinity: Option<String>,
    pub oxygen: Option<String>,
    pub msfd_bbht: Option<String>,
    pub geometry: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedFeature {
    pub index: usize,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedHabitats {
    pub features: Vec<Habitat>,
    pub skipped: Vec<SkippedFeature>,
}

/// Parses and validates every feature in the habitat snapshot. Invalid rows
/// are skipped with a reason; the caller decides whether too few valid rows
/// make the whole layer a failure.
pub fn parse_features(features: &[wfs::Feature]) -> ParsedHabitats {
    let mut parsed = Vec::with_capacity(features.len());
    let mut skipped = Vec::new();
    for (index, feature) in features.iter().enumerate() {
        match normalize_feature(feature) {
            Ok(habitat) => parsed.push(habitat),
            Err(reason) => skipped.push(SkippedFeature { index, reason }),
        }
    }
    ParsedHabitats {
        features: parsed,
        skipped,
    }
}

fn normalize_feature(feature: &wfs::Feature) -> Result<Habitat, String> {
    let geometry = feature
        .geometry
        .as_ref()
        .ok_or_else(|| "geometry is null".to_string())?;
    validate_geometry(geometry)?;
    let eunis2019_code = text(&feature.properties, "eunis2019c");
    let external_id = match feature
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(id) => format!("{DATASET_VERSION}:{id}"),
        // A GeoServer row id is not a durable product id. When it is missing,
        // retain the §5.2 fallback shape: EUNIS code plus a stable geometry hash.
        None => format!(
            "eunis2019_code:{}:{}",
            eunis2019_code.as_deref().unwrap_or("unknown"),
            geometry_hash(geometry)
        ),
    };
    Ok(Habitat {
        external_id,
        eunis2019_code,
        eunis2019_description: text(&feature.properties, "eunis2019d")
            .or_else(|| text(&feature.properties, "all2019d")),
        eunis_level2: text(&feature.properties, "all2019dl2"),
        substrate: text(&feature.properties, "substrate"),
        biozone: text(&feature.properties, "biozone"),
        energy_class: text(&feature.properties, "energy"),
        salinity: text(&feature.properties, "salinity"),
        oxygen: text(&feature.properties, "oxygen"),
        msfd_bbht: text(&feature.properties, "msfd_bbht"),
        geometry: geometry.clone(),
    })
}

fn text(properties: &Map<String, Value>, key: &str) -> Option<String> {
    properties
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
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
        "Polygon" => polygon(coordinates),
        "MultiPolygon" => multipolygon(coordinates),
        other => Err(format!(
            "geometry type {other} is not a Polygon/MultiPolygon for the habitat table"
        )),
    }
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

fn polygon(value: &Value) -> Result<(), String> {
    let rings = value
        .as_array()
        .ok_or_else(|| "geometry polygon is not an array".to_string())?;
    if rings.is_empty() {
        return Err("geometry polygon has no rings".to_string());
    }
    for ring in rings {
        let positions = ring
            .as_array()
            .ok_or_else(|| "geometry ring is not an array".to_string())?;
        if positions.len() < 4 {
            return Err(format!(
                "geometry ring needs at least 4 positions, found {}",
                positions.len()
            ));
        }
        for position in positions {
            validate_position(position)?;
        }
    }
    Ok(())
}

fn validate_position(value: &Value) -> Result<(), String> {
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

/// Builds the first habitat page URL with the fixed Polish bbox. Pagination
/// (`count=500`, `startIndex`) is handled by [`wfs::fetch_features`].
pub fn layer_url(endpoint: &str) -> Result<String> {
    let mut url = reqwest::Url::parse(&wfs::layer_url(endpoint, LAYER, 0)?)
        .context("invalid EMODnet seabed-habitats layer URL")?;
    url.query_pairs_mut().append_pair("bbox", BBOX);
    Ok(url.into())
}

/// Rejects any non-HTTPS production host other than the canonical EMODnet
/// Seabed Habitats WFS. Loopback endpoints are allowed for the offline mock
/// server.
pub fn validate_endpoint(endpoint: &str) -> Result<()> {
    let url = reqwest::Url::parse(endpoint)
        .with_context(|| format!("invalid EMODnet seabed-habitats endpoint {endpoint:?}"))?;
    if is_loopback(&url) {
        return Ok(());
    }
    if url.scheme() != "https" {
        bail!(
            "EMODnet seabed-habitats endpoint must use https://{REQUIRED_HOST} (got {endpoint:?})"
        );
    }
    if url.host_str() != Some(REQUIRED_HOST) {
        bail!("EMODnet seabed-habitats endpoint must use {REQUIRED_HOST}, not {endpoint:?}");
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
/// parsed habitat with `ST_CollectionExtract(..., 3)` and return the rows whose
/// result is empty or not a polygon. A collapsed or spiked polygon is logged
/// and skipped instead of aborting the snapshot with a cast failure.
async fn filter_degenerate_geometry(
    pool: &PgPool,
    features: Vec<Habitat>,
) -> Result<(Vec<Habitat>, Vec<GeometrySkip>)> {
    if features.is_empty() {
        return Ok((features, Vec::new()));
    }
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
                        3
                    ) AS geom
             FROM unnest($1::bigint[], $2::text[]) AS u(idx, geojson)
         ) v
         WHERE v.geom IS NULL
            OR ST_IsEmpty(v.geom)
            OR GeometryType(v.geom) NOT IN ('POLYGON', 'MULTIPOLYGON')",
    )
    .bind(&indices)
    .bind(&geojson)
    .fetch_all(pool)
    .await?;

    let bad: BTreeMap<usize, String> = bad
        .into_iter()
        .map(|(index, kind, empty)| {
            let reason = if empty {
                "geometry became empty after ST_MakeValid".to_string()
            } else {
                format!("geometry became {kind} after ST_MakeValid; expected Polygon/MultiPolygon")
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

pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    run_inner(pool, policy)
        .await
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

async fn run_inner(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source EMODNET_HABITATS is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source EMODNET_HABITATS is not approved (licence status {})",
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
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("EMODnet seabed-habitats budget exhausted; skipping run");
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let client = wfs::client(USER_AGENT_VALUE)?;
    let license = policy.license.as_deref().unwrap_or(LICENSE);
    let attribution = policy.attribution.as_deref().unwrap_or(ATTRIBUTION);
    let url = layer_url(endpoint)?;
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    let cache = wfs::WfsCache {
        pool,
        source_key: SOURCE,
        key_prefix: CACHE_KEY_PREFIX,
        now,
        cap: &cap,
    };

    let (collection, pending_writes) =
        match wfs::fetch_features_deferred(&client, &url, USER_AGENT_VALUE, Some(&cache)).await {
            Ok(fetched) => fetched,
            Err(error) => {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error.context("EMODnet seabed-habitats fetch failed"));
            }
        };
    if collection.unchanged {
        if let Err(error) = pending_writes.commit(&cache).await {
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
        tracing::info!("EMODnet seabed-habitats snapshot unchanged; skipping rewrite");
        return Ok(Some(RunStats {
            seen: collection.features.len() as i64,
            changed: 0,
            skipped: false,
        }));
    }
    let processed = async {
        let parsed = parse_features(&collection.features);
        for skip in &parsed.skipped {
            tracing::warn!(
                index = skip.index,
                reason = %skip.reason,
                "EMODnet seabed-habitat feature skipped"
            );
        }
        let parsed_skipped = parsed.skipped.len();
        let (features, geometry_skips) = filter_degenerate_geometry(pool, parsed.features).await?;
        for skip in &geometry_skips {
            tracing::warn!(
                index = skip.index,
                external_id = %skip.external_id,
                reason = %skip.reason,
                "EMODnet seabed-habitat feature skipped after geometry normalization"
            );
        }
        if features.len() < MIN_FEATURES {
            bail!(
                "EMODnet seabed-habitats layer returned {} usable polygon(s); at least \
             {MIN_FEATURES} are required ({} skipped, {} degenerate geometry)",
                features.len(),
                parsed_skipped,
                geometry_skips.len()
            );
        }

        upsert_habitats(pool, &features, now, license, attribution, &url).await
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
                    now,
                    http_cache::ErrorStatus::Error,
                    &http_cache::without_url_message(&error),
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
            }
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
    };

    if let Err(error) = pending_writes.commit(&cache).await {
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        return Err(error);
    }
    tracing::info!(
        seen = collection.features.len(),
        changed,
        pruned,
        "EMODnet seabed-habitats snapshot upserted"
    );
    Ok(Some(RunStats {
        seen: collection.features.len() as i64,
        changed,
        skipped: false,
    }))
}

async fn upsert_habitats(
    pool: &PgPool,
    habitats: &[Habitat],
    run_start: DateTime<Utc>,
    license: &str,
    attribution: &str,
    source_url: &str,
) -> Result<(i64, i64)> {
    let mut by_id: BTreeMap<&str, &Habitat> = BTreeMap::new();
    let mut duplicate_ids: Vec<&str> = Vec::new();
    for habitat in habitats {
        if by_id.insert(&habitat.external_id, habitat).is_some() {
            duplicate_ids.push(&habitat.external_id);
        }
    }
    if !duplicate_ids.is_empty() {
        duplicate_ids.sort_unstable();
        duplicate_ids.dedup();
        bail!(
            "EMODnet seabed-habitats produced {} duplicate external ID(s): {}; \
             refusing to collapse rows",
            duplicate_ids.len(),
            duplicate_ids.join(", ")
        );
    }
    let unique: Vec<&Habitat> = by_id.into_values().collect();
    let mut rows = Vec::with_capacity(unique.len());
    for habitat in &unique {
        rows.push((*habitat, serde_json::to_string(&habitat.geometry)?));
    }

    let mut tx = pool.begin().await?;
    let current: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_seabed_habitats
         WHERE source = $1 AND dataset_version = $2",
    )
    .bind(SOURCE)
    .bind(DATASET_VERSION)
    .fetch_one(&mut *tx)
    .await?;

    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_seabed_habitats
                 (source, dataset_version, external_id, eunis2019_code,
                  eunis2019_description, eunis_level2, substrate, biozone,
                  energy_class, salinity, oxygen, msfd_bbht, geom, license,
                  attribution, source_url, confidence, fetched_at)
             ",
        );
        query.push_values(chunk, |mut row, (habitat, geometry)| {
            row.push_bind(SOURCE)
                .push_bind(DATASET_VERSION)
                .push_bind(&habitat.external_id)
                .push_bind(habitat.eunis2019_code.as_deref())
                .push_bind(habitat.eunis2019_description.as_deref())
                .push_bind(habitat.eunis_level2.as_deref())
                .push_bind(habitat.substrate.as_deref())
                .push_bind(habitat.biozone.as_deref())
                .push_bind(habitat.energy_class.as_deref())
                .push_bind(habitat.salinity.as_deref())
                .push_bind(habitat.oxygen.as_deref())
                .push_bind(habitat.msfd_bbht.as_deref())
                .push(
                    "ST_Multi(ST_Force2D(ST_CollectionExtract(ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON(",
                )
                .push_bind_unseparated(geometry.as_str())
                .push_unseparated("), 4326)), 3)))")
                .push_bind(license)
                .push_bind(attribution)
                .push_bind(source_url)
                .push_bind(CONFIDENCE)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, dataset_version, external_id) DO UPDATE SET
                 eunis2019_code = EXCLUDED.eunis2019_code,
                 eunis2019_description = EXCLUDED.eunis2019_description,
                 eunis_level2 = EXCLUDED.eunis_level2,
                 substrate = EXCLUDED.substrate,
                 biozone = EXCLUDED.biozone,
                 energy_class = EXCLUDED.energy_class,
                 salinity = EXCLUDED.salinity,
                 oxygen = EXCLUDED.oxygen,
                 msfd_bbht = EXCLUDED.msfd_bbht,
                 geom = EXCLUDED.geom,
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
        if new_count >= MIN_FEATURES as i64 && new_count * 2 >= current {
            pruned = sqlx::query(
                "DELETE FROM external_seabed_habitats
                 WHERE source = $1 AND dataset_version = $2 AND fetched_at < $3",
            )
            .bind(SOURCE)
            .bind(DATASET_VERSION)
            .bind(run_start)
            .execute(&mut *tx)
            .await?
            .rows_affected() as i64;
        } else {
            tracing::warn!(
                new = new_count,
                current,
                "EMODnet seabed-habitats prune skipped: the new snapshot is below \
                 the 300-row minimum or half of the current rows"
            );
        }
    }

    tx.commit().await?;
    Ok((new_count, pruned))
}
