//! EMODnet Bathymetry DTM 2024 depth contours (Phase C12a).
//!
//! EMODnet publishes the harmonised Digital Terrain Model and a derived
//! `emodnet:contours` WFS layer. This adapter fetches the single Polish Baltic
//! bbox (`13.5,53.0,20.0,55.5,EPSG:4326`), keeps only valid EPSG:4326
//! `LineString` features with an integer `elevation`, and writes
//! `external_bathymetry_contours`. The full raster is not ingested.
//!
//! Bathymetry is **not for navigation**; the warning is part of the stored
//! attribution, and the API/UI surfaces it. The layer is a visual reference
//! only.
//!
//! A run is refused before any upsert when fewer than [`MIN_FEATURES`] usable
//! contours remain, and existing rows are pruned only after a complete
//! snapshot that is at least half of the current row count. Null or invalid
//! geometry is skipped and logged; it is never inserted.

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

pub const SOURCE: &str = "EMODNET_BATHY";
pub const DEFAULT_ENDPOINT: &str = "https://ows.emodnet-bathymetry.eu/wfs";
pub const REQUIRED_HOST: &str = "ows.emodnet-bathymetry.eu";
pub const USER_AGENT_VALUE: &str = "rf-platform-emodnet-bathymetry/0.1";
pub const LICENSE: &str = "CC BY 4.0";
pub const ATTRIBUTION: &str = "EMODnet Bathymetry Consortium (2024). EMODnet Digital \
                              Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.";
pub const DATASET_VERSION: &str = "DTM_2024";
pub const LAYER: &str = "emodnet:contours";
pub const BBOX: &str = "13.5,53.0,20.0,55.5,EPSG:4326";
pub const CACHE_KEY_PREFIX: &str = "emodnet_bathy:wfs:contours:pl:bbox";

/// Explicit per-run request cap for WFS pagination and retries.
pub const MAX_REQUESTS_PER_RUN: usize = 20;

/// Inclusive Poland/Baltic envelope: `(min_lon, min_lat, max_lon, max_lat)`.
pub const ENVELOPE: (f64, f64, f64, f64) = (10.0, 53.0, 25.0, 56.5);

/// Below this many usable contours the source snapshot is treated as a
/// failure instead of a valid (possibly empty) layer.
pub const MIN_FEATURES: usize = 20;

const BATCH_SIZE: usize = 500;

