//! Phase D1 coverage analytics.
//!
//! A read-only, current-state aggregate over the UKE `stations` and
//! `station_channels` tables plus the enabled/approved worker freshness view.
//! It never reads `raw`, never joins an external layer, and adds no migration.
//!
//! Active means `stations.status = 'ACTIVE'` and, for channels, an
//! `station_channels.status = 'ACTIVE'` row under such a station. Regions are a
//! static 16-entry TERYT map (never `admin_boundaries`) plus one final
//! “Nieprzypisane” row; an unknown or null code joins that row instead of being
//! dropped. Frequency boundaries belong to the upper band.

use std::collections::HashMap;

use chrono::Utc;
use sqlx::PgPool;

use super::query_error;
use crate::error::ApiError;
use crate::models::{
    BandCoverage, CoverageResponse, CoverageTotals, OperatorCoverage, QualityCoverage,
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

const TOTALS_SQL: &str = "\
    WITH active_channels AS ( \
        SELECT c.id, c.station_id \
        FROM station_channels c \
        JOIN stations s ON s.id = c.station_id AND s.status = 'ACTIVE' \
        WHERE c.status = 'ACTIVE' \
    ) \
    SELECT \
        (SELECT count(*) FROM stations WHERE status = 'ACTIVE') AS stations, \
        (SELECT count(*) FROM stations \
         WHERE status = 'ACTIVE' AND location IS NOT NULL) AS geolocated, \
        (SELECT count(*) FROM active_channels) AS channels, \
        (SELECT count(DISTINCT operator_id) FROM stations \
         WHERE status = 'ACTIVE' AND operator_id IS NOT NULL) AS operators, \
        (SELECT count(DISTINCT source_type) FROM stations \
         WHERE status = 'ACTIVE') AS sources";

/// Active station/channel counts per UKE source type, ungated.
const SOURCES_SQL: &str = "\
    WITH active_channels AS ( \
        SELECT s.source_type, count(*) AS channels \
        FROM station_channels c \
        JOIN stations s ON s.id = c.station_id AND s.status = 'ACTIVE' \
        WHERE c.status = 'ACTIVE' \
        GROUP BY s.source_type \
    ) \
    SELECT s.source_type AS source, count(*) AS stations, \
           count(*) FILTER (WHERE s.location IS NOT NULL) AS geolocated, \
           COALESCE(ac.channels, 0) AS channels \
    FROM stations s \
    LEFT JOIN active_channels ac ON ac.source_type = s.source_type \
    WHERE s.status = 'ACTIVE' \
    GROUP BY s.source_type, ac.channels \
    ORDER BY s.source_type";

/// Active channel counts per band. Boundaries land in the upper band.
const BANDS_SQL: &str = "\
    WITH active_channels AS ( \
        SELECT c.station_id, c.freq_tx_hz \
        FROM station_channels c \
        JOIN stations s ON s.id = c.station_id AND s.status = 'ACTIVE' \
        WHERE c.status = 'ACTIVE' \
    ) \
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
    WITH active_channels AS ( \
        SELECT c.station_id, count(*) AS channels \
        FROM station_channels c \
        JOIN stations s ON s.id = c.station_id AND s.status = 'ACTIVE' \
        WHERE c.status = 'ACTIVE' \
        GROUP BY c.station_id \
    ) \
    SELECT COALESCE(o.name, 'Nieprzypisane') AS operator, \
           count(DISTINCT s.id) AS stations, \
           COALESCE(sum(ac.channels), 0)::bigint AS channels \
    FROM stations s \
    LEFT JOIN operators o ON o.id = s.operator_id \
    LEFT JOIN active_channels ac ON ac.station_id = s.id \
    WHERE s.status = 'ACTIVE' \
    GROUP BY COALESCE(o.name, 'Nieprzypisane') \
    ORDER BY stations DESC, operator ASC \
    LIMIT 20";

/// Active stations grouped by the first two digits of TERYT.
const REGIONS_SQL: &str = "\
    SELECT left(teryt_code, 2) AS code, \
           count(*) AS stations, \
           count(*) FILTER (WHERE location IS NOT NULL) AS geolocated \
    FROM stations \
    WHERE status = 'ACTIVE' \
    GROUP BY left(teryt_code, 2)";

const QUALITY_SQL: &str = "\
    SELECT \
        (SELECT count(*) FROM stations \
         WHERE status = 'ACTIVE' AND location IS NULL) AS missing_location, \
        (SELECT count(*) FROM stations \
         WHERE status = 'ACTIVE' AND operator_id IS NULL) AS missing_operator, \
        (SELECT count(*) FROM stations \
         WHERE status = 'ACTIVE' AND data_quality = 'UNKNOWN') AS unknown_quality";

/// Enabled/approved sources that an actual worker writer has attempted.
///
/// The seeded core UKE freshness rows have `last_attempt_at = NULL` and stay
/// on `/admin/data-status`; they are not worker sources here. Staleness uses
/// the runtime threshold, then the catalog threshold, then 30 days; no success
/// at all is stale.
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

/// Loads the complete current-state coverage snapshot.
pub async fn load_coverage(pool: &PgPool) -> Result<CoverageResponse, ApiError> {
    let generated_at = Utc::now();

    let totals = sqlx::query_as::<_, TotalsRow>(TOTALS_SQL)
        .fetch_one(pool)
        .await
        .map_err(|error| analytics_error("analytics totals", error))?;

    let by_source = sqlx::query_as::<_, SourceCoverage>(SOURCES_SQL)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics sources", error))?;

    let band_rows = sqlx::query_as::<_, BandRow>(BANDS_SQL)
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

    let by_operator = sqlx::query_as::<_, OperatorCoverage>(OPERATORS_SQL)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics operators", error))?;

    let region_rows = sqlx::query_as::<_, RegionRow>(REGIONS_SQL)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("analytics regions", error))?;
    let by_region = build_regions(region_rows);

    let quality = sqlx::query_as::<_, QualityRow>(QUALITY_SQL)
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
    use super::{RegionRow, STALE_AFTER_FALLBACK_SECS, TERYT_VOIVODESHIPS, build_regions};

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
