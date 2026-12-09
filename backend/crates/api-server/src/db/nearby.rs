//! Phase D3 station-to-external “nearby” cross-reference.
//!
//! One authenticated, current-only radius query from a UKE station to the
//! existing isolated external layers. Every group joins `source_catalog` and
//! requires `enabled` plus `license_status = 'approved'`; a disabled or pending
//! source contributes no group and no count. The query never selects `raw`,
//! `tags`, `location_text`, contact fields, or IPs, never geocodes a row, and
//! never writes any table.
//!
//! Each group is SQL-capped with a window `count(*) OVER()` plus
//! `ORDER BY distance LIMIT $limit`; the route then applies one total item cap
//! across groups while keeping the pre-cap `count`. RUN/BROADCAST rows require
//! a current transmitter under an enabled network; DVB additionally excludes
//! `5G_BROADCAST`. OpenCelliD rows keep the published `range_m`/`samples` and
//! the `estimated` position caveat.
//!
//! Maritime `external_maritime_features.geom` is generic geometry: the query
//! first uses a latitude-aware geometry `ST_Expand` bbox (so the GiST index is
//! usable) and only then casts each candidate to geography for exact
//! `ST_DWithin`. Non-point/dimension>0 features are excluded.

use std::collections::HashMap;

use sqlx::PgPool;
use uuid::Uuid;

use super::query_error;
use crate::error::ApiError;
use crate::models::{GeoPoint, NearbyGroup, NearbyItem, NearbyResponse};

/// One source's distance and identity.
struct GroupSpec {
    kind: &'static str,
    source: &'static str,
}

/// The fixed group order exposed by the endpoint.
const GROUPS: [GroupSpec; 8] = [
    GroupSpec {
        kind: "CELL_SITES",
        source: "OPENCELLID",
    },
    GroupSpec {
        kind: "BROADCAST",
        source: "UKE_DAB",
    },
    GroupSpec {
        kind: "BROADCAST",
        source: "UKE_DVB",
    },
    GroupSpec {
        kind: "AMATEUR",
        source: "PZK",
    },
    GroupSpec {
        kind: "AVIATION",
        source: "OURAIRPORTS",
    },
    GroupSpec {
        kind: "OSM",
        source: "OSM",
    },
    GroupSpec {
        kind: "MARITIME",
        source: "SIPAM",
    },
    GroupSpec {
        kind: "MARITIME",
        source: "EMODNET_HA",
    },
];

/// Approximate metres per degree of latitude used for the maritime bbox.
const METRES_PER_DEGREE: f64 = 111_320.0;

#[derive(Debug, sqlx::FromRow)]
struct StationRow {
    lat: Option<f64>,
    lon: Option<f64>,
}

#[derive(Debug, sqlx::FromRow)]
struct CatalogSource {
    source: String,
    license: Option<String>,
    attribution: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct NearbyItemRow {
    id: String,
    name: Option<String>,
    distance_m: f64,
    source_url: Option<String>,
    license: Option<String>,
    attribution: Option<String>,
    precision: Option<String>,
    range_m: Option<i32>,
    samples: Option<i32>,
    total_count: i64,
}

fn nearby_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "nearby cross-reference query failed",
        "nearby data unavailable",
        error,
    )
}