/// One normalized depth contour, ready for `external_bathymetry_contours`.
#[derive(Debug, Clone, PartialEq)]
pub struct Contour {
    pub external_id: String,
    pub elevation_m: i32,
    pub geometry: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedFeature {
    pub index: usize,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedContours {
    pub features: Vec<Contour>,
    pub skipped: Vec<SkippedFeature>,
}

/// Parses and validates every feature in the contour snapshot. Invalid rows
/// are skipped with a reason; the caller decides whether too few valid rows
/// make the whole layer a failure.
pub fn parse_features(features: &[wfs::Feature]) -> ParsedContours {
    let mut parsed = Vec::with_capacity(features.len());
    let mut skipped = Vec::new();
    for (index, feature) in features.iter().enumerate() {
        match normalize_feature(feature) {
            Ok(contour) => parsed.push(contour),
            Err(reason) => skipped.push(SkippedFeature { index, reason }),
        }
    }
    ParsedContours {
        features: parsed,
        skipped,
    }
}

fn normalize_feature(feature: &wfs::Feature) -> Result<Contour, String> {
    let geometry = feature
        .geometry
        .as_ref()
        .ok_or_else(|| "geometry is null".to_string())?;
    validate_geometry(geometry)?;
    let elevation_m = elevation_m(&feature.properties)?;
    let external_id = match feature
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(id) => format!("{DATASET_VERSION}:{id}"),
        // A GeoServer row id is not a durable product id. When it is missing,
        // retain the §5.2 fallback shape: elevation plus a stable geometry hash.
        None => format!("elevation_m:{elevation_m}:{}", geometry_hash(geometry)),
    };
    Ok(Contour {
        external_id,
        elevation_m,
        geometry: geometry.clone(),
    })
}

fn elevation_m(properties: &Map<String, Value>) -> Result<i32, String> {
    let value = properties
        .get("elevation")
        .ok_or_else(|| "elevation is missing".to_string())?;
    let number = value
        .as_i64()
        .or_else(|| {
            value
                .as_f64()
                .filter(|number| number.is_finite() && number.fract() == 0.0)
                .map(|number| number as i64)
        })
        .ok_or_else(|| "elevation is not an integer".to_string())?;
    i32::try_from(number).map_err(|_| "elevation is out of range".to_string())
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
    if kind != "LineString" {
        return Err(format!(
            "geometry type {kind} is not a LineString for the bathymetry table"
        ));
    }
    let coordinates = object
        .get("coordinates")
        .and_then(Value::as_array)
        .ok_or_else(|| "geometry.coordinates is not an array".to_string())?;
    if coordinates.len() < 2 {
        return Err(format!(
            "geometry needs at least 2 positions, found {}",
            coordinates.len()
        ));
    }
    let mut origin: Option<(f64, f64)> = None;
    let mut distinct = false;
    for position in coordinates {
        let point = validate_position(position)?;
        match origin {
            Some(origin) if origin != point => distinct = true,
            None => origin = Some(point),
            _ => {}
        }
    }
    if !distinct {
        return Err("geometry needs at least 2 distinct positions".to_string());
    }
    Ok(())
}

fn validate_position(value: &Value) -> Result<(f64, f64), String> {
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
    Ok((lon, lat))
}

/// Builds the single contour request URL with the fixed Polish bbox.
pub fn layer_url(endpoint: &str) -> Result<String> {
    let mut url = reqwest::Url::parse(&wfs::layer_url(endpoint, LAYER, 0)?)
        .context("invalid EMODnet bathymetry layer URL")?;
    url.query_pairs_mut().append_pair("bbox", BBOX);
    Ok(url.into())
}

/// Rejects any non-HTTPS production host other than the canonical EMODnet
/// bathymetry WFS. Loopback endpoints are allowed for the offline mock server.
pub fn validate_endpoint(endpoint: &str) -> Result<()> {
    let url = reqwest::Url::parse(endpoint)
        .with_context(|| format!("invalid EMODnet bathymetry endpoint {endpoint:?}"))?;
    if is_loopback(&url) {
        return Ok(());
    }
    if url.scheme() != "https" {
        bail!("EMODnet bathymetry endpoint must use https://{REQUIRED_HOST} (got {endpoint:?})");
    }
    if url.host_str() != Some(REQUIRED_HOST) {
        bail!("EMODnet bathymetry endpoint must use {REQUIRED_HOST}, not {endpoint:?}");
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
/// parsed contour with `ST_CollectionExtract(..., 2)` and return the rows whose
/// result is an empty or non-LineString geometry. Those rows are logged and
/// skipped instead of aborting the whole snapshot with a cast failure.
async fn filter_degenerate_geometry(
    pool: &PgPool,
    features: Vec<Contour>,
) -> Result<(Vec<Contour>, Vec<GeometrySkip>)> {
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
                        2
                    ) AS geom
             FROM unnest($1::bigint[], $2::text[]) AS u(idx, geojson)
         ) v
         WHERE v.geom IS NULL
            OR ST_IsEmpty(v.geom)
            OR GeometryType(v.geom) <> 'LINESTRING'",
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
                format!("geometry became {kind} after ST_MakeValid; expected LineString")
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
        bail!("source EMODNET_BATHY is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source EMODNET_BATHY is not approved (licence status {})",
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
        tracing::info!("EMODnet bathymetry budget exhausted; skipping run");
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
                return Err(error.context("EMODnet bathymetry contour fetch failed"));
            }
        };
    if collection.unchanged {
        if let Err(error) = pending_writes.commit(&cache).await {
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
        tracing::info!("EMODnet bathymetry snapshot unchanged; skipping rewrite");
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
                "EMODnet bathymetry contour skipped"
            );
        }
        let parsed_skipped = parsed.skipped.len();
        let (features, geometry_skips) = filter_degenerate_geometry(pool, parsed.features).await?;
        for skip in &geometry_skips {
            tracing::warn!(
                index = skip.index,
                external_id = %skip.external_id,
                reason = %skip.reason,
                "EMODnet bathymetry contour skipped after geometry normalization"
            );
        }
        if features.len() < MIN_FEATURES {
            bail!(
                "EMODnet bathymetry layer returned {} usable contour(s); at least {MIN_FEATURES} \
             are required ({} skipped, {} degenerate geometry)",
                features.len(),
                parsed_skipped,
                geometry_skips.len()
            );
        }

