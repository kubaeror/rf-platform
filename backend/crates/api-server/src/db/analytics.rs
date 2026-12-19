//! Phase D1 coverage analytics and Wave 2 coverage trends.
//!
//! A read-only, current-state aggregate over the UKE `stations` and
//! `station_channels` tables plus the enabled/approved worker freshness view,
//! extended with optional station/channel filters and a monthly historical
//! trend series from the state-history mirrors. It never reads `raw`, never
//! joins an external layer, and adds no migration.
//!
//! Active means `stations.status = 'ACTIVE'` and, for channels, an
//! `station_channels.status = 'ACTIVE'` row under such a station. Regions are a
//! static 16-entry TERYT map (never `admin_boundaries`) plus one final
//! “Nieprzypisane” row; an unknown or null code joins that row instead of being
//! dropped. Frequency boundaries belong to the upper band.
//!
//! Coverage filters share one CTE pair (`active_stations`/`active_channels`):
//! `source`, `region`, and `operator` restrict stations; `band` restricts
//! channels to the band and stations to those with at least one active channel
//! in it. `region` accepts a 2-digit voivodeship or 4-digit county TERYT prefix
//! matched with `left(teryt_code, length(code))`. Every aggregate runs over the
//! filtered set while worker freshness stays global. Trends select the latest
//! snapshot date in each of the newest `months` months present in
//! `station_state_history` and count active stations, geolocated stations, and
//! active channels under active stations on that exact date. The choropleth
//! query joins the same filtered region stats to level-1 `admin_boundaries`
//! (simplified GeoJSON, at most 16 features) or level-2 county boundaries
//! (4-digit TERYT prefix, `0.03` simplification, at most 400 features).

use std::collections::HashMap;

use chrono::Utc;
use sqlx::PgPool;
use sqlx::postgres::{PgArguments, PgRow, Postgres};

use super::query_error;
use crate::error::ApiError;
use crate::models::{
    BandCoverage, CoverageResponse, CoverageTotals, CoverageTrendPoint, CoverageTrendsResponse,
    OperatorCoverage, QualityCoverage, RegionChoroplethFeature, RegionChoroplethResponse,
    RegionCoverage, SourceCoverage, SourceFreshness,
};

/// Fallback stale threshold when both the runtime and catalog columns are NULL.
pub const STALE_AFTER_FALLBACK_SECS: i64 = 2_592_000;

/// The fixed band order shown to clients.
pub const BANDS: [&str; 5] = ["HF", "VHF", "UHF", "SHF", "EHF"];

/// The static TERYT voivodeship map. `admin_boundaries` is never required.
pub const TERYT_VOIVODESHIPS: [(&str, &str); 16] = [
    ("02", "dolnośląskie"),
    ("04", "kujawsko-pomorskie"),
    ("06", "lubelskie"),
    ("08", "lubuskie"),
    ("10", "łódzkie"),
    ("12", "małopolskie"),
    ("14", "mazowieckie"),
    ("16", "opolskie"),
    ("18", "podkarpackie"),
    ("20", "podlaskie"),
    ("22", "pomorskie"),
    ("24", "śląskie"),
    ("26", "świętokrzyskie"),
    ("28", "warmińsko-mazurskie"),
    ("30", "wielkopolskie"),
    ("32", "zachodniopomorskie"),
];

/// The label of the final region row for a null or unknown TERYT code.
pub const UNASSIGNED_REGION: &str = "Nieprzypisane";

/// The display label of stations without an assigned operator.
pub const UNASSIGNED_OPERATOR: &str = "Nieprzypisane";

/// Region predicate parsed by the route and bound into the shared coverage CTE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegionFilter {
    /// Exact two-digit voivodeship or four-digit county TERYT prefix.
    Code(String),
    /// Stations that fall into the final “Nieprzypisane” bucket.
    Unassigned,
}

/// Optional filters accepted by the coverage snapshot query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoverageFilters {
    pub band: Option<String>,
    pub region: Option<RegionFilter>,
    /// Exact operator label already normalized (`none` becomes
    /// `Nieprzypisane`).
    pub operator: Option<String>,
    pub source: Option<String>,
}

