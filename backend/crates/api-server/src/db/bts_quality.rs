//! D15 read-only BTS quality snapshot.
//!
//! One repeatable-read, read-only transaction gathers every number so totals,
//! buckets, freshness and run history come from the same snapshot. The
//! snapshot is current-only: it counts `bts_sites`, `bts_site_members`, active
//! `cell_sites`, `source_freshness`, `source_catalog`, `worker_runs`, and never
//! selects a raw payload.
//!
//! An empty derived layer is a valid answer (zeros and every fixed bucket), not
//! a 404. Gating `BTS_MATCH` or `OPENCELLID` does not empty the snapshot; the
//! response reports the raw catalog flags so an admin can see why the layer is
//! stale.

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;

use super::bts_admin::{OVERVIEW_OPENCELLID_KEY, OVERVIEW_SOURCE_KEY};
use super::query_error;
use crate::error::ApiError;
use crate::models::{
    BtsOverviewSource, BtsQualityConfidence, BtsQualityFreshness, BtsQualityLocationDelta,
    BtsQualityRatios, BtsQualityResponse, BtsQualityRun, BtsQualityTotals,
};

/// The fixed location-delta bucket of one matched site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LocationDeltaBucket {
    Under100M,
    From100To499M,
    From500To999M,
    AtLeast1000M,
    Unknown,
}

/// Percentage of `part` in `whole`, rounded to one decimal. An empty or
/// non-positive denominator answers `0.0`.
pub fn percent(part: i64, whole: i64) -> f64 {
    if whole <= 0 {
        return 0.0;
    }

    let percentage = part as f64 / whole as f64 * 100.0;
    (percentage * 10.0).round() / 10.0
}

/// Classifies one nearest member-pair distance into the D15 buckets. Lower
/// bounds are inclusive: `100.0` is `From100To499M`, not `Under100M`.
fn location_delta_bucket(delta_m: Option<f64>) -> LocationDeltaBucket {
    match delta_m {
        None => LocationDeltaBucket::Unknown,
        Some(d) if d < 100.0 => LocationDeltaBucket::Under100M,
        Some(d) if d < 500.0 => LocationDeltaBucket::From100To499M,
        Some(d) if d < 1000.0 => LocationDeltaBucket::From500To999M,
        Some(_) => LocationDeltaBucket::AtLeast1000M,
    }
}

