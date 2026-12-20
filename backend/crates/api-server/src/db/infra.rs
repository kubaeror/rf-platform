//! Phase C13a RIPE Atlas read queries.
//!
//! Two source-gated surfaces are built from `infra_atlas_probe`:
//!
//! - `/api/infra/v1/sources` lists RIPE Atlas (enabled/approved) and the
//!   approved/enabled PeeringDB catalog entry (no rows yet) with freshness
//!   and current row counts;
//! - `/api/infra/v1/probes` lists active probes, defaulting to connected
//!   probes in Poland, with status/country/bbox/search/pagination filters.
//!
//! Every probe query joins `source_catalog` and requires `enabled` plus
//! `license_status = 'approved'`; a disabled or pending source answers with an
//! empty page, never stale rows. The table is current-only, so `as_of` is
//! rejected by the route. `description` is never selected: the column is
//! reserved worker-never-populated owner text. Null geometry is kept on the
//! list surface and omitted from the MVT layer. No query writes the UKE,
//! C11, C8a, or C12a tables.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::{like_pattern, query_error};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{AtlasProbe, InfraSource, InfraSourcesResponse, Page};

/// The one source this module serves.
pub const SOURCE: &str = "RIPE_ATLAS";

/// The public Atlas probe page linked from every list row and map popup.
pub const EXTERNAL_URL_PREFIX: &str = "https://atlas.ripe.net/probes/";

/// Atlas status filter accepted by `GET /api/infra/v1/probes?status=`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProbeStatus {
    #[default]
    Connected,
    Disconnected,
    Abandoned,
    NeverConnected,
    WrittenOff,
    All,
}

impl ProbeStatus {
    /// The accepted `status` values, in the order shown to clients.
    pub const VALUES: &'static str =
        "connected, disconnected, abandoned, never_connected, written_off, all";

    /// Parses a status value case-insensitively. An empty value is the
    /// caller's default, not a valid status.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "connected" => Some(Self::Connected),
            "disconnected" => Some(Self::Disconnected),
            "abandoned" => Some(Self::Abandoned),
            "never_connected" => Some(Self::NeverConnected),
            "written_off" => Some(Self::WrittenOff),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    /// The lowercase stored `status_name` to match, or `None` for `all`.
    const fn filter_name(self) -> Option<&'static str> {
        match self {
            Self::Connected => Some("connected"),
            Self::Disconnected => Some("disconnected"),
            Self::Abandoned => Some("abandoned"),
            Self::NeverConnected => Some("never connected"),
            Self::WrittenOff => Some("written off"),
            Self::All => None,
        }
    }
}

/// Filters for `GET /api/infra/v1/probes`.
#[derive(Debug, Clone)]
pub struct ProbeFilters {
    pub status: ProbeStatus,
    pub country: String,
    pub bbox: Option<Bbox>,
    pub q: Option<String>,
}

impl Default for ProbeFilters {
    fn default() -> Self {
        Self {
            status: ProbeStatus::default(),
            country: "PL".to_string(),
            bbox: None,
            q: None,
        }
    }
}

/// Lists the two C13a infrastructure sources in display order. Rows come from
/// `source_catalog`, so the UI can show the PeeringDB catalog entry (approved
/// on its AUP basis but without any data rows) without exposing internal
/// consent metadata.
pub async fn list_sources(pool: &PgPool) -> Result<InfraSourcesResponse, ApiError> {
    let rows = sqlx::query_as::<_, InfraSourceRow>(SOURCE_SELECT)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "infra source list",
                "infra source list failed",
                "infrastructure sources unavailable",
                error,
            )
        })?;

    Ok(InfraSourcesResponse {
        sources: rows.into_iter().map(InfraSource::from).collect(),
    })
}

/// Lists current probes ordered by `probe_id` for stable pagination.
pub async fn list_probes(
    pool: &PgPool,
    filters: &ProbeFilters,
    page: Pagination,
) -> Result<Page<AtlasProbe>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(PROBE_COLUMNS);
    push_probe_filters(&mut query, filters);
    query.push(" ORDER BY p.probe_id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<ProbeRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "Atlas probe list",
                "Atlas probe list failed",
                "probe data unavailable",
                error,
            )
        })?;

    let total = probe_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(AtlasProbe::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

async fn probe_count(pool: &PgPool, filters: &ProbeFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*)");
    query.push(PROBE_FROM);
    push_probe_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "Atlas probe count",
                "Atlas probe count failed",
                "probe data unavailable",
                error,
            )
        })
}