impl CoverageFilters {
    /// True when no optional predicate is set, keeping the legacy snapshot.
    pub fn is_empty(&self) -> bool {
        self.band.is_none()
            && self.region.is_none()
            && self.operator.is_none()
            && self.source.is_none()
    }
}

/// Shared filtered CTE pair.
///
/// Binds: `$1` band, `$2` source, `$3` two- or four-digit region code, `$4`
/// region unassigned flag, `$5` exact operator label. With all binds NULL/false
/// the CTE pair is semantically identical to the original unfiltered query:
/// `active_stations` is every active station and `active_channels` is every
/// active channel under an active station.
const COVERAGE_CTE: &str = "\
    WITH band_channels AS ( \
        SELECT c.id, c.station_id, c.freq_tx_hz \
        FROM station_channels c \
        JOIN stations s ON s.id = c.station_id AND s.status = 'ACTIVE' \
        WHERE c.status = 'ACTIVE' \
          AND ($1::text IS NULL OR (CASE \
               WHEN c.freq_tx_hz < 30_000_000 THEN 'HF' \
               WHEN c.freq_tx_hz < 300_000_000 THEN 'VHF' \
               WHEN c.freq_tx_hz < 3_000_000_000 THEN 'UHF' \
               WHEN c.freq_tx_hz < 30_000_000_000 THEN 'SHF' \
               ELSE 'EHF' END) = $1) \
    ), active_stations AS ( \
        SELECT s.id, s.source_type, s.location, s.operator_id, s.teryt_code, \
               s.data_quality, \
               COALESCE(o.name, 'Nieprzypisane') AS operator_name \
        FROM stations s \
        LEFT JOIN operators o ON o.id = s.operator_id \
        WHERE s.status = 'ACTIVE' \
          AND ($2::text IS NULL OR s.source_type = $2) \
          AND ( \
              ($3::text IS NULL AND NOT $4::boolean) \
              OR ($3::text IS NOT NULL AND left(s.teryt_code, length($3::text)) = $3) \
              OR ($4::boolean AND (left(s.teryt_code, 2) IS NULL OR left(s.teryt_code, 2) NOT IN ( \
                  '02', '04', '06', '08', '10', '12', '14', '16', \
                  '18', '20', '22', '24', '26', '28', '30', '32'))) \
          ) \
          AND ($5::text IS NULL OR COALESCE(o.name, 'Nieprzypisane') = $5) \
          AND ($1::text IS NULL OR EXISTS ( \
              SELECT 1 FROM band_channels bc WHERE bc.station_id = s.id \
          )) \
    ), active_channels AS ( \
        SELECT bc.id, bc.station_id, bc.freq_tx_hz \
        FROM band_channels bc \
        JOIN active_stations s ON s.id = bc.station_id \
    ) \
";

const TOTALS_SQL: &str = "\
    SELECT \
        (SELECT count(*) FROM active_stations) AS stations, \
        (SELECT count(*) FROM active_stations \
         WHERE location IS NOT NULL) AS geolocated, \
        (SELECT count(*) FROM active_channels) AS channels, \
        (SELECT count(DISTINCT operator_id) FROM active_stations \
         WHERE operator_id IS NOT NULL) AS operators, \
        (SELECT count(DISTINCT source_type) FROM active_stations) AS sources";

/// Active station/channel counts per UKE source type, ungated.
const SOURCES_SQL: &str = "\
    SELECT s.source_type AS source, count(DISTINCT s.id) AS stations, \
           count(DISTINCT s.id) FILTER (WHERE s.location IS NOT NULL) AS geolocated, \
           count(ac.id) AS channels \
    FROM active_stations s \
    LEFT JOIN active_channels ac ON ac.station_id = s.id \
    GROUP BY s.source_type \
    ORDER BY s.source_type";