#[derive(Debug, sqlx::FromRow)]
struct QualityRow {
    canonical_sites: i64,
    matched_sites: i64,
    ambiguous_sites: i64,
    uke_only_sites: i64,
    opencellid_only_sites: i64,
    opencellid_cells_active: i64,
    bts_refreshed_at: Option<DateTime<Utc>>,
    bts_stale_after_secs: i64,
    opencellid_last_success_at: Option<DateTime<Utc>>,
    opencellid_stale_after_secs: i64,
    bts_enabled: bool,
    bts_license_status: Option<String>,
    opencellid_enabled: bool,
    opencellid_license_status: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct QualityRunRow {
    status: String,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    items_seen: i64,
    items_changed: i64,
    error: Option<String>,
}

const TOTALS_SQL: &str = r#"
SELECT
    (SELECT count(*) FROM bts_sites) AS canonical_sites,
    (SELECT count(*) FROM bts_sites WHERE match_state = 'MATCHED') AS matched_sites,
    (SELECT count(*) FROM bts_sites WHERE match_state = 'AMBIGUOUS') AS ambiguous_sites,
    (SELECT count(*) FROM bts_sites WHERE match_state = 'UKE_ONLY') AS uke_only_sites,
    (SELECT count(*) FROM bts_sites WHERE match_state = 'OPENCELLID_ONLY')
        AS opencellid_only_sites,
    (SELECT count(*) FROM cell_sites
      WHERE source_key = 'OPENCELLID' AND active) AS opencellid_cells_active,
    (SELECT max(refreshed_at) FROM bts_sites) AS bts_refreshed_at,
    COALESCE(
        (SELECT stale_after_secs FROM source_freshness WHERE source_key = 'BTS_MATCH'),
        (SELECT stale_after_secs FROM source_catalog WHERE key = 'BTS_MATCH'),
        7200
    ) AS bts_stale_after_secs,
    (SELECT last_success_at FROM source_freshness WHERE source_key = 'OPENCELLID')
        AS opencellid_last_success_at,
    COALESCE(
        (SELECT stale_after_secs FROM source_freshness WHERE source_key = 'OPENCELLID'),
        (SELECT stale_after_secs FROM source_catalog WHERE key = 'OPENCELLID'),
        86400
    ) AS opencellid_stale_after_secs,
    COALESCE((SELECT enabled FROM source_catalog WHERE key = 'BTS_MATCH'), false)
        AS bts_enabled,
    (SELECT license_status FROM source_catalog WHERE key = 'BTS_MATCH')
        AS bts_license_status,
    COALESCE((SELECT enabled FROM source_catalog WHERE key = 'OPENCELLID'), false)
        AS opencellid_enabled,
    (SELECT license_status FROM source_catalog WHERE key = 'OPENCELLID')
        AS opencellid_license_status
"#;

const CONFIDENCE_SQL: &str = r#"
SELECT
    count(*) FILTER (WHERE confidence BETWEEN 0 AND 19) AS under_20,
    count(*) FILTER (WHERE confidence BETWEEN 20 AND 39) AS from_20_to_39,
    count(*) FILTER (WHERE confidence BETWEEN 40 AND 59) AS from_40_to_59,
    count(*) FILTER (WHERE confidence BETWEEN 60 AND 79) AS from_60_to_79,
    count(*) FILTER (WHERE confidence BETWEEN 80 AND 100) AS from_80_to_100
FROM bts_sites
WHERE match_state = 'MATCHED'
"#;

/// One nullable nearest-pair distance per matched site. Bucketing happens in
/// Rust so the 100/500/1000 boundaries are testable exactly.
const LOCATION_DELTA_SQL: &str = r#"
WITH uke_points AS (
    SELECT m.site_key, n.location
    FROM bts_site_members m
    JOIN network_sites n ON n.id = m.network_site_id
    WHERE m.source_key = 'UKE' AND n.location IS NOT NULL
),
cell_points AS (
    SELECT m.site_key, c.location
    FROM bts_site_members m
    JOIN cell_sites c ON c.id = m.cell_site_id
    WHERE m.source_key = 'OPENCELLID' AND c.location IS NOT NULL
)
SELECT MIN(ST_Distance(u.location, c.location))::float8 AS delta_m
FROM bts_sites s
LEFT JOIN uke_points u ON u.site_key = s.site_key
LEFT JOIN cell_points c ON c.site_key = s.site_key
WHERE s.match_state = 'MATCHED'
GROUP BY s.site_key
"#;

const RECENT_RUNS_SQL: &str = r#"
SELECT status, started_at, finished_at, items_seen, items_changed,
       left(error, 500) AS error
FROM worker_runs
WHERE worker = 'bts-matcher'
ORDER BY started_at DESC, id DESC
LIMIT 10
"#;

/// Loads the current D15 BTS quality snapshot.
///
/// All reads happen in one repeatable-read, read-only transaction so totals,
/// buckets, freshness and runs are consistent even while the matcher rebuilds
/// the derived layer.
pub async fn load_bts_quality(pool: &PgPool) -> Result<BtsQualityResponse, ApiError> {
    let mut transaction = pool.begin().await.map_err(|error| {
        quality_error(
            "admin bts quality begin",
            "BTS quality transaction failed",
            error,
        )
    })?;

    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *transaction)
        .await
        .map_err(|error| {
            quality_error(
                "admin bts quality isolation",
                "BTS quality isolation failed",
                error,
            )
        })?;