const SOURCE_SELECT: &str = "\
    SELECT s.key, s.name, s.license, s.attribution, s.terms_url, s.enabled,
           s.license_status, s.consent_required, s.data_freshness,
           f.last_success_at, f.last_attempt_at,
           COALESCE(f.stale, false)
             OR f.last_success_at IS NULL
             OR f.last_success_at < now() - make_interval(
                  secs => COALESCE(s.stale_after_secs, 86400)::double precision
                ) AS stale,
           CASE WHEN s.key = 'RIPE_ATLAS'
                THEN (SELECT count(*) FROM infra_atlas_probe p WHERE p.active)
                ELSE 0 END AS record_count
    FROM source_catalog s
    LEFT JOIN source_freshness f ON f.source_key = s.key
    WHERE s.key IN ('RIPE_ATLAS', 'PEERINGDB')
    ORDER BY CASE s.key WHEN 'RIPE_ATLAS' THEN 0 ELSE 1 END, s.key";

const PROBE_FROM: &str = "\
    FROM infra_atlas_probe p
    JOIN source_catalog sc ON sc.key = 'RIPE_ATLAS'
     AND sc.enabled AND sc.license_status = 'approved'";

const PROBE_COLUMNS: &str = "\
    SELECT p.probe_id, p.status_id, p.status_name, p.country_code,
           p.asn_v4, p.asn_v6, p.is_anchor, p.is_public, p.tags_json,
           p.prefix_v4, p.prefix_v6, p.first_connected, p.last_connected,
           p.total_uptime, p.precision,
           ST_Y(p.geom)::float8 AS lat,
           ST_X(p.geom)::float8 AS lon,
           ST_AsGeoJSON(p.geom)::jsonb AS geometry,
           ST_XMin(Box3D(p.geom))::float8 AS min_lon,
           ST_YMin(Box3D(p.geom))::float8 AS min_lat,
           ST_XMax(Box3D(p.geom))::float8 AS max_lon,
           ST_YMax(Box3D(p.geom))::float8 AS max_lat,
           COALESCE(sc.license, '') AS license,
           COALESCE(sc.attribution, '') AS attribution
    FROM infra_atlas_probe p
    JOIN source_catalog sc ON sc.key = 'RIPE_ATLAS'
     AND sc.enabled AND sc.license_status = 'approved'";

#[derive(Debug, sqlx::FromRow)]
struct InfraSourceRow {
    key: String,
    name: String,
    license: Option<String>,
    attribution: Option<String>,
    terms_url: Option<String>,
    enabled: bool,
    license_status: String,
    consent_required: bool,
    data_freshness: String,
    last_success_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    stale: bool,
    record_count: i64,
}