/// Active channel counts per band. Boundaries land in the upper band.
const BANDS_SQL: &str = "\
    SELECT CASE \
               WHEN freq_tx_hz < 30_000_000 THEN 'HF' \
               WHEN freq_tx_hz < 300_000_000 THEN 'VHF' \
               WHEN freq_tx_hz < 3_000_000_000 THEN 'UHF' \
               WHEN freq_tx_hz < 30_000_000_000 THEN 'SHF' \
               ELSE 'EHF' \
           END AS band, \
           count(DISTINCT station_id) AS stations, \
           count(*) AS channels \
    FROM active_channels \
    GROUP BY 1";

/// Top 20 operators by active stations, with a non-null “Nieprzypisane” row.
const OPERATORS_SQL: &str = "\
    SELECT s.operator_name AS operator, \
           count(DISTINCT s.id) AS stations, \
           COALESCE(count(ac.id), 0)::bigint AS channels \
    FROM active_stations s \
    LEFT JOIN active_channels ac ON ac.station_id = s.id \
    GROUP BY s.operator_name \
    ORDER BY stations DESC, operator ASC \
    LIMIT 20";

/// Active stations grouped by the first two digits of TERYT.
const REGIONS_SQL: &str = "\
    SELECT left(teryt_code, 2) AS code, \
           count(*) AS stations, \
           count(*) FILTER (WHERE location IS NOT NULL) AS geolocated \
    FROM active_stations \
    GROUP BY left(teryt_code, 2)";

const QUALITY_SQL: &str = "\
    SELECT \
        (SELECT count(*) FROM active_stations \
         WHERE location IS NULL) AS missing_location, \
        (SELECT count(*) FROM active_stations \
         WHERE operator_id IS NULL) AS missing_operator, \
        (SELECT count(*) FROM active_stations \
         WHERE data_quality = 'UNKNOWN') AS unknown_quality";

/// Enabled/approved sources that an actual worker writer has attempted.
///
/// The seeded core UKE freshness rows have `last_attempt_at = NULL` and stay
/// on `/admin/data-status`; they are not worker sources here. Staleness uses
/// the runtime threshold, then the catalog threshold, then 30 days; no success
/// at all is stale. Freshness stays global regardless of coverage filters.
const FRESHNESS_SQL: &str = "\
    SELECT f.source_key AS source, f.data_freshness, f.last_success_at, \
           (f.last_success_at IS NULL OR f.last_success_at < now() - make_interval( \
               secs => COALESCE(f.stale_after_secs, sc.stale_after_secs, \
                                $1)::double precision)) AS stale \
    FROM source_freshness f \
    JOIN source_catalog sc ON sc.key = f.source_key \
    WHERE sc.enabled AND sc.license_status = 'approved' \
      AND f.last_attempt_at IS NOT NULL \
    ORDER BY f.source_key";

/// Choropleth query over the shared filtered coverage CTE plus level-1
/// administrative boundaries.
///
/// The suffix starts with a comma so it extends `COVERAGE_CTE`. Every
/// level-1 boundary is kept (regions with zero filtered stations are still
/// part of the map with zero stats); regions without a boundary are omitted,
/// and “Nieprzypisane” never matches a boundary. `left(teryt_code, 2)` accepts
/// both two-digit and full TERYT boundary codes, `DISTINCT ON` keeps one
/// boundary per voivodeship, and `LIMIT 16` bounds the response. Geometry is
/// simplified before 5-decimal GeoJSON serialization.
const REGION_CHOROPLETH_SQL: &str = "\
    , region_stats AS ( \
        SELECT left(s.teryt_code, 2) AS code, \
               count(DISTINCT s.id) AS stations, \
               count(DISTINCT s.id) FILTER (WHERE s.location IS NOT NULL) AS geolocated, \
               count(ac.id) AS channels \
        FROM active_stations s \
        LEFT JOIN active_channels ac ON ac.station_id = s.id \
        WHERE left(s.teryt_code, 2) IS NOT NULL \
        GROUP BY left(s.teryt_code, 2) \
    ), region_boundaries AS ( \
        SELECT DISTINCT ON (left(b.teryt_code, 2)) \
               left(b.teryt_code, 2) AS code, \
               b.name, \
               ST_AsGeoJSON(ST_SimplifyPreserveTopology(b.geom, 0.02), 5)::jsonb AS geometry \
        FROM admin_boundaries b \
        WHERE b.level = 1 AND left(b.teryt_code, 2) IS NOT NULL \
        ORDER BY left(b.teryt_code, 2), b.teryt_code \
    ) \
    SELECT b.code AS teryt_code, \
           b.name, \
           COALESCE(rs.stations, 0)::bigint AS stations, \
           COALESCE(rs.geolocated, 0)::bigint AS geolocated, \
           COALESCE(rs.channels, 0)::bigint AS channels, \
           b.geometry \
    FROM region_boundaries b \
    LEFT JOIN region_stats rs ON rs.code = b.code \
    ORDER BY b.code \
    LIMIT 16";

