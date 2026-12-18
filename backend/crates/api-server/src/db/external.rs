//! Phase B external-data read queries.
//!
//! These tables are populated by the UKE open-data workers and are separate
//! from the regulatory `stations` / `network_sites` tables. The `raw` JSON
//! columns are internal and are never selected here.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::{like_pattern, push_search_contains, push_search_rank_order, query_error, search_term};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    BroadbandSite, Equipment, EquipmentDetail, EquipmentStation, ExternalOperator, ExternalSite,
    NumberingPlan, Page,
};

/// The numbering categories accepted by the database check constraint and by
/// `GET /api/v1/numbering-plans?category=`.
pub const NUMBERING_CATEGORIES: [&str; 14] = [
    "PSTN", "PLMN", "MNC", "NDSI", "AUS", "HESC", "NDIN", "NDS", "ISPC", "NSPC", "VOIP", "NRNP",
    "M2M", "ORVC",
];

/// Operator statuses written by the telecom-register worker.
pub const OPERATOR_STATUSES: [&str; 2] = ["active", "removed"];

/// Source-catalog keys for the UKE open-data registers.
pub const TELECOM_OPERATORS_SOURCE: &str = "UKE_TELECOM_OPERATORS";
pub const EQUIPMENT_SOURCE: &str = "UKE_UNLICENSED_EQUIPMENT";

/// A detail response never returns more than this many station conditions.
const EQUIPMENT_STATION_LIMIT: i64 = 500;

const SITE_COLUMNS: &str = "\
    SELECT id, source, external_id, category, name, operator, \
           ST_Y(location::geometry)::float8 AS lat, \
           ST_X(location::geometry)::float8 AS lon, \
           tags, license, attribution, confidence, fetched_at \
    FROM external_sites";

const OPERATOR_COLUMNS: &str = "\
    SELECT id, source, external_id, name, nip, legal_form, region, status, \
           services, networks, website, entry_date, removal_date, license, \
           attribution, confidence, fetched_at \
    FROM external_operators";

const EQUIPMENT_COLUMNS: &str = "\
    SELECT id, source, external_id, entity_name, entity_address, legal_form, \
           status, decision_text, application_no, entry_date, \
           planned_use_start_date, station_count, license, attribution, \
           confidence, fetched_at \
    FROM external_equipment";

/// Exact expressions of `external_operators_search_trgm_idx` and
/// `external_equipment_search_trgm_idx` (migration 0056).
const OPERATOR_SEARCH_EXPR: &str =
    "rf_unaccent(lower(coalesce(name,'') || ' ' || coalesce(nip,'')))";
const EQUIPMENT_SEARCH_EXPR: &str =
    "rf_unaccent(lower(coalesce(entity_name,'') || ' ' || coalesce(external_id,'')))";

const EQUIPMENT_STATION_COLUMNS: &str = "\
    SELECT id, station_id, station_name, city, street, house_no, system_type, \
           cell_type, erp::float8 AS erp, latitude, longitude, frequency_specs, \
           equipment \
    FROM external_equipment_stations \
    WHERE equipment_id = ";

const BROADBAND_COLUMNS: &str = "\
    SELECT id, source, external_id, operator_id, operator_name, name, \
           node_type, voivodeship, county, municipality, city, street, house_no, \
           postal_code, \
           ST_Y(location::geometry)::float8 AS lat, \
           ST_X(location::geometry)::float8 AS lon, \
           snapshot_date, license, attribution, confidence \
    FROM broadband_sites";

const NUMBERING_COLUMNS: &str = "\
    SELECT id, source, external_id, category, number_raw, number_prefix, \
           number_pattern, number_kind, provider_id, provider_name, zone_ab, \
           zone_name, zone_symbol, numbering_area, number_type, service_code, \
           service_description, service_entity, network, location, date_added, \
           date_deleted, modified_at, license, attribution, confidence \
    FROM numbering_plans";

/// Filters for the external-site list.
#[derive(Debug, Clone, Default)]
pub struct ExternalSiteFilters {
    pub source: Option<String>,
    pub category: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<Bbox>,
}

