//! Phase C14b canonical BTS read queries.
//!
//! `bts_sites`/`bts_site_members` are a derived, current-only layer over UKE
//! `network_sites` permits and OpenCelliD `cell_sites` observations. The read
//! side never trusts the stored `bts_sites.match_state`, `confidence`,
//! `has_*`, cell counts, or licence: every query re-derives them from the
//! members that are visible under the current source gates.
//!
//! Both surfaces are gated on `BTS_MATCH` being enabled and licence-approved.
//! OpenCelliD members are additionally visible only while `OPENCELLID` is
//! enabled and approved, so disabling that source after a matcher run cannot
//! leak stale canonical cell rows. A site with no visible member is omitted
//! entirely. `cell_sites.raw` and the raw `network_sites` payload are never
//! selected, and no query writes a raw or derived table.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::stations::{Bbox, Pagination};
use super::{push_search_contains, push_search_rank_order, query_error, search_term};
use crate::error::ApiError;
use crate::models::{
    BtsCellMember, BtsListResponse, BtsSiteDetail, BtsSiteSummary, BtsSourceLicense, BtsUkeMember,
    GeoPoint,
};

/// The derived source that owns the canonical BTS layer.
pub const SOURCE: &str = "BTS_MATCH";
/// The raw cell observation source whose members are gated independently.
pub const OPENCELLID_SOURCE: &str = "OPENCELLID";

/// The exact OpenCelliD licence required by the source terms.
pub const OPENCELLID_LICENSE: &str = "CC BY-SA 4.0";
/// The exact OpenCelliD attribution required by the source terms.
pub const OPENCELLID_ATTRIBUTION: &str = "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.";
/// UKE licence fallback when a permit row has no `source_license`.
pub const UKE_LICENSE_FALLBACK: &str = "CC BY 4.0";
/// UKE attribution fallback when `source_catalog.attribution` is empty.
pub const UKE_ATTRIBUTION_FALLBACK: &str = "Urząd Komunikacji Elektronicznej";
/// OpenCelliD coordinates are community estimates, never exact tower positions.
pub const CELL_PRECISION: &str = "estimated";

/// Exact expression of `bts_sites_search_trgm_idx` (migration 0056).
const BTS_SEARCH_EXPR: &str =
    "rf_unaccent(lower(coalesce(bs.site_key,'') || ' ' || coalesce(bs.operator_key,'')))";
/// The same expression over the outer `sites` CTE for relevance ordering.
const BTS_RANK_EXPR: &str =
    "rf_unaccent(lower(coalesce(s.site_key,'') || ' ' || coalesce(s.operator_key,'')))";

/// The visible-cell cap for one detail response. The full count is still
/// reported so the UI can say "Pokazano 1000 z N".
pub const MAX_BTS_DETAIL_CELLS: i64 = 1000;

/// The accepted `source` filter values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtsSourceFilter {
    All,
    Uke,
    OpenCellId,
    Matched,
    Ambiguous,
}

/// Filters shared by the list and detail queries. `site_key` is internal to
/// the detail lookup and `bbox` is required by the list route but optional here
/// so both surfaces can share one selector.
#[derive(Debug, Clone)]
pub struct BtsFilters {
    pub bbox: Option<Bbox>,
    pub q: Option<String>,
    pub operator: Option<String>,
    pub network_type: Option<&'static str>,
    pub status: Option<&'static str>,
    pub source: BtsSourceFilter,
    pub site_key: Option<String>,
    /// When true and `q` is set, unified search orders by prefix match,
    /// trigram similarity, then operator name and site_key.
    pub rank_by_relevance: bool,
}

impl Default for BtsFilters {
    fn default() -> Self {
        Self {
            bbox: None,
            q: None,
            operator: None,
            network_type: None,
            status: None,
            source: BtsSourceFilter::All,
            site_key: None,
            rank_by_relevance: false,
        }
    }
}

/// Returns true when `BTS_MATCH` is enabled and licence-approved.
pub async fn bts_source_enabled(pool: &PgPool) -> Result<bool, ApiError> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM source_catalog
             WHERE key = 'BTS_MATCH'
               AND enabled
               AND license_status = 'approved'
         )",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "bts gate",
            "BTS source gate failed",
            "BTS data unavailable",
            error,
        )
    })
}