/// Loads the nearby result, or `None` for an unknown station.
///
/// A station with no location returns `Some` with a null `station_location`
/// and no groups; it is an explicit empty result, never a 500.
pub async fn load_nearby(
    pool: &PgPool,
    station_id: Uuid,
    radius_m: u32,
    limit: u32,
) -> Result<Option<NearbyResponse>, ApiError> {
    let station = sqlx::query_as::<_, StationRow>(
        "SELECT ST_Y(location::geometry)::float8 AS lat, \
                ST_X(location::geometry)::float8 AS lon \
         FROM stations WHERE id = $1",
    )
    .bind(station_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| nearby_error("nearby station", error))?;

    let Some(station) = station else {
        return Ok(None);
    };

    let (Some(lat), Some(lon)) = (station.lat, station.lon) else {
        return Ok(Some(NearbyResponse {
            station_id,
            radius_m: i64::from(radius_m),
            station_location: None,
            groups: Vec::new(),
        }));
    };

    let catalog = load_catalog(pool).await?;
    let radius = f64::from(radius_m);
    let limit_i64 = i64::from(limit);
    let expand_degrees = maritime_expand_degrees(radius, lat);

    let mut groups = Vec::new();
    let mut remaining = usize::try_from(limit).unwrap_or(usize::MAX);

    for spec in GROUPS {
        let Some(metadata) = catalog.get(spec.source) else {
            continue;
        };

        let rows = fetch_group(
            pool,
            spec.source,
            lon,
            lat,
            radius,
            limit_i64,
            expand_degrees,
        )
        .await?;
        if rows.is_empty() {
            continue;
        }

        let count = rows[0].total_count;
        let mut items: Vec<NearbyItem> = rows
            .into_iter()
            .map(|row| NearbyItem {
                id: row.id,
                name: row.name,
                distance_m: row.distance_m,
                source_url: row.source_url,
                license: row.license.or_else(|| metadata.license.clone()),
                attribution: row.attribution.or_else(|| metadata.attribution.clone()),
                precision: row.precision,
                range_m: row.range_m,
                samples: row.samples,
            })
            .collect();

        if items.len() > remaining {
            items.truncate(remaining);
        }
        remaining = remaining.saturating_sub(items.len());

        groups.push(NearbyGroup {
            kind: spec.kind.to_string(),
            source: spec.source.to_string(),
            license: metadata.license.clone().unwrap_or_default(),
            attribution: metadata.attribution.clone().unwrap_or_default(),
            count,
            truncated: count > items.len() as i64,
            items,
        });
    }

    Ok(Some(NearbyResponse {
        station_id,
        radius_m: i64::from(radius_m),
        station_location: Some(GeoPoint { lat, lon }),
        groups,
    }))
}

/// Fetch the enabled/approved subset of the eight group sources.
async fn load_catalog(pool: &PgPool) -> Result<HashMap<String, CatalogSource>, ApiError> {
    let keys: Vec<String> = GROUPS
        .iter()
        .map(|group| group.source.to_string())
        .collect();

    let rows = sqlx::query_as::<_, CatalogSource>(
        "SELECT key AS source, license, attribution \
         FROM source_catalog \
         WHERE key = ANY($1) AND enabled AND license_status = 'approved'",
    )
    .bind(keys)
    .fetch_all(pool)
    .await
    .map_err(|error| nearby_error("nearby catalog", error))?;

    Ok(rows
        .into_iter()
        .map(|row| (row.source.clone(), row))
        .collect())
}

/// The longitude expansion needed to cover `radius_m` at this latitude.
///
/// `ST_Expand` is symmetric in x/y, so the larger (longitude) value is used
/// for both axes. The `cos(lat)` guard keeps a near-polar station from
/// dividing by zero; at 50 km the expansion stays bounded.
fn maritime_expand_degrees(radius_m: f64, lat: f64) -> f64 {
    let cosine = lat.to_radians().cos().abs().max(1e-6);
    (radius_m / METRES_PER_DEGREE).max(radius_m / (METRES_PER_DEGREE * cosine))
}

/// Runs the one SQL-capped query for a group.
async fn fetch_group(
    pool: &PgPool,
    source: &str,
    lon: f64,
    lat: f64,
    radius: f64,
    limit: i64,
    expand_degrees: f64,
) -> Result<Vec<NearbyItemRow>, ApiError> {
    let rows = match source {
        "OPENCELLID" => sqlx::query_as::<_, NearbyItemRow>(CELL_SITES_SQL)
            .bind(lon)
            .bind(lat)
            .bind(radius)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(|error| nearby_error("nearby cell sites", error))?,
        "UKE_DAB" => sqlx::query_as::<_, NearbyItemRow>(DAB_SQL)
            .bind(lon)
            .bind(lat)
            .bind(radius)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(|error| nearby_error("nearby DAB", error))?,
        "UKE_DVB" => sqlx::query_as::<_, NearbyItemRow>(DVB_SQL)
            .bind(lon)
            .bind(lat)
            .bind(radius)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(|error| nearby_error("nearby DVB", error))?,
        "PZK" => sqlx::query_as::<_, NearbyItemRow>(PZK_SQL)
            .bind(lon)
            .bind(lat)
            .bind(radius)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(|error| nearby_error("nearby PZK", error))?,
        "OURAIRPORTS" => sqlx::query_as::<_, NearbyItemRow>(AIRPORTS_SQL)
            .bind(lon)
            .bind(lat)
            .bind(radius)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(|error| nearby_error("nearby airports", error))?,
        "OSM" => sqlx::query_as::<_, NearbyItemRow>(OSM_SQL)
            .bind(lon)
            .bind(lat)
            .bind(radius)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(|error| nearby_error("nearby OSM", error))?,
        "SIPAM" | "EMODNET_HA" => sqlx::query_as::<_, NearbyItemRow>(MARITIME_SQL)
            .bind(lon)
            .bind(lat)
            .bind(source)
            .bind(expand_degrees)
            .bind(radius)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(|error| nearby_error("nearby maritime", error))?,
        _ => Vec::new(),
    };

    Ok(rows)
}