/// Filters for the telecom-operator list.
#[derive(Debug, Clone, Default)]
pub struct ExternalOperatorFilters {
    pub source: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub nip: Option<String>,
    /// When true, only rows whose `source_catalog` entry is enabled and
    /// licence-approved are returned. Opt-in for unified search; the existing
    /// list route keeps its legacy behavior.
    pub source_gated: bool,
    /// When true and `q` is set, unified search orders by prefix match,
    /// trigram similarity, then name/entity name and id.
    pub rank_by_relevance: bool,
}

/// Filters for the unlicensed-equipment list.
#[derive(Debug, Clone, Default)]
pub struct EquipmentFilters {
    pub source: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    /// When true, only rows whose `source_catalog` entry is enabled and
    /// licence-approved are returned. Opt-in for unified search; the existing
    /// list route keeps its legacy behavior.
    pub source_gated: bool,
    /// When true and `q` is set, unified search orders by prefix match,
    /// trigram similarity, then name/entity name and id.
    pub rank_by_relevance: bool,
}

/// Filters for the broadband-archive list.
#[derive(Debug, Clone, Default)]
pub struct BroadbandSiteFilters {
    pub source: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<Bbox>,
}

/// Filters for the numbering-plan list.
#[derive(Debug, Clone, Default)]
pub struct NumberingPlanFilters {
    pub category: Option<String>,
    pub provider: Option<String>,
    pub zone: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct ExternalSiteRow {
    id: Uuid,
    source: String,
    external_id: String,
    category: String,
    name: Option<String>,
    operator: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    tags: serde_json::Value,
    license: Option<String>,
    attribution: Option<String>,
    confidence: String,
    fetched_at: DateTime<Utc>,
}

impl From<ExternalSiteRow> for ExternalSite {
    fn from(row: ExternalSiteRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            category: row.category,
            name: row.name,
            operator: row.operator,
            lat: row.lat,
            lon: row.lon,
            tags: row.tags,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
            fetched_at: row.fetched_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct ExternalOperatorRow {
    id: Uuid,
    source: String,
    external_id: String,
    name: String,
    nip: Option<String>,
    legal_form: Option<String>,
    region: Option<String>,
    status: Option<String>,
    services: Option<serde_json::Value>,
    networks: Option<serde_json::Value>,
    website: Option<String>,
    entry_date: Option<NaiveDate>,
    removal_date: Option<NaiveDate>,
    license: Option<String>,
    attribution: Option<String>,
    confidence: Option<String>,
    fetched_at: DateTime<Utc>,
}

impl From<ExternalOperatorRow> for ExternalOperator {
    fn from(row: ExternalOperatorRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            name: row.name,
            nip: row.nip,
            legal_form: row.legal_form,
            region: row.region,
            status: row.status,
            services: row.services,
            networks: row.networks,
            website: row.website,
            entry_date: row.entry_date,
            removal_date: row.removal_date,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
            fetched_at: row.fetched_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct EquipmentRow {
    id: Uuid,
    source: String,
    external_id: String,
    entity_name: String,
    entity_address: Option<String>,
    legal_form: Option<String>,
    status: Option<String>,
    decision_text: Option<String>,
    application_no: Option<String>,
    entry_date: Option<NaiveDate>,
    planned_use_start_date: Option<NaiveDate>,
    station_count: i32,
    license: Option<String>,
    attribution: Option<String>,
    confidence: String,
    fetched_at: DateTime<Utc>,
}

impl From<EquipmentRow> for Equipment {
    fn from(row: EquipmentRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            entity_name: row.entity_name,
            entity_address: row.entity_address,
            legal_form: row.legal_form,
            status: row.status,
            decision_text: row.decision_text,
            application_no: row.application_no,
            entry_date: row.entry_date,
            planned_use_start_date: row.planned_use_start_date,
            station_count: row.station_count,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
            fetched_at: row.fetched_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct EquipmentStationRow {
    id: i64,
    station_id: Option<String>,
    station_name: Option<String>,
    city: Option<String>,
    street: Option<String>,
    house_no: Option<String>,
    system_type: Option<String>,
    cell_type: Option<String>,
    erp: Option<f64>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    frequency_specs: serde_json::Value,
    equipment: serde_json::Value,
}

impl From<EquipmentStationRow> for EquipmentStation {
    fn from(row: EquipmentStationRow) -> Self {
        Self {
            id: row.id,
            station_id: row.station_id,
            station_name: row.station_name,
            city: row.city,
            street: row.street,
            house_no: row.house_no,
            system_type: row.system_type,
            cell_type: row.cell_type,
            erp: row.erp,
            latitude: row.latitude,
            longitude: row.longitude,
            frequency_specs: row.frequency_specs,
            equipment: row.equipment,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct BroadbandSiteRow {
    id: i64,
    source: String,
    external_id: String,
    operator_id: Option<String>,
    operator_name: Option<String>,
    name: Option<String>,
    node_type: Option<String>,
    voivodeship: Option<String>,
    county: Option<String>,
    municipality: Option<String>,
    city: Option<String>,
    street: Option<String>,
    house_no: Option<String>,
    postal_code: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    snapshot_date: NaiveDate,
    license: Option<String>,
    attribution: Option<String>,
    confidence: String,
}

impl From<BroadbandSiteRow> for BroadbandSite {
    fn from(row: BroadbandSiteRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            operator_id: row.operator_id,
            operator_name: row.operator_name,
            name: row.name,
            node_type: row.node_type,
            voivodeship: row.voivodeship,
            county: row.county,
            municipality: row.municipality,
            city: row.city,
            street: row.street,
            house_no: row.house_no,
            postal_code: row.postal_code,
            lat: row.lat,
            lon: row.lon,
            snapshot_date: row.snapshot_date,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct NumberingPlanRow {
    id: i64,
    source: String,
    external_id: String,
    category: String,
    number_raw: String,
    number_prefix: Option<String>,
    number_pattern: Option<String>,
    number_kind: Option<String>,
    provider_id: Option<String>,
    provider_name: Option<String>,
    zone_ab: Option<String>,
    zone_name: Option<String>,
    zone_symbol: Option<String>,
    numbering_area: Option<String>,
    number_type: Option<String>,
    service_code: Option<String>,
    service_description: Option<String>,
    service_entity: Option<String>,
    network: Option<String>,
    location: Option<String>,
    date_added: Option<NaiveDate>,
    date_deleted: Option<NaiveDate>,
    modified_at: Option<NaiveDate>,
    license: Option<String>,
    attribution: Option<String>,
    confidence: String,
}

impl From<NumberingPlanRow> for NumberingPlan {
    fn from(row: NumberingPlanRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            category: row.category,
            number_raw: row.number_raw,
            number_prefix: row.number_prefix,
            number_pattern: row.number_pattern,
            number_kind: row.number_kind,
            provider_id: row.provider_id,
            provider_name: row.provider_name,
            zone_ab: row.zone_ab,
            zone_name: row.zone_name,
            zone_symbol: row.zone_symbol,
            numbering_area: row.numbering_area,
            number_type: row.number_type,
            service_code: row.service_code,
            service_description: row.service_description,
            service_entity: row.service_entity,
            network: row.network,
            location: row.location,
            date_added: row.date_added,
            date_deleted: row.date_deleted,
            modified_at: row.modified_at,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
        }
    }
}

/// List external sites, ordered by id.
pub async fn list_external_sites(
    pool: &PgPool,
    filters: &ExternalSiteFilters,
    page: Pagination,
) -> Result<Page<ExternalSite>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(SITE_COLUMNS);
    query.push(" WHERE TRUE");
    push_site_filters(&mut query, filters);
    query.push(" ORDER BY id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<ExternalSiteRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "external site list",
                "external site list failed",
                "external sites unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM external_sites");
    count.push(" WHERE TRUE");
    push_site_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "external site count",
                "external site count failed",
                "external sites unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(ExternalSite::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// List telecom operators, ordered by id.
pub async fn list_external_operators(
    pool: &PgPool,
    filters: &ExternalOperatorFilters,
    page: Pagination,
) -> Result<Page<ExternalOperator>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(OPERATOR_COLUMNS);
    query.push(" WHERE TRUE");
    push_operator_filters(&mut query, filters);
    if filters.rank_by_relevance {
        if let Some(q) = filters.q.as_deref() {
            let term = search_term(q);
            push_search_rank_order(&mut query, OPERATOR_SEARCH_EXPR, &term, "name", "id");
        } else {
            query.push(" ORDER BY id ASC");
        }
    } else {
        query.push(" ORDER BY id ASC");
    }
    query.push(" LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<ExternalOperatorRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "external operator list",
                "external operator list failed",
                "external operators unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM external_operators");
    count.push(" WHERE TRUE");
    push_operator_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "external operator count",
                "external operator count failed",
                "external operators unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(ExternalOperator::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// List unlicensed-equipment entries, ordered by id.
pub async fn list_equipment(
    pool: &PgPool,
    filters: &EquipmentFilters,
    page: Pagination,
) -> Result<Page<Equipment>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(EQUIPMENT_COLUMNS);
    query.push(" WHERE TRUE");
    push_equipment_filters(&mut query, filters);
    if filters.rank_by_relevance {
        if let Some(q) = filters.q.as_deref() {
            let term = search_term(q);
            push_search_rank_order(
                &mut query,
                EQUIPMENT_SEARCH_EXPR,
                &term,
                "entity_name",
                "id",
            );
        } else {
            query.push(" ORDER BY id ASC");
        }
    } else {
        query.push(" ORDER BY id ASC");
    }
    query.push(" LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<EquipmentRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "equipment list",
                "equipment list failed",
                "equipment unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM external_equipment");
    count.push(" WHERE TRUE");
    push_equipment_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "equipment count",
                "equipment count failed",
                "equipment unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(Equipment::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetch one equipment entry with at most 500 station conditions.
///
/// Returns `None` for an unknown id.
pub async fn get_equipment(pool: &PgPool, id: Uuid) -> Result<Option<EquipmentDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(EQUIPMENT_COLUMNS);
    query.push(" WHERE id = ");
    query.push_bind(id);

    let equipment = query
        .build_query_as::<EquipmentRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "equipment detail",
                "equipment detail failed",
                "equipment unavailable",
                error,
            )
        })?;

    let Some(equipment) = equipment else {
        return Ok(None);
    };

    let mut stations_query = QueryBuilder::<Postgres>::new(EQUIPMENT_STATION_COLUMNS);
    stations_query.push_bind(id);
    stations_query.push(" ORDER BY id ASC LIMIT ");
    stations_query.push_bind(EQUIPMENT_STATION_LIMIT);

    let stations = stations_query
        .build_query_as::<EquipmentStationRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "equipment stations",
                "equipment station list failed",
                "equipment unavailable",
                error,
            )
        })?;

    Ok(Some(EquipmentDetail {
        equipment: equipment.into(),
        stations: stations.into_iter().map(EquipmentStation::from).collect(),
    }))
}

/// List SIIS 2020 broadband archive nodes, ordered by id.
pub async fn list_broadband_sites(
    pool: &PgPool,
    filters: &BroadbandSiteFilters,
    page: Pagination,
) -> Result<Page<BroadbandSite>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(BROADBAND_COLUMNS);
    query.push(" WHERE TRUE");
    push_broadband_filters(&mut query, filters);
    query.push(" ORDER BY id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<BroadbandSiteRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "broadband site list",
                "broadband site list failed",
                "broadband sites unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM broadband_sites");
    count.push(" WHERE TRUE");
    push_broadband_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "broadband site count",
                "broadband site count failed",
                "broadband sites unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(BroadbandSite::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// List numbering plans, ordered by id.
pub async fn list_numbering_plans(
    pool: &PgPool,
    filters: &NumberingPlanFilters,
    page: Pagination,
) -> Result<Page<NumberingPlan>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(NUMBERING_COLUMNS);
    query.push(" WHERE TRUE");
    push_numbering_filters(&mut query, filters);
    query.push(" ORDER BY id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<NumberingPlanRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "numbering plan list",
                "numbering plan list failed",
                "numbering plans unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM numbering_plans");
    count.push(" WHERE TRUE");
    push_numbering_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "numbering plan count",
                "numbering plan count failed",
                "numbering plans unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(NumberingPlan::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

fn push_site_filters(query: &mut QueryBuilder<Postgres>, filters: &ExternalSiteFilters) {
    if let Some(source) = &filters.source {
        query.push(" AND source = ");
        query.push_bind(source);
    }
    if let Some(category) = &filters.category {
        query.push(" AND category = ");
        query.push_bind(category);
    }
    if let Some(bbox) = filters.bbox {
        push_bbox(query, bbox);
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR operator ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

fn push_operator_filters(query: &mut QueryBuilder<Postgres>, filters: &ExternalOperatorFilters) {
    if filters.source_gated {
        query.push(
            " AND EXISTS ( \
                 SELECT 1 FROM source_catalog sc \
                 WHERE sc.key = source AND sc.enabled AND sc.license_status = 'approved' \
             )",
        );
    }
    if let Some(source) = &filters.source {
        query.push(" AND source = ");
        query.push_bind(source);
    }
    if let Some(status) = &filters.status {
        query.push(" AND status = ");
        query.push_bind(status);
    }
    if let Some(nip) = &filters.nip {
        query.push(" AND nip = ");
        query.push_bind(nip);
    }
    if let Some(q) = filters.q.as_deref() {
        let term = search_term(q);
        query.push(" AND ");
        push_search_contains(query, OPERATOR_SEARCH_EXPR, &term);
    }
}

fn push_equipment_filters(query: &mut QueryBuilder<Postgres>, filters: &EquipmentFilters) {
    if filters.source_gated {
        query.push(
            " AND EXISTS ( \
                 SELECT 1 FROM source_catalog sc \
                 WHERE sc.key = source AND sc.enabled AND sc.license_status = 'approved' \
             )",
        );
    }
    if let Some(source) = &filters.source {
        query.push(" AND source = ");
        query.push_bind(source);
    }
    if let Some(status) = &filters.status {
        query.push(" AND status = ");
        query.push_bind(status);
    }
    if let Some(q) = filters.q.as_deref() {
        let term = search_term(q);
        query.push(" AND ");
        push_search_contains(query, EQUIPMENT_SEARCH_EXPR, &term);
    }
}

fn push_broadband_filters(query: &mut QueryBuilder<Postgres>, filters: &BroadbandSiteFilters) {
    if let Some(source) = &filters.source {
        query.push(" AND source = ");
        query.push_bind(source);
    }
    if let Some(bbox) = filters.bbox {
        push_bbox(query, bbox);
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR operator_name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

fn push_numbering_filters(query: &mut QueryBuilder<Postgres>, filters: &NumberingPlanFilters) {
    if let Some(category) = &filters.category {
        query.push(" AND category = ");
        query.push_bind(category);
    }
    if let Some(pattern) = filters.provider.as_deref().map(like_pattern) {
        query.push(" AND (provider_id ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR provider_name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
    if let Some(pattern) = filters.zone.as_deref().map(like_pattern) {
        query.push(" AND (zone_ab ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR zone_name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (number_raw ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR provider_name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

/// Appends a planar bbox predicate on a `geography(Point, 4326)` column.
///
/// Null locations never satisfy `ST_Intersects`, so they are excluded.
fn push_bbox(query: &mut QueryBuilder<Postgres>, bbox: Bbox) {
    query.push(
        " AND location IS NOT NULL AND ST_Intersects(location::geometry, \
         ST_MakeEnvelope(",
    );
    query.push_bind(bbox.min_lon);
    query.push(", ");
    query.push_bind(bbox.min_lat);
    query.push(", ");
    query.push_bind(bbox.max_lon);
    query.push(", ");
    query.push_bind(bbox.max_lat);
    query.push(", 4326))");
}