/// Level-2 county choropleth query over the shared filtered coverage CTE plus
/// level-2 administrative boundaries.
///
/// Binds the same parameters as level 1. Stats join on the 4-digit TERYT
/// prefix (`left(teryt_code, 4)` accepts both 4-digit county codes and 7-digit
/// station codes). Every level-2 boundary is kept with zero stats when no
/// filtered stations fall inside it. Geometry is simplified with a `0.03`
/// tolerance before 5-decimal GeoJSON serialization, and `LIMIT 400` covers all
/// Polish counties (~380) while bounding the response.
const REGION_CHOROPLETH_LEVEL2_SQL: &str = "\
    , region_stats AS ( \
        SELECT left(s.teryt_code, 4) AS code, \
               count(DISTINCT s.id) AS stations, \
               count(DISTINCT s.id) FILTER (WHERE s.location IS NOT NULL) AS geolocated, \
               count(ac.id) AS channels \
        FROM active_stations s \
        LEFT JOIN active_channels ac ON ac.station_id = s.id \
        WHERE left(s.teryt_code, 4) IS NOT NULL \
        GROUP BY left(s.teryt_code, 4) \
    ), region_boundaries AS ( \
        SELECT DISTINCT ON (left(b.teryt_code, 4)) \
               left(b.teryt_code, 4) AS code, \
               b.name, \
               ST_AsGeoJSON(ST_SimplifyPreserveTopology(b.geom, 0.03), 5)::jsonb AS geometry \
        FROM admin_boundaries b \
        WHERE b.level = 2 AND left(b.teryt_code, 4) IS NOT NULL \
        ORDER BY left(b.teryt_code, 4), b.teryt_code \
    ) \
    SELECT b.code AS teryt_code, \
           b.name, \
           COALESCE(rs.stations, 0)::bigint AS stations, \
           COALESCE(rs.geolocated, 0)::bigint AS geolocated, \
           COALESCE(rs.channels, 0)::bigint AS channels, \
           b.geometry \
    FROM region_boundaries b \
    LEFT JOIN region_stats rs ON rs.code = b.code \
    ORDER BY b.code \
    LIMIT 400";