const CELL_SITES_SQL: &str = "\
    WITH p AS (SELECT ST_SetSRID(ST_MakePoint($1, $2), 4326) AS geom) \
    SELECT c.external_id AS id, NULL::text AS name, \
           ST_Distance(c.location, p.geom::geography)::float8 AS distance_m, \
           NULL::text AS source_url, c.license, c.attribution, \
           'estimated'::text AS precision, c.range_m, c.samples, \
           count(*) OVER() AS total_count \
    FROM cell_sites c \
    JOIN source_catalog sc ON sc.key = c.source_key \
     AND sc.enabled AND sc.license_status = 'approved' \
    CROSS JOIN p \
    WHERE c.source_key = 'OPENCELLID' AND c.active \
      AND c.location IS NOT NULL \
      AND ST_DWithin(c.location, p.geom::geography, $3) \
    ORDER BY distance_m \
    LIMIT $4";

const DAB_SQL: &str = "\
    WITH p AS (SELECT ST_SetSRID(ST_MakePoint($1, $2), 4326) AS geom) \
    SELECT b.external_id AS id, b.name, \
           ST_Distance(b.location, p.geom::geography)::float8 AS distance_m, \
           NULL::text AS source_url, NULL::text AS license, \
           NULL::text AS attribution, NULL::text AS precision, \
           NULL::int AS range_m, NULL::int AS samples, \
           count(*) OVER() AS total_count \
    FROM broadcast_sites b \
    JOIN source_catalog sc ON sc.key = b.source_key \
     AND sc.enabled AND sc.license_status = 'approved' \
    CROSS JOIN p \
    WHERE b.source_key = 'UKE_DAB' AND b.location IS NOT NULL \
      AND EXISTS ( \
          SELECT 1 FROM broadcast_transmitters t \
          JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
          JOIN broadcast_networks n ON n.id = m.network_id \
          WHERE t.site_id = b.id AND t.is_current \
            AND t.source_key = 'UKE_DAB' \
      ) \
      AND ST_DWithin(b.location, p.geom::geography, $3) \
    ORDER BY distance_m \
    LIMIT $4";

const DVB_SQL: &str = "\
    WITH p AS (SELECT ST_SetSRID(ST_MakePoint($1, $2), 4326) AS geom) \
    SELECT b.external_id AS id, b.name, \
           ST_Distance(b.location, p.geom::geography)::float8 AS distance_m, \
           NULL::text AS source_url, NULL::text AS license, \
           NULL::text AS attribution, NULL::text AS precision, \
           NULL::int AS range_m, NULL::int AS samples, \
           count(*) OVER() AS total_count \
    FROM broadcast_sites b \
    JOIN source_catalog sc ON sc.key = b.source_key \
     AND sc.enabled AND sc.license_status = 'approved' \
    CROSS JOIN p \
    WHERE b.source_key = 'UKE_DVB' AND b.location IS NOT NULL \
      AND EXISTS ( \
          SELECT 1 FROM broadcast_transmitters t \
          JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
          JOIN broadcast_networks n ON n.id = m.network_id \
          WHERE t.site_id = b.id AND t.is_current \
            AND t.source_key = 'UKE_DVB' \
            AND n.standard <> '5G_BROADCAST' \
      ) \
      AND ST_DWithin(b.location, p.geom::geography, $3) \
    ORDER BY distance_m \
    LIMIT $4";

