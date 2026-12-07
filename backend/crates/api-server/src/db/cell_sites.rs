//! Phase C14a OpenCelliD read queries.
//!
//! Two source-gated current-only surfaces are built from `cell_sites`:
//!
//! - `/api/v1/cell-sites` lists active cells inside a required bbox with
//!   radio/MCC/MNC filters and a 5000-row page cap;
//! - `/api/v1/cell-sites/{id}` returns one active cell.
//!
//! Every query joins `source_catalog` and requires `enabled` plus
//! `license_status = 'approved'`, so a disabled or pending OPENCELLID source
//! answers with an empty page or a 404, never stale rows. The table is
//! current-only, so `as_of` is rejected by the route.
//!
//! OpenCelliD positions are estimates: every row carries
//! `precision = "estimated"`, the published `range_m`/`samples`, and the exact
//! CC BY-SA 4.0 license/attribution. A row without a usable coordinate is kept
//! in the detail surface with null geometry and is never mapped. `raw` is
//! never selected. No query writes the UKE, C11, C8a, C12a, or C13a tables.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::query_error;
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{CellSite, Page};

/// The one source this module serves.
pub const SOURCE: &str = "OPENCELLID";

/// OpenCelliD coordinates are community estimates, not exact tower positions.
pub const PRECISION: &str = "estimated";

/// The radio values accepted by `GET /api/v1/cell-sites?radio=`.
pub const RADIOS: [&str; 5] = ["GSM", "UMTS", "LTE", "NR", "CDMA"];

/// Parses a radio value case-insensitively and returns its stored spelling.
#[allow(clippy::should_implement_trait)]
pub fn parse_radio(value: &str) -> Option<&'static str> {
    match value.to_ascii_uppercase().as_str() {
        "GSM" => Some("GSM"),
        "UMTS" => Some("UMTS"),
        "LTE" => Some("LTE"),
        "NR" => Some("NR"),
        "CDMA" => Some("CDMA"),
        _ => None,
    }
}

/// Filters for `GET /api/v1/cell-sites`.
#[derive(Debug, Clone, Copy)]
pub struct CellSiteFilters {
    pub bbox: Bbox,
    pub radio: Option<&'static str>,
    pub mcc: Option<i16>,
    pub mnc: Option<i16>,
}

/// Lists active cells inside the bbox ordered by id for stable pagination.
pub async fn list_cell_sites(
    pool: &PgPool,
    filters: &CellSiteFilters,
    page: Pagination,
) -> Result<Page<CellSite>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(CELL_SITE_COLUMNS);
    push_filters(&mut query, filters);
    query.push(" ORDER BY c.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<CellSiteRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "cell-site list",
                "cell-site list failed",
                "cell site data unavailable",
                error,
            )
        })?;

    let total = cell_site_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(CellSite::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Returns one active cell, or `None` for an unknown, inactive, or gated row.
pub async fn get_cell_site(pool: &PgPool, id: i64) -> Result<Option<CellSite>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(CELL_SITE_COLUMNS);
    query.push(" AND c.id = ");
    query.push_bind(id);

    let row = query
        .build_query_as::<CellSiteRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "cell-site detail",
                "cell-site detail failed",
                "cell site data unavailable",
                error,
            )
        })?;

    Ok(row.map(CellSite::from))
}

async fn cell_site_count(pool: &PgPool, filters: &CellSiteFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*)");
    query.push(CELL_SITE_FROM);
    push_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "cell-site count",
                "cell-site count failed",
                "cell site data unavailable",
                error,
            )
        })
}

const CELL_SITE_FROM: &str = "\
    FROM cell_sites c
    JOIN source_catalog sc ON sc.key = c.source_key
     AND sc.enabled AND sc.license_status = 'approved'
    WHERE c.source_key = 'OPENCELLID' AND c.active";