/// Monthly coverage trend query over the append-only state-history mirrors.
///
/// `$1` is the requested month limit (1..=24). `bounds` reads the indexed
/// `min(snapshot_date)`/`max(snapshot_date)` endpoints; `candidate_months`
/// expands only the in-memory month range between them, and each candidate is
/// checked with an index-range `EXISTS` probe over `snapshot_date` (0045's
/// `(snapshot_date, station_id)` index), so the table is never scanned
/// unbounded. `available_months` keeps the newest `$1` months that actually
/// have history rows (ascending output omits gaps), then `month_snapshots`
/// selects the newest snapshot date inside each month. Per-snapshot rows are
/// deduplicated with `DISTINCT ON` just like the historical diff so repeated
/// writes in one snapshot cannot double-count a station or channel.
const TRENDS_SQL: &str = "\
    WITH bounds AS ( \
        SELECT min(snapshot_date) AS first_snapshot_date, \
               max(snapshot_date) AS latest_snapshot_date \
        FROM station_state_history \
    ), candidate_months AS ( \
        SELECT series.month_start::date AS month_start \
        FROM bounds b, \
             LATERAL generate_series( \
                 date_trunc('month', b.first_snapshot_date::timestamp), \
                 date_trunc('month', b.latest_snapshot_date::timestamp), \
                 INTERVAL '1 month' \
             ) AS series(month_start) \
        WHERE b.first_snapshot_date IS NOT NULL \
    ), available_months AS ( \
        SELECT c.month_start \
        FROM candidate_months c \
        WHERE EXISTS ( \
            SELECT 1 FROM station_state_history h \
            WHERE h.snapshot_date >= c.month_start \
              AND h.snapshot_date < (c.month_start + INTERVAL '1 month')::date \
        ) \
        ORDER BY c.month_start DESC \
        LIMIT $1 \
    ), month_snapshots AS ( \
        SELECT m.month_start, max(h.snapshot_date) AS snapshot_date \
        FROM available_months m \
        JOIN station_state_history h \
          ON h.snapshot_date >= m.month_start \
         AND h.snapshot_date < (m.month_start + INTERVAL '1 month')::date \
        GROUP BY m.month_start \
    ), station_snapshot AS ( \
        SELECT DISTINCT ON (h.snapshot_date, h.station_id) \
               h.snapshot_date, h.station_id, h.status, h.location \
        FROM station_state_history h \
        JOIN month_snapshots ms ON ms.snapshot_date = h.snapshot_date \
        ORDER BY h.snapshot_date, h.station_id, h.id DESC \
    ), station_counts AS ( \
        SELECT ms.month_start, ms.snapshot_date, \
               count(ss.station_id) FILTER (WHERE ss.status = 'ACTIVE') AS stations, \
               count(ss.station_id) FILTER ( \
                   WHERE ss.status = 'ACTIVE' AND ss.location IS NOT NULL \
               ) AS geolocated \
        FROM month_snapshots ms \
        LEFT JOIN station_snapshot ss ON ss.snapshot_date = ms.snapshot_date \
        GROUP BY ms.month_start, ms.snapshot_date \
    ), channel_snapshot AS ( \
        SELECT DISTINCT ON (h.snapshot_date, h.station_id, h.channel_key) \
               h.snapshot_date, h.station_id, h.channel_key, h.status \
        FROM station_channel_state_history h \
        JOIN month_snapshots ms ON ms.snapshot_date = h.snapshot_date \
        ORDER BY h.snapshot_date, h.station_id, h.channel_key, h.id DESC \
    ), channel_counts AS ( \
        SELECT cs.snapshot_date, count(*) AS channels \
        FROM channel_snapshot cs \
        JOIN station_snapshot ss \
          ON ss.snapshot_date = cs.snapshot_date AND ss.station_id = cs.station_id \
        WHERE cs.status = 'ACTIVE' AND ss.status = 'ACTIVE' \
        GROUP BY cs.snapshot_date \
    ) \
    SELECT to_char(sc.month_start, 'YYYY-MM') AS month, \
           sc.snapshot_date, \
           sc.stations, \
           sc.geolocated, \
           COALESCE(cc.channels, 0) AS channels \
    FROM station_counts sc \
    LEFT JOIN channel_counts cc ON cc.snapshot_date = sc.snapshot_date \
    ORDER BY sc.snapshot_date ASC";

#[derive(Debug, sqlx::FromRow)]
struct TotalsRow {
    stations: i64,
    geolocated: i64,
    channels: i64,
    operators: i64,
    sources: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct BandRow {
    band: String,
    stations: i64,
    channels: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct RegionRow {
    code: Option<String>,
    stations: i64,
    geolocated: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct QualityRow {
    missing_location: i64,
    missing_operator: i64,
    unknown_quality: i64,
}

fn analytics_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "coverage analytics query failed",
        "coverage analytics unavailable",
        error,
    )
}

/// Builds one aggregate query over the shared filtered CTE with safe binds.
///
/// `suffix` is always a fixed SQL literal from this module; user input is
/// passed only through bind parameters.
fn coverage_query<'q, O>(
    suffix: &'static str,
    filters: &'q CoverageFilters,
) -> sqlx::query::QueryAs<'q, Postgres, O, PgArguments>
where
    O: for<'r> sqlx::FromRow<'r, PgRow>,
{
    let (region_code, region_unassigned) = match filters.region.as_ref() {
        Some(RegionFilter::Code(code)) => (Some(code.as_str()), false),
        Some(RegionFilter::Unassigned) => (None, true),
        None => (None, false),
    };

    sqlx::query_as::<Postgres, O>(sqlx::AssertSqlSafe(format!("{COVERAGE_CTE}{suffix}")))
        .bind(filters.band.as_deref())
        .bind(filters.source.as_deref())
        .bind(region_code)
        .bind(region_unassigned)
        .bind(filters.operator.as_deref())
}