const PZK_SQL: &str = "\
    WITH p AS (SELECT ST_SetSRID(ST_MakePoint($1, $2), 4326) AS geom) \
    SELECT n.external_id AS id, n.name, \
           ST_Distance(n.location, p.geom::geography)::float8 AS distance_m, \
           NULL::text AS source_url, n.license, n.attribution, \
           NULL::text AS precision, NULL::int AS range_m, NULL::int AS samples, \
           count(*) OVER() AS total_count \
    FROM amateur_nodes n \
    JOIN amateur_networks net ON net.network_id = n.network_id AND net.enabled \
    JOIN source_catalog sc ON sc.key = n.source_key \
     AND sc.enabled AND sc.license_status = 'approved' \
    CROSS JOIN p \
    WHERE n.source_key = 'PZK' AND n.location IS NOT NULL \
      AND NOT EXISTS ( \
          SELECT 1 FROM amateur_optouts o \
          WHERE o.network_id = n.network_id AND o.external_id = n.external_id \
      ) \
      AND ST_DWithin(n.location, p.geom::geography, $3) \
    ORDER BY distance_m \
    LIMIT $4";

const AIRPORTS_SQL: &str = "\
    WITH p AS (SELECT ST_SetSRID(ST_MakePoint($1, $2), 4326) AS geom) \
    SELECT a.external_id AS id, a.name, \
           ST_Distance(a.location, p.geom::geography)::float8 AS distance_m, \
           NULL::text AS source_url, a.license, a.attribution, \
           NULL::text AS precision, NULL::int AS range_m, NULL::int AS samples, \
           count(*) OVER() AS total_count \
    FROM external_airports a \
    JOIN source_catalog sc ON sc.key = a.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    CROSS JOIN p \
    WHERE a.source = 'OURAIRPORTS' AND a.missing_since IS NULL \
      AND a.location IS NOT NULL \
      AND ST_DWithin(a.location, p.geom::geography, $3) \
    ORDER BY distance_m \
    LIMIT $4";

const OSM_SQL: &str = "\
    WITH p AS (SELECT ST_SetSRID(ST_MakePoint($1, $2), 4326) AS geom) \
    SELECT e.external_id AS id, e.name, \
           ST_Distance(e.location, p.geom::geography)::float8 AS distance_m, \
           NULL::text AS source_url, e.license, e.attribution, \
           NULL::text AS precision, NULL::int AS range_m, NULL::int AS samples, \
           count(*) OVER() AS total_count \
    FROM external_sites e \
    JOIN source_catalog sc ON sc.key = e.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    CROSS JOIN p \
    WHERE e.source = 'OSM' AND e.location IS NOT NULL \
      AND ST_DWithin(e.location, p.geom::geography, $3) \
    ORDER BY distance_m \
    LIMIT $4";

const MARITIME_SQL: &str = "\
    WITH p AS (SELECT ST_SetSRID(ST_MakePoint($1, $2), 4326) AS geom) \
    SELECT f.external_id AS id, f.name, \
           ST_Distance(f.geom::geography, p.geom::geography)::float8 AS distance_m, \
           f.source_url, f.license, f.attribution, \
           NULL::text AS precision, NULL::int AS range_m, NULL::int AS samples, \
           count(*) OVER() AS total_count \
    FROM external_maritime_features f \
    JOIN source_catalog sc ON sc.key = f.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    CROSS JOIN p \
    WHERE f.source = $3 AND f.retired_at IS NULL AND f.geom IS NOT NULL \
      AND ST_Dimension(f.geom) = 0 \
      AND f.geom && ST_Expand(p.geom, $4) \
      AND ST_DWithin(f.geom::geography, p.geom::geography, $5) \
    ORDER BY distance_m \
    LIMIT $6";

#[cfg(test)]
mod tests {
    use super::{METRES_PER_DEGREE, maritime_expand_degrees};

    #[test]
    fn maritime_expand_is_latitude_aware() {
        let equator = maritime_expand_degrees(5_000.0, 0.0);
        assert!((equator - 5_000.0 / METRES_PER_DEGREE).abs() < 1e-12);

        let poland = maritime_expand_degrees(5_000.0, 52.2);
        assert!(poland > equator);
        assert!(
            (poland - 5_000.0 / (METRES_PER_DEGREE * 52.2_f64.to_radians().cos())).abs() < 1e-12
        );

        // A near-polar latitude stays finite.
        assert!(maritime_expand_degrees(50_000.0, 89.999).is_finite());
    }
}