/// Lists canonical sites inside the bbox ordered by `site_key`.
pub async fn list_bts_sites(
    pool: &PgPool,
    filters: &BtsFilters,
    page: Pagination,
) -> Result<BtsListResponse, ApiError> {
    if !bts_source_enabled(pool).await? {
        return Ok(BtsListResponse {
            items: Vec::new(),
            total: 0,
            limit: page.limit,
            offset: page.offset,
            refreshed_at: None,
            source_enabled: false,
        });
    }

    let rows = fetch_site_rows(pool, filters, Some(page)).await?;
    let total = count_bts_sites(pool, filters).await?;
    let refreshed_at = bts_refreshed_at(pool).await?;

    Ok(BtsListResponse {
        items: rows.into_iter().map(BtsSiteSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
        refreshed_at,
        source_enabled: true,
    })
}

/// Returns one canonical site, or `None` for an unknown, gated, or entirely
/// hidden key. Resolution order is the exact `bts_sites.site_key`, then a
/// stable `bts_site_aliases.alias_key`, then the legacy `cell:{id}` alias
/// through `bts_site_members` when that cell is matched to a visible site. An
/// alias whose target no longer exists is an orphan and resolves to `None`;
/// it never falls through to the legacy lookup.
pub async fn get_bts_site(
    pool: &PgPool,
    site_key: &str,
) -> Result<Option<BtsSiteDetail>, ApiError> {
    if !bts_source_enabled(pool).await? {
        return Ok(None);
    }

    let Some(resolved_key) = resolve_site_key(pool, site_key).await? else {
        return Ok(None);
    };

    let filters = BtsFilters {
        site_key: Some(resolved_key.clone()),
        ..BtsFilters::default()
    };
    let Some(row) = fetch_site_row(pool, &filters).await? else {
        return Ok(None);
    };

    let uke = fetch_uke_members(pool, &resolved_key).await?;
    let cells = fetch_cell_members(pool, &resolved_key).await?;
    let cell_count = cells.first().map_or(0, |cell| cell.full_count);
    let cells_truncated = cell_count > MAX_BTS_DETAIL_CELLS;

    Ok(Some(BtsSiteDetail {
        site: BtsSiteSummary::from(row),
        uke,
        opencellid: cells.into_iter().map(BtsCellMember::from).collect(),
        cell_count,
        cells_truncated,
    }))
}

/// The newest `bts_sites.refreshed_at`, falling back to the matcher's
/// `source_freshness.last_success_at` for a successful run with zero sites.
pub async fn bts_refreshed_at(pool: &PgPool) -> Result<Option<DateTime<Utc>>, ApiError> {
    sqlx::query_scalar(
        "SELECT COALESCE(
             (SELECT max(refreshed_at) FROM bts_sites),
             (SELECT last_success_at FROM source_freshness WHERE source_key = 'BTS_MATCH')
         )",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "bts refreshed_at",
            "BTS refreshed_at query failed",
            "BTS data unavailable",
            error,
        )
    })
}

async fn resolve_site_key(pool: &PgPool, site_key: &str) -> Result<Option<String>, ApiError> {
    let direct: Option<String> =
        sqlx::query_scalar("SELECT site_key FROM bts_sites WHERE site_key = $1")
            .bind(site_key)
            .fetch_optional(pool)
            .await
            .map_err(|error| {
                query_error(
                    "bts detail key",
                    "BTS detail key query failed",
                    "BTS data unavailable",
                    error,
                )
            })?;
    if direct.is_some() {
        return Ok(direct);
    }

    // A stable cluster alias is authoritative when the row exists: an orphan
    // target must yield 404 instead of silently falling through to the legacy
    // `cell:{id}` member lookup, which may point at a different current site.
    let alias: Option<String> =
        sqlx::query_scalar("SELECT site_key FROM bts_site_aliases WHERE alias_key = $1")
            .bind(site_key)
            .fetch_optional(pool)
            .await
            .map_err(|error| {
                query_error(
                    "bts stable alias",
                    "BTS stable alias query failed",
                    "BTS data unavailable",
                    error,
                )
            })?;
    if alias.is_some() {
        return Ok(alias);
    }

    let Some(cell_site_id) = site_key
        .strip_prefix("cell:")
        .and_then(|value| value.parse::<i64>().ok())
    else {
        return Ok(None);
    };

    sqlx::query_scalar(
        "SELECT m.site_key
         FROM bts_site_members m
         JOIN cell_sites c ON c.id = m.cell_site_id AND c.active
         WHERE m.source_key = 'OPENCELLID'
           AND m.cell_site_id = $1
           AND EXISTS (
               SELECT 1 FROM source_catalog sc
               WHERE sc.key = 'OPENCELLID'
                 AND sc.enabled
                 AND sc.license_status = 'approved'
           )
         ORDER BY m.site_key
         LIMIT 1",
    )
    .bind(cell_site_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "bts legacy cell alias",
            "BTS legacy cell alias query failed",
            "BTS data unavailable",
            error,
        )
    })
}