/// Loads the complete current-state coverage snapshot.
pub async fn load_coverage(
    pool: &PgPool,
    filters: &CoverageFilters,
) -> Result<CoverageResponse, ApiError> {
    let generated_at = Utc::now();

    let totals = coverage_query::<TotalsRow>(TOTALS_SQL, filters)
        .fetch_one(pool)
        .await
        .map_err(|error| analytics_error("analytics totals", error))?;

    let by_source = coverage_query::<SourceCoverage>(SOURCES_SQL, filters)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics sources", error))?;

    let band_rows = coverage_query::<BandRow>(BANDS_SQL, filters)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics bands", error))?;
    let mut band_counts: HashMap<String, (i64, i64)> = HashMap::new();
    for row in band_rows {
        band_counts.insert(row.band, (row.stations, row.channels));
    }
    let by_band = BANDS
        .iter()
        .map(|band| {
            let (stations, channels) = band_counts.get(*band).copied().unwrap_or((0, 0));
            BandCoverage {
                band: (*band).to_string(),
                stations,
                channels,
            }
        })
        .collect();

    let by_operator = coverage_query::<OperatorCoverage>(OPERATORS_SQL, filters)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics operators", error))?;

    let region_rows = coverage_query::<RegionRow>(REGIONS_SQL, filters)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics regions", error))?;
    let by_region = build_regions(region_rows);

    let quality = coverage_query::<QualityRow>(QUALITY_SQL, filters)
        .fetch_one(pool)
        .await
        .map_err(|error| analytics_error("analytics quality", error))?;

    let freshness = sqlx::query_as::<_, SourceFreshness>(FRESHNESS_SQL)
        .bind(STALE_AFTER_FALLBACK_SECS)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics freshness", error))?;
    let stale_sources = freshness.iter().filter(|row| row.stale).count() as i64;

    Ok(CoverageResponse {
        generated_at,
        totals: CoverageTotals {
            stations: totals.stations,
            geolocated: totals.geolocated,
            channels: totals.channels,
            operators: totals.operators,
            sources: totals.sources,
        },
        by_source,
        by_band,
        by_operator,
        by_region,
        quality: QualityCoverage {
            missing_location: quality.missing_location,
            missing_operator: quality.missing_operator,
            unknown_quality: quality.unknown_quality,
            stale_sources,
        },
        freshness,
    })
}

/// Loads choropleth features for the requested boundary level with boundaries
/// over the shared filtered coverage set. Boundaries are already simplified and
/// bounded (at most 16 voivodeships or 400 counties).
pub async fn load_coverage_regions(
    pool: &PgPool,
    filters: &CoverageFilters,
    level: i16,
) -> Result<RegionChoroplethResponse, ApiError> {
    let generated_at = Utc::now();
    let sql = if level == 2 {
        REGION_CHOROPLETH_LEVEL2_SQL
    } else {
        REGION_CHOROPLETH_SQL
    };
    let level = if level == 2 { 2 } else { 1 };
    let features = coverage_query::<RegionChoroplethFeature>(sql, filters)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics region choropleth", error))?;

    Ok(RegionChoroplethResponse {
        generated_at,
        level,
        features,
    })
}

/// Loads monthly historical coverage trend points (ascending by snapshot date).
pub async fn load_coverage_trends(
    pool: &PgPool,
    months: i64,
) -> Result<CoverageTrendsResponse, ApiError> {
    let generated_at = Utc::now();
    let points = sqlx::query_as::<_, CoverageTrendPoint>(TRENDS_SQL)
        .bind(months)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics trends", error))?;

    Ok(CoverageTrendsResponse {
        generated_at,
        points,
    })
}