impl From<InfraSourceRow> for InfraSource {
    fn from(row: InfraSourceRow) -> Self {
        let data_available =
            row.enabled && row.license_status == "approved" && row.record_count > 0;

        Self {
            key: row.key,
            name: row.name,
            license: row.license,
            attribution: row.attribution,
            terms_url: row.terms_url,
            enabled: row.enabled,
            license_status: row.license_status,
            consent_required: row.consent_required,
            data_freshness: row.data_freshness,
            last_success_at: row.last_success_at,
            last_attempt_at: row.last_attempt_at,
            stale: row.stale,
            record_count: row.record_count,
            data_available,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct ProbeRow {
    probe_id: i64,
    status_id: Option<i16>,
    status_name: Option<String>,
    country_code: Option<String>,
    asn_v4: Option<i64>,
    asn_v6: Option<i64>,
    is_anchor: Option<bool>,
    is_public: Option<bool>,
    tags_json: Option<Value>,
    prefix_v4: Option<String>,
    prefix_v6: Option<String>,
    first_connected: Option<DateTime<Utc>>,
    last_connected: Option<DateTime<Utc>>,
    total_uptime: Option<i64>,
    precision: String,
    lat: Option<f64>,
    lon: Option<f64>,
    geometry: Option<Value>,
    min_lon: Option<f64>,
    min_lat: Option<f64>,
    max_lon: Option<f64>,
    max_lat: Option<f64>,
    license: String,
    attribution: String,
}

impl From<ProbeRow> for AtlasProbe {
    fn from(row: ProbeRow) -> Self {
        let bbox = match (row.min_lon, row.min_lat, row.max_lon, row.max_lat) {
            (Some(min_lon), Some(min_lat), Some(max_lon), Some(max_lat)) => {
                Some([min_lon, min_lat, max_lon, max_lat])
            }
            _ => None,
        };
        let asn = row.asn_v4.or(row.asn_v6);

        Self {
            id: row.probe_id,
            status: row.status_name,
            status_id: row.status_id,
            country_code: row.country_code,
            asn,
            asn_v4: row.asn_v4,
            asn_v6: row.asn_v6,
            is_anchor: row.is_anchor,
            is_public: row.is_public,
            tags: tags_from_json(row.tags_json),
            prefix_v4: row.prefix_v4,
            prefix_v6: row.prefix_v6,
            first_connected: row.first_connected,
            last_connected: row.last_connected,
            total_uptime: row.total_uptime,
            lat: row.lat,
            lon: row.lon,
            precision: row.precision,
            source: SOURCE.to_string(),
            license: row.license,
            attribution: row.attribution,
            external_url: format!("{EXTERNAL_URL_PREFIX}{}/", row.probe_id),
            geometry: row.geometry,
            bbox,
        }
    }
}

/// Extracts public tag names, falling back to a slug. Any other member of a
/// stored tag object is ignored.
fn tags_from_json(value: Option<Value>) -> Vec<String> {
    let Some(Value::Array(tags)) = value else {
        return Vec::new();
    };

    let mut names = Vec::new();
    for tag in tags {
        let Some(tag) = tag.as_object() else {
            continue;
        };
        let name = tag
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let slug = tag
            .get("slug")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let Some(name) = name.or(slug) else {
            continue;
        };
        if !names
            .iter()
            .any(|existing: &String| existing.as_str() == name)
        {
            names.push(name.to_string());
        }
    }

    names
}

fn push_probe_filters(query: &mut QueryBuilder<Postgres>, filters: &ProbeFilters) {
    query.push(" WHERE p.active");

    if let Some(status) = filters.status.filter_name() {
        query.push(" AND lower(p.status_name) = ");
        query.push_bind(status);
    }

    query.push(" AND p.country_code::text = ");
    query.push_bind(filters.country.as_str());

    if let Some(bbox) = filters.bbox {
        query.push(" AND ST_Intersects(p.geom, ST_MakeEnvelope(");
        query.push_bind(bbox.min_lon);
        query.push(", ");
        query.push_bind(bbox.min_lat);
        query.push(", ");
        query.push_bind(bbox.max_lon);
        query.push(", ");
        query.push_bind(bbox.max_lat);
        query.push(", 4326))");
    }

    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (p.probe_id::text ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR COALESCE(p.asn_v4::text, '') ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR COALESCE(p.asn_v6::text, '') ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR COALESCE(p.prefix_v4, '') ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR COALESCE(p.prefix_v6, '') ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR EXISTS (");
        query.push(
            "SELECT 1 FROM jsonb_array_elements(COALESCE(p.tags_json, '[]'::jsonb)) AS tag \
             WHERE COALESCE(tag->>'name', '') ILIKE ",
        );
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR COALESCE(tag->>'slug', '') ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'))");
    }
}

#[cfg(test)]
mod tests {
    use super::ProbeStatus;

    #[test]
    fn extended_probe_statuses_parse_and_filter() {
        assert_eq!(
            ProbeStatus::from_str("never_connected"),
            Some(ProbeStatus::NeverConnected)
        );
        assert_eq!(
            ProbeStatus::from_str("written_off"),
            Some(ProbeStatus::WrittenOff)
        );
        assert_eq!(
            ProbeStatus::NeverConnected.filter_name(),
            Some("never connected")
        );
        assert_eq!(ProbeStatus::WrittenOff.filter_name(), Some("written off"));
        assert_eq!(ProbeStatus::All.filter_name(), None);
        assert_eq!(ProbeStatus::from_str("bogus"), None);
    }
}