async fn fetch_site_row(
    pool: &PgPool,
    filters: &BtsFilters,
) -> Result<Option<BtsSiteRow>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("");
    push_sites_query(&mut query, filters);
    query.push(" LIMIT 1");

    query
        .build_query_as::<BtsSiteRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "bts detail",
                "BTS detail query failed",
                "BTS data unavailable",
                error,
            )
        })
}

async fn fetch_site_rows(
    pool: &PgPool,
    filters: &BtsFilters,
    page: Option<Pagination>,
) -> Result<Vec<BtsSiteRow>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("");
    push_sites_query(&mut query, filters);
    if filters.rank_by_relevance {
        if let Some(q) = filters.q.as_deref() {
            let term = search_term(q);
            push_search_rank_order(
                &mut query,
                BTS_RANK_EXPR,
                &term,
                "s.operator_name",
                "s.site_key",
            );
        } else {
            query.push(" ORDER BY s.site_key ASC");
        }
    } else {
        query.push(" ORDER BY s.site_key ASC");
    }
    if let Some(page) = page {
        query.push(" LIMIT ");
        query.push_bind(page.limit);
        query.push(" OFFSET ");
        query.push_bind(page.offset);
    }

    query
        .build_query_as::<BtsSiteRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "bts list",
                "BTS list query failed",
                "BTS data unavailable",
                error,
            )
        })
}

async fn count_bts_sites(pool: &PgPool, filters: &BtsFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*) FROM (");
    push_sites_query(&mut query, filters);
    query.push(") counted");

    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "bts count",
                "BTS count query failed",
                "BTS data unavailable",
                error,
            )
        })
}