const CELL_SITE_COLUMNS: &str = "\
    SELECT c.id, c.source_key AS source, c.external_id, c.radio, c.mcc, c.mnc,
           c.lac, c.cid, c.pci_psc, c.range_m, c.samples, c.first_seen_at,
           c.updated_at, c.fetched_at, c.license, c.attribution,
           ST_Y(c.location::geometry)::float8 AS lat,
           ST_X(c.location::geometry)::float8 AS lon,
           ST_AsGeoJSON(c.location::geometry)::jsonb AS geometry,
           ST_XMin(Box3D(c.location::geometry))::float8 AS min_lon,
           ST_YMin(Box3D(c.location::geometry))::float8 AS min_lat,
           ST_XMax(Box3D(c.location::geometry))::float8 AS max_lon,
           ST_YMax(Box3D(c.location::geometry))::float8 AS max_lat
    FROM cell_sites c
    JOIN source_catalog sc ON sc.key = c.source_key
     AND sc.enabled AND sc.license_status = 'approved'
    WHERE c.source_key = 'OPENCELLID' AND c.active";

#[derive(Debug, sqlx::FromRow)]
struct CellSiteRow {
    id: i64,
    source: String,
    external_id: String,
    radio: String,
    mcc: i16,
    mnc: Option<i16>,
    lac: Option<i64>,
    cid: Option<i64>,
    pci_psc: Option<i32>,
    range_m: Option<i32>,
    samples: Option<i32>,
    first_seen_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    fetched_at: DateTime<Utc>,
    license: String,
    attribution: String,
    lat: Option<f64>,
    lon: Option<f64>,
    geometry: Option<Value>,
    min_lon: Option<f64>,
    min_lat: Option<f64>,
    max_lon: Option<f64>,
    max_lat: Option<f64>,
}

impl From<CellSiteRow> for CellSite {
    fn from(row: CellSiteRow) -> Self {
        let bbox = match (row.min_lon, row.min_lat, row.max_lon, row.max_lat) {
            (Some(min_lon), Some(min_lat), Some(max_lon), Some(max_lat)) => {
                Some([min_lon, min_lat, max_lon, max_lat])
            }
            _ => None,
        };

        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            radio: row.radio,
            mcc: row.mcc,
            mnc: row.mnc,
            lac: row.lac,
            cid: row.cid,
            pci_psc: row.pci_psc,
            range_m: row.range_m,
            samples: row.samples,
            first_seen_at: row.first_seen_at,
            updated_at: row.updated_at,
            fetched_at: row.fetched_at,
            precision: PRECISION.to_string(),
            license: row.license,
            attribution: row.attribution,
            lat: row.lat,
            lon: row.lon,
            geometry: row.geometry,
            bbox,
        }
    }
}

fn push_filters(query: &mut QueryBuilder<Postgres>, filters: &CellSiteFilters) {
    query.push(" AND ST_Intersects(c.location, ST_MakeEnvelope(");
    query.push_bind(filters.bbox.min_lon);
    query.push(", ");
    query.push_bind(filters.bbox.min_lat);
    query.push(", ");
    query.push_bind(filters.bbox.max_lon);
    query.push(", ");
    query.push_bind(filters.bbox.max_lat);
    query.push(", 4326)::geography)");

    if let Some(radio) = filters.radio {
        query.push(" AND c.radio = ");
        query.push_bind(radio);
    }
    if let Some(mcc) = filters.mcc {
        query.push(" AND c.mcc = ");
        query.push_bind(mcc);
    }
    if let Some(mnc) = filters.mnc {
        query.push(" AND c.mnc = ");
        query.push_bind(mnc);
    }
}

#[cfg(test)]
mod tests {
    use super::parse_radio;

    #[test]
    fn radios_parse_case_insensitively_and_reject_unknown_values() {
        assert_eq!(parse_radio("lte"), Some("LTE"));
        assert_eq!(parse_radio("GSM"), Some("GSM"));
        assert_eq!(parse_radio("Umts"), Some("UMTS"));
        assert_eq!(parse_radio("NR"), Some("NR"));
        assert_eq!(parse_radio("CDMA"), Some("CDMA"));
        assert_eq!(parse_radio("WIFI"), None);
        assert_eq!(parse_radio(""), None);
    }
}