/// Builds the fixed 16 voivodeship rows plus one final unassigned row.
///
/// Unknown two-digit codes fall back to “Nieprzypisane”; they are never
/// dropped, and the row order is static.
fn build_regions(rows: Vec<RegionRow>) -> Vec<RegionCoverage> {
    let mut counts: HashMap<String, (i64, i64)> = HashMap::new();
    let mut unassigned = (0_i64, 0_i64);

    for row in rows {
        let key = row.code.as_deref().filter(|code| !code.is_empty());
        let known = key.and_then(|code| {
            TERYT_VOIVODESHIPS
                .iter()
                .position(|(candidate, _)| *candidate == code)
        });

        match known {
            Some(index) => {
                let entry = counts
                    .entry(TERYT_VOIVODESHIPS[index].0.to_string())
                    .or_default();
                entry.0 += row.stations;
                entry.1 += row.geolocated;
            }
            None => {
                unassigned.0 += row.stations;
                unassigned.1 += row.geolocated;
            }
        }
    }

    let mut regions: Vec<RegionCoverage> = TERYT_VOIVODESHIPS
        .iter()
        .map(|(code, name)| {
            let (stations, geolocated) = counts.get(*code).copied().unwrap_or((0, 0));
            RegionCoverage {
                teryt_code: Some((*code).to_string()),
                name: (*name).to_string(),
                stations,
                geolocated,
            }
        })
        .collect();
    regions.push(RegionCoverage {
        teryt_code: None,
        name: UNASSIGNED_REGION.to_string(),
        stations: unassigned.0,
        geolocated: unassigned.1,
    });

    regions
}

#[cfg(test)]
mod tests {
    use super::{
        CoverageFilters, RegionFilter, RegionRow, STALE_AFTER_FALLBACK_SECS, TERYT_VOIVODESHIPS,
        UNASSIGNED_OPERATOR, build_regions,
    };

    #[test]
    fn region_map_is_sorted_and_complete() {
        assert_eq!(TERYT_VOIVODESHIPS.len(), 16);
        let mut codes: Vec<&str> = TERYT_VOIVODESHIPS.iter().map(|(code, _)| *code).collect();
        codes.sort_unstable();
        assert_eq!(
            codes,
            TERYT_VOIVODESHIPS
                .iter()
                .map(|(code, _)| *code)
                .collect::<Vec<_>>()
        );
        assert_eq!(STALE_AFTER_FALLBACK_SECS, 30 * 24 * 3600);
        assert_eq!(UNASSIGNED_OPERATOR, "Nieprzypisane");
    }

    #[test]
    fn empty_filters_only_match_the_unfiltered_default() {
        let filters = CoverageFilters::default();
        assert!(filters.is_empty());

        let filtered = CoverageFilters {
            band: Some("HF".to_string()),
            region: Some(RegionFilter::Code("14".to_string())),
            operator: Some("Operator A".to_string()),
            source: Some("RRL".to_string()),
        };
        assert!(!filtered.is_empty());
    }

    #[test]
    fn regions_keep_zero_rows_and_put_unknown_codes_last() {
        let rows = vec![
            RegionRow {
                code: Some("14".to_string()),
                stations: 2,
                geolocated: 1,
            },
            RegionRow {
                code: Some("99".to_string()),
                stations: 3,
                geolocated: 2,
            },
            RegionRow {
                code: None,
                stations: 1,
                geolocated: 1,
            },
        ];

        let regions = build_regions(rows);
        assert_eq!(regions.len(), 17);
        assert_eq!(regions[6].teryt_code.as_deref(), Some("14"));
        assert_eq!(regions[6].stations, 2);
        assert_eq!(regions[6].geolocated, 1);
        assert_eq!(regions[16].teryt_code, None);
        assert_eq!(regions[16].stations, 4);
        assert_eq!(regions[16].geolocated, 3);
        assert!(regions.iter().take(16).all(|row| row.stations <= 2));
    }
}