/// Builds the shared selector. Every row is re-derived from the visible member
/// set: UKE members require the BTS gate, cell members additionally require
/// the OpenCelliD gate, and sites with no visible member disappear.
fn push_sites_query(query: &mut QueryBuilder<Postgres>, filters: &BtsFilters) {
    query.push(
        "WITH visible AS (
             SELECT bs.site_key, bs.operator_key, bs.location_precision,
                    bs.confidence, bs.match_state AS stored_match_state,
                    bs.last_seen_at AS stored_last_seen_at,
                    ST_Y(bs.location::geometry)::float8 AS lat,
                    ST_X(bs.location::geometry)::float8 AS lon,
                    n.id AS network_site_id,
                    n.network_type,
                    n.status::text AS uke_status,
                    n.location_name,
                    n.source_type AS uke_source_type,
                    COALESCE(NULLIF(n.source_license, ''), 'CC BY 4.0') AS uke_license,
                    o.name AS uke_operator_name,
                    c.id AS cell_site_id,
                    c.radio AS cell_radio,
                    (",
    );
    push_search_predicate(query, filters.q.as_deref());
    query.push(
        ") AS search_hit
             FROM bts_sites bs
             JOIN bts_site_members m ON m.site_key = bs.site_key
             LEFT JOIN network_sites n
                    ON n.id = m.network_site_id AND m.source_key = 'UKE'
             LEFT JOIN operators o ON o.id = n.operator_id
             LEFT JOIN cell_sites c
                    ON c.id = m.cell_site_id
                   AND m.source_key = 'OPENCELLID'
                   AND c.active
                   AND EXISTS (
                       SELECT 1 FROM source_catalog opencellid
                       WHERE opencellid.key = 'OPENCELLID'
                         AND opencellid.enabled
                         AND opencellid.license_status = 'approved'
                   )
             WHERE EXISTS (
                       SELECT 1 FROM source_catalog bts
                       WHERE bts.key = 'BTS_MATCH'
                         AND bts.enabled
                         AND bts.license_status = 'approved'
                   )
               AND (n.id IS NOT NULL OR c.id IS NOT NULL)",
    );

    if let Some(bbox) = filters.bbox {
        query.push(" AND ST_Intersects(bs.location, ST_MakeEnvelope(");
        query.push_bind(bbox.min_lon);
        query.push(", ");
        query.push_bind(bbox.min_lat);
        query.push(", ");
        query.push_bind(bbox.max_lon);
        query.push(", ");
        query.push_bind(bbox.max_lat);
        query.push(", 4326)::geography)");
    }
    if let Some(operator) = &filters.operator {
        query.push(" AND bs.operator_key = ");
        query.push_bind(operator.clone());
    }
    if let Some(site_key) = &filters.site_key {
        query.push(" AND bs.site_key = ");
        query.push_bind(site_key.clone());
    }

    // `location` and `location_precision` are not re-derived in v1: only a
    // removed UKE member causes a UKE→cell-only transition (a gated
    // OpenCelliD yields `UKE_ONLY`, not a cell-only site), and that
    // transition can retain the stored UKE point until the next matcher
    // rebuild. That is a documented residual of this wave, not a regression.
    query.push(
        "), grouped AS (
             SELECT v.site_key, v.operator_key, v.location_precision, v.confidence,
                    v.stored_match_state, v.stored_last_seen_at, v.lat, v.lon,
                    (array_agg(v.uke_operator_name ORDER BY v.network_site_id)
                        FILTER (WHERE v.network_site_id IS NOT NULL))[1] AS operator_name,
                    (array_agg(v.location_name ORDER BY v.network_site_id)
                        FILTER (WHERE v.network_site_id IS NOT NULL))[1] AS location_name,
                    (array_agg(v.uke_license ORDER BY v.network_site_id)
                        FILTER (WHERE v.network_site_id IS NOT NULL))[1] AS uke_license,
                    (array_agg(v.uke_source_type ORDER BY v.network_site_id)
                        FILTER (WHERE v.network_site_id IS NOT NULL))[1] AS uke_source_type,
                    count(v.network_site_id) > 0 AS has_uke,
                    count(v.cell_site_id) > 0 AS has_opencellid,
                    count(v.cell_site_id) AS cell_count,
                    count(v.network_site_id) AS permit_count,
                    COALESCE(
                        (
                            SELECT array_agg(DISTINCT tech ORDER BY tech)
                            FROM unnest(
                                COALESCE(
                                    array_agg(v.network_type)
                                        FILTER (WHERE v.network_type IS NOT NULL),
                                    ARRAY[]::text[]
                                )
                                || COALESCE(
                                    array_agg(v.cell_radio)
                                        FILTER (WHERE v.cell_radio IS NOT NULL),
                                    ARRAY[]::text[]
                                )
                            ) AS tech
                        ),
                        ARRAY[]::text[]
                    ) AS network_types,
                    count(*) FILTER (WHERE v.uke_status = 'ACTIVE') > 0 AS has_active,
                    count(*) FILTER (WHERE v.uke_status = 'EXPIRED') > 0 AS has_expired,
                    count(*) FILTER (WHERE v.uke_status = 'CONFIRMED_DEAD') > 0 AS has_dead,
                    COALESCE(bool_or(v.search_hit), false) AS search_hit
             FROM visible v
             GROUP BY v.site_key, v.operator_key, v.location_precision, v.confidence,
                      v.stored_match_state, v.stored_last_seen_at, v.lat, v.lon
         ), sites AS (
             SELECT g.site_key, g.operator_key, g.operator_name,
                    CASE WHEN g.has_uke AND g.has_opencellid THEN 'MATCHED'
                         WHEN g.has_uke THEN 'UKE_ONLY'
                         WHEN g.stored_match_state = 'AMBIGUOUS' THEN 'AMBIGUOUS'
                         ELSE 'OPENCELLID_ONLY' END AS match_state,
                    CASE WHEN g.has_uke AND g.has_opencellid THEN g.confidence
                         WHEN g.has_uke THEN 100::smallint
                         ELSE 0::smallint END AS confidence,
                    g.network_types, g.has_uke, g.has_opencellid,
                    g.cell_count, g.permit_count,
                    CASE WHEN g.has_active THEN 'ACTIVE'
                         WHEN g.has_expired THEN 'EXPIRED'
                         WHEN g.has_dead THEN 'CONFIRMED_DEAD'
                         WHEN g.has_opencellid THEN 'OBSERVED'
                         ELSE 'UNKNOWN' END AS status,
                    g.lat, g.lon, g.location_precision, g.location_name,
                    g.stored_last_seen_at AS last_seen_at,
                    g.uke_license,
                    COALESCE(
                        (SELECT NULLIF(catalog.attribution, '')
                         FROM source_catalog catalog
                         WHERE catalog.key = COALESCE(g.uke_source_type, 'GSM')),
                        'Urząd Komunikacji Elektronicznej'
                    ) AS uke_attribution,
                    g.search_hit
             FROM grouped g
         )
         SELECT s.site_key, s.operator_key, s.operator_name, s.match_state,
                s.confidence, s.network_types, s.has_uke, s.has_opencellid,
                s.cell_count, s.permit_count, s.status, s.lat, s.lon,
                s.location_precision, s.location_name, s.last_seen_at,
                s.uke_license, s.uke_attribution
         FROM sites s
         WHERE TRUE",
    );

    if filters.q.is_some() {
        query.push(" AND s.search_hit");
    }
    if let Some(network_type) = filters.network_type {
        query.push(" AND ");
        query.push_bind(network_type);
        query.push(" = ANY(s.network_types)");
    }
    if filters.bbox.is_some() {
        query.push(" AND s.lat IS NOT NULL AND s.lon IS NOT NULL");
    }
    match filters.source {
        BtsSourceFilter::All => {}
        BtsSourceFilter::Uke => {
            query.push(" AND s.has_uke");
        }
        BtsSourceFilter::OpenCellId => {
            query.push(" AND s.has_opencellid");
        }
        BtsSourceFilter::Matched => {
            query.push(" AND s.match_state = 'MATCHED'");
        }
        BtsSourceFilter::Ambiguous => {
            query.push(" AND s.match_state = 'AMBIGUOUS'");
        }
    }
    if let Some(status) = filters.status {
        query.push(" AND s.status = ");
        query.push_bind(status);
    }
}