        upsert_contours(pool, &features, now, license, attribution, &url).await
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
        "EMODnet bathymetry snapshot upserted"
    );
    Ok(Some(RunStats {
        seen: collection.features.len() as i64,
        changed,
        skipped: false,
    }))
}

async fn upsert_contours(
    pool: &PgPool,
    contours: &[Contour],
    run_start: DateTime<Utc>,
    license: &str,
    attribution: &str,
    source_url: &str,
) -> Result<(i64, i64)> {
    let mut by_id: BTreeMap<&str, &Contour> = BTreeMap::new();
    let mut duplicate_ids: Vec<&str> = Vec::new();
    for contour in contours {
        if by_id.insert(&contour.external_id, contour).is_some() {
            duplicate_ids.push(&contour.external_id);
        }
    }
    if !duplicate_ids.is_empty() {
        duplicate_ids.sort_unstable();
        duplicate_ids.dedup();
        bail!(
            "EMODnet bathymetry produced {} duplicate external ID(s): {}; \
             refusing to collapse rows",
            duplicate_ids.len(),
            duplicate_ids.join(", ")
        );
    }
    let unique: Vec<&Contour> = by_id.into_values().collect();
    let mut rows = Vec::with_capacity(unique.len());
    for contour in &unique {
        rows.push((*contour, serde_json::to_string(&contour.geometry)?));
    }

    let mut tx = pool.begin().await?;
    let current: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_bathymetry_contours
         WHERE source = $1 AND dataset_version = $2",
    )
    .bind(SOURCE)
    .bind(DATASET_VERSION)
    .fetch_one(&mut *tx)
    .await?;

    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_bathymetry_contours
                 (source, dataset_version, external_id, elevation_m, geom, license,
                  attribution, source_url, fetched_at)
             ",
        );
        query.push_values(chunk, |mut row, (contour, geometry)| {
            row.push_bind(SOURCE)
                .push_bind(DATASET_VERSION)
                .push_bind(&contour.external_id)
                .push_bind(contour.elevation_m)
                .push("ST_Force2D(ST_CollectionExtract(ST_MakeValid(ST_SetSRID(ST_GeomFromGeoJSON(")
                .push_bind_unseparated(geometry.as_str())
                .push_unseparated("), 4326)), 2))")
                .push_bind(license)
                .push_bind(attribution)
                .push_bind(source_url)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, dataset_version, external_id) DO UPDATE SET
                 elevation_m = EXCLUDED.elevation_m,
                 geom = EXCLUDED.geom,
                 license = EXCLUDED.license,
                 attribution = EXCLUDED.attribution,
                 source_url = EXCLUDED.source_url,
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
                "DELETE FROM external_bathymetry_contours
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
                "EMODnet bathymetry prune skipped: the new snapshot is below \
                 the 20-row minimum or half of the current rows"
            );
        }
    }

    tx.commit().await?;
    Ok((new_count, pruned))
}