    let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| {
            quality_error(
                "admin bts quality clock",
                "BTS quality clock query failed",
                error,
            )
        })?;

    let row = sqlx::query_as::<_, QualityRow>(TOTALS_SQL)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| {
            quality_error(
                "admin bts quality totals",
                "BTS quality totals query failed",
                error,
            )
        })?;

    let opencellid_stale_threshold = now - Duration::seconds(row.opencellid_stale_after_secs);

    let opencellid_stale_cells: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM cell_sites
         WHERE source_key = 'OPENCELLID'
           AND active
           AND COALESCE(updated_at, fetched_at) < $1",
    )
    .bind(opencellid_stale_threshold)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| {
        quality_error(
            "admin bts quality stale cells",
            "BTS quality stale-cell query failed",
            error,
        )
    })?;

    let confidence = sqlx::query_as::<_, BtsQualityConfidence>(CONFIDENCE_SQL)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| {
            quality_error(
                "admin bts quality confidence",
                "BTS quality confidence query failed",
                error,
            )
        })?;

    let deltas: Vec<Option<f64>> = sqlx::query_scalar::<_, Option<f64>>(LOCATION_DELTA_SQL)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| {
            quality_error(
                "admin bts quality location delta",
                "BTS quality location-delta query failed",
                error,
            )
        })?;

    let runs = sqlx::query_as::<_, QualityRunRow>(RECENT_RUNS_SQL)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| {
            quality_error(
                "admin bts quality runs",
                "BTS quality run query failed",
                error,
            )
        })?;

    transaction.commit().await.map_err(|error| {
        quality_error(
            "admin bts quality commit",
            "BTS quality commit failed",
            error,
        )
    })?;

    let totals = BtsQualityTotals {
        canonical_sites: row.canonical_sites,
        matched_sites: row.matched_sites,
        ambiguous_sites: row.ambiguous_sites,
        uke_only_sites: row.uke_only_sites,
        opencellid_only_sites: row.opencellid_only_sites,
        opencellid_cells_active: row.opencellid_cells_active,
    };

    let ratios = BtsQualityRatios {
        matched_pct: percent(totals.matched_sites, totals.canonical_sites),
        ambiguous_pct: percent(totals.ambiguous_sites, totals.canonical_sites),
        unmatched_pct: percent(
            totals.uke_only_sites + totals.opencellid_only_sites,
            totals.canonical_sites,
        ),
        uke_only_pct: percent(totals.uke_only_sites, totals.canonical_sites),
        opencellid_only_pct: percent(totals.opencellid_only_sites, totals.canonical_sites),
    };

    let mut location_delta = BtsQualityLocationDelta::default();
    for delta in deltas {
        match location_delta_bucket(delta) {
            LocationDeltaBucket::Under100M => location_delta.under_100_m += 1,
            LocationDeltaBucket::From100To499M => location_delta.from_100_to_499_m += 1,
            LocationDeltaBucket::From500To999M => location_delta.from_500_to_999_m += 1,
            LocationDeltaBucket::AtLeast1000M => location_delta.at_least_1000_m += 1,
            LocationDeltaBucket::Unknown => location_delta.unknown += 1,
        }
    }

    let bts_stale_after = Duration::seconds(row.bts_stale_after_secs);
    let bts_stale = row
        .bts_refreshed_at
        .is_none_or(|refreshed_at| now.signed_duration_since(refreshed_at) > bts_stale_after);
    let opencellid_stale_after = Duration::seconds(row.opencellid_stale_after_secs);
    let opencellid_stale = row
        .opencellid_last_success_at
        .is_none_or(|last_success_at| {
            now.signed_duration_since(last_success_at) > opencellid_stale_after
        });

    let recent_runs = runs
        .into_iter()
        .map(|run| {
            let duration_ms = run
                .finished_at
                .map(|finished_at| (finished_at - run.started_at).num_milliseconds());

            BtsQualityRun {
                status: run.status,
                started_at: run.started_at,
                finished_at: run.finished_at,
                duration_ms,
                items_seen: run.items_seen,
                items_changed: run.items_changed,
                error: run.error,
            }
        })
        .collect();

    Ok(BtsQualityResponse {
        generated_at: now,
        source: BtsOverviewSource {
            key: OVERVIEW_SOURCE_KEY.to_string(),
            enabled: row.bts_enabled,
            license_status: row.bts_license_status,
        },
        opencellid_source: BtsOverviewSource {
            key: OVERVIEW_OPENCELLID_KEY.to_string(),
            enabled: row.opencellid_enabled,
            license_status: row.opencellid_license_status,
        },
        totals,
        ratios,
        confidence,
        location_delta,
        freshness: BtsQualityFreshness {
            bts_refreshed_at: row.bts_refreshed_at,
            bts_stale,
            bts_stale_after_secs: row.bts_stale_after_secs,
            opencellid_last_success_at: row.opencellid_last_success_at,
            opencellid_stale,
            opencellid_stale_cells,
        },
        recent_runs,
    })
}

fn quality_error(context: &'static str, log_message: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        log_message,
        "nie udało się pobrać jakości BTS",
        error,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        LocationDeltaBucket::{AtLeast1000M, From100To499M, From500To999M, Under100M, Unknown},
        location_delta_bucket, percent,
    };

    #[test]
    fn percent_rounds_to_one_decimal_and_handles_empty() {
        assert_eq!(percent(2, 5), 40.0);
        assert_eq!(percent(1, 3), 33.3);
        assert_eq!(percent(2, 3), 66.7);
        assert_eq!(percent(0, 0), 0.0);
    }

    #[test]
    fn location_delta_bucket_uses_inclusive_lower_bounds() {
        assert_eq!(location_delta_bucket(Some(99.999)), Under100M);
        assert_eq!(location_delta_bucket(Some(100.0)), From100To499M);
        assert_eq!(location_delta_bucket(Some(499.999)), From100To499M);
        assert_eq!(location_delta_bucket(Some(500.0)), From500To999M);
        assert_eq!(location_delta_bucket(Some(999.999)), From500To999M);
        assert_eq!(location_delta_bucket(Some(1000.0)), AtLeast1000M);
        assert_eq!(location_delta_bucket(None), Unknown);
    }
}