fn push_search_predicate(query: &mut QueryBuilder<Postgres>, q: Option<&str>) {
    let Some(q) = q else {
        query.push("false");
        return;
    };
    let term = search_term(q);
    for (index, expr) in [
        BTS_SEARCH_EXPR,
        "rf_unaccent(lower(coalesce(o.name,'')))",
        "rf_unaccent(lower(coalesce(n.site_ref,'')))",
        "rf_unaccent(lower(coalesce(n.permit_number,'')))",
        "rf_unaccent(lower(coalesce(c.external_id,'')))",
        "rf_unaccent(lower(coalesce(c.cid::text,'')))",
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            query.push(" OR ");
        }
        push_search_contains(query, expr, &term);
    }
}

async fn fetch_uke_members(pool: &PgPool, site_key: &str) -> Result<Vec<BtsUkeMember>, ApiError> {
    let rows = sqlx::query_as::<_, BtsUkeMemberRow>(
        "SELECT n.id AS network_site_id, n.permit_number, n.site_ref,
                o.name AS operator_name, n.network_type, n.band_min_hz,
                n.band_max_hz, n.center_hz, n.status::text AS status,
                n.valid_from, n.valid_to,
                ST_Y(n.location::geometry)::float8 AS lat,
                ST_X(n.location::geometry)::float8 AS lon,
                n.location_name, n.teryt_code, n.source_type, n.source_dataset,
                n.source_url, n.source_license, n.retrieved_at
         FROM bts_site_members m
         JOIN network_sites n ON n.id = m.network_site_id AND m.source_key = 'UKE'
         LEFT JOIN operators o ON o.id = n.operator_id
         WHERE m.site_key = $1
         ORDER BY n.permit_number NULLS LAST, n.network_type, n.id",
    )
    .bind(site_key)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "bts detail uke members",
            "BTS detail UKE member query failed",
            "BTS data unavailable",
            error,
        )
    })?;

    Ok(rows.into_iter().map(BtsUkeMember::from).collect())
}

async fn fetch_cell_members(
    pool: &PgPool,
    site_key: &str,
) -> Result<Vec<BtsCellMemberRow>, ApiError> {
    sqlx::query_as::<_, BtsCellMemberRow>(
        "SELECT c.id AS cell_site_id, c.external_id, c.radio, c.mcc, c.mnc,
                c.lac, c.cid, c.pci_psc, c.range_m, c.samples, c.first_seen_at,
                c.updated_at, c.fetched_at, c.license, c.attribution,
                ST_Y(c.location::geometry)::float8 AS lat,
                ST_X(c.location::geometry)::float8 AS lon,
                count(*) OVER () AS full_count
         FROM bts_site_members m
         JOIN cell_sites c ON c.id = m.cell_site_id AND c.active
         WHERE m.site_key = $1
           AND m.source_key = 'OPENCELLID'
           AND EXISTS (
               SELECT 1 FROM source_catalog sc
               WHERE sc.key = 'OPENCELLID'
                 AND sc.enabled
                 AND sc.license_status = 'approved'
           )
         ORDER BY c.id
         LIMIT $2",
    )
    .bind(site_key)
    .bind(MAX_BTS_DETAIL_CELLS)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "bts detail cell members",
            "BTS detail cell member query failed",
            "BTS data unavailable",
            error,
        )
    })
}

#[derive(Debug, sqlx::FromRow)]
struct BtsSiteRow {
    site_key: String,
    operator_key: String,
    operator_name: Option<String>,
    match_state: String,
    confidence: i16,
    network_types: Vec<String>,
    has_uke: bool,
    has_opencellid: bool,
    cell_count: i64,
    permit_count: i64,
    status: String,
    lat: Option<f64>,
    lon: Option<f64>,
    location_precision: String,
    location_name: Option<String>,
    last_seen_at: Option<DateTime<Utc>>,
    uke_license: Option<String>,
    uke_attribution: Option<String>,
}

impl From<BtsSiteRow> for BtsSiteSummary {
    fn from(row: BtsSiteRow) -> Self {
        let location = match (row.lat, row.lon) {
            (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
            _ => None,
        };

        let mut licenses = Vec::with_capacity(2);
        if row.has_uke {
            licenses.push(BtsSourceLicense {
                source: "UKE".to_string(),
                license: row
                    .uke_license
                    .unwrap_or_else(|| UKE_LICENSE_FALLBACK.to_string()),
                attribution: row
                    .uke_attribution
                    .unwrap_or_else(|| UKE_ATTRIBUTION_FALLBACK.to_string()),
            });
        }
        if row.has_opencellid {
            licenses.push(BtsSourceLicense {
                source: OPENCELLID_SOURCE.to_string(),
                license: OPENCELLID_LICENSE.to_string(),
                attribution: OPENCELLID_ATTRIBUTION.to_string(),
            });
        }

        Self {
            site_key: row.site_key,
            operator_key: row.operator_key,
            operator_name: row.operator_name,
            match_state: row.match_state,
            confidence: row.confidence,
            network_types: row.network_types,
            has_uke: row.has_uke,
            has_opencellid: row.has_opencellid,
            cell_count: row.cell_count,
            permit_count: row.permit_count,
            status: row.status,
            location,
            location_precision: row.location_precision,
            location_name: row.location_name,
            last_seen_at: row.last_seen_at,
            licenses,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct BtsUkeMemberRow {
    network_site_id: Uuid,
    permit_number: Option<String>,
    site_ref: Option<String>,
    operator_name: Option<String>,
    network_type: String,
    band_min_hz: Option<i64>,
    band_max_hz: Option<i64>,
    center_hz: Option<i64>,
    status: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    teryt_code: Option<String>,
    source_type: String,
    source_dataset: Option<String>,
    source_url: Option<String>,
    source_license: Option<String>,
    retrieved_at: Option<DateTime<Utc>>,
}

impl From<BtsUkeMemberRow> for BtsUkeMember {
    fn from(row: BtsUkeMemberRow) -> Self {
        let location = match (row.lat, row.lon) {
            (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
            _ => None,
        };

        Self {
            network_site_id: row.network_site_id,
            permit_number: row.permit_number,
            site_ref: row.site_ref,
            operator_name: row.operator_name,
            network_type: row.network_type,
            band_min_hz: row.band_min_hz,
            band_max_hz: row.band_max_hz,
            center_hz: row.center_hz,
            status: row.status,
            valid_from: row.valid_from,
            valid_to: row.valid_to,
            location,
            location_name: row.location_name,
            teryt_code: row.teryt_code,
            source_type: row.source_type,
            source_dataset: row.source_dataset,
            source_url: row.source_url,
            source_license: row.source_license,
            retrieved_at: row.retrieved_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct BtsCellMemberRow {
    cell_site_id: i64,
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
    full_count: i64,
}

impl From<BtsCellMemberRow> for BtsCellMember {
    fn from(row: BtsCellMemberRow) -> Self {
        let location = match (row.lat, row.lon) {
            (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
            _ => None,
        };

        Self {
            cell_site_id: row.cell_site_id,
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
            precision: CELL_PRECISION.to_string(),
            location,
            license: row.license,
            attribution: row.attribution,
        }
    }
}
