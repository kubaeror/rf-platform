//! Wave 5 BTS analytics snapshot.
//!
//! Read-only aggregate over the derived `bts_sites` and `bts_site_members`
//! tables. No raw `network_sites`, `cell_sites`, or payload columns are
//! selected; the only joins are the UKE `network_sites`/`operators` lookup for
//! the operator label shown by `/api/v1/bts` and the `source_catalog` taxonomy
//! for member sources and freshness. `BTS_MATCH` being enabled and
//! licence-approved gates the snapshot: when disabled, pending, or rejected,
//! the endpoint answers 200 with `gated=true`, zero totals, empty lists, and
//! `freshness=null`.

use chrono::Utc;
use sqlx::PgPool;

use super::analytics::STALE_AFTER_FALLBACK_SECS;
use super::bts::{self, SOURCE};
use super::query_error;
use crate::error::ApiError;
use crate::models::{
    BtsAnalyticsResponse, BtsAnalyticsTotals, BtsLocationPrecisionAnalytics,
    BtsMatchStateAnalytics, BtsMemberSourceAnalytics, BtsOperatorAnalytics, SourceFreshness,
};

const TOTALS_SQL: &str = "\
    SELECT count(*) AS sites, \
           count(*) FILTER (WHERE match_state = 'MATCHED') AS matched, \
           count(*) FILTER (WHERE match_state = 'UKE_ONLY') AS uke_only, \
           count(*) FILTER (WHERE match_state = 'OPENCELLID_ONLY') AS opencellid_only, \
           count(*) FILTER (WHERE match_state = 'AMBIGUOUS') AS ambiguous, \
           (SELECT count(*) FROM bts_site_members WHERE source_key = 'UKE') AS uke_permits, \
           (SELECT count(*) FROM bts_site_members WHERE source_key = 'OPENCELLID') AS opencellid_cells \
    FROM bts_sites";

/// Top 20 operators by derived site count. The label mirrors `/api/v1/bts`:
/// the first UKE member's operator name, or null when no UKE name exists.
const BY_OPERATOR_SQL: &str = "\
    WITH site_operators AS ( \
        SELECT bs.site_key, bs.operator_key, bs.match_state, \
               (SELECT o.name \
                FROM bts_site_members m \
                JOIN network_sites n \
                  ON n.id = m.network_site_id AND m.source_key = 'UKE' \
                JOIN operators o ON o.id = n.operator_id \
                WHERE m.site_key = bs.site_key AND o.name IS NOT NULL \
                ORDER BY n.id \
                LIMIT 1) AS operator_name \
        FROM bts_sites bs \
    ) \
    SELECT operator_key, \
           (array_agg(operator_name ORDER BY site_key) \
               FILTER (WHERE operator_name IS NOT NULL))[1] AS operator_name, \
           count(*) AS sites, \
           count(*) FILTER (WHERE match_state = 'MATCHED') AS matched \
    FROM site_operators \
    GROUP BY operator_key \
    ORDER BY sites DESC, operator_key ASC \
    LIMIT 20";

const BY_MATCH_STATE_SQL: &str = "\
    SELECT match_state, count(*) AS sites \
    FROM bts_sites \
    GROUP BY match_state \
    ORDER BY match_state";

/// Member counts by derived-layer source key. `OPENCELLID` is catalogued in
/// `source_catalog` while UKE permits use the layer's `UKE` member key, so the
/// taxonomy join is a LEFT JOIN that keeps every member group.
const BY_MEMBER_SOURCE_SQL: &str = "\
    SELECT m.source_key, count(*) AS members \
    FROM bts_site_members m \
    LEFT JOIN source_catalog sc ON sc.key = m.source_key \
    GROUP BY m.source_key \
    ORDER BY m.source_key";

const BY_LOCATION_PRECISION_SQL: &str = "\
    SELECT location_precision, count(*) AS sites \
    FROM bts_sites \
    GROUP BY location_precision \
    ORDER BY location_precision";

/// The `BTS_MATCH` freshness row from `source_freshness`/`source_catalog`.
/// Staleness uses the runtime threshold, then the catalog threshold, then the
/// shared 30-day fallback. The response gate has already verified
/// enabled+approved before this query runs; a missing freshness row yields
/// `None`.
const FRESHNESS_SQL: &str = "\
    SELECT f.source_key AS source, f.data_freshness, f.last_success_at, \
           (f.last_success_at IS NULL OR f.last_success_at < now() - make_interval( \
               secs => COALESCE(f.stale_after_secs, sc.stale_after_secs, \
                                $1)::double precision)) AS stale \
    FROM source_freshness f \
    JOIN source_catalog sc ON sc.key = f.source_key \
    WHERE f.source_key = $2 \
      AND sc.enabled AND sc.license_status = 'approved'";

fn analytics_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "BTS analytics query failed",
        "BTS analytics unavailable",
        error,
    )
}

fn gated_snapshot(generated_at: chrono::DateTime<Utc>) -> BtsAnalyticsResponse {
    BtsAnalyticsResponse {
        generated_at,
        gated: true,
        totals: BtsAnalyticsTotals::default(),
        by_operator: Vec::new(),
        by_match_state: Vec::new(),
        by_member_source: Vec::new(),
        by_location_precision: Vec::new(),
        freshness: None,
    }
}

/// Loads the current derived BTS analytics snapshot.
pub async fn load_bts_analytics(pool: &PgPool) -> Result<BtsAnalyticsResponse, ApiError> {
    let generated_at = Utc::now();
    if !bts::bts_source_enabled(pool).await? {
        return Ok(gated_snapshot(generated_at));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|error| analytics_error("bts analytics begin", error))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|error| analytics_error("bts analytics snapshot mode", error))?;

    let totals = sqlx::query_as::<_, BtsAnalyticsTotals>(TOTALS_SQL)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| analytics_error("bts analytics totals", error))?;
    let by_operator = sqlx::query_as::<_, BtsOperatorAnalytics>(BY_OPERATOR_SQL)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| analytics_error("bts analytics operators", error))?;
    let by_match_state = sqlx::query_as::<_, BtsMatchStateAnalytics>(BY_MATCH_STATE_SQL)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| analytics_error("bts analytics match states", error))?;
    let by_member_source = sqlx::query_as::<_, BtsMemberSourceAnalytics>(BY_MEMBER_SOURCE_SQL)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| analytics_error("bts analytics member sources", error))?;
    let by_location_precision =
        sqlx::query_as::<_, BtsLocationPrecisionAnalytics>(BY_LOCATION_PRECISION_SQL)
            .fetch_all(&mut *tx)
            .await
            .map_err(|error| analytics_error("bts analytics location precision", error))?;
    let freshness = sqlx::query_as::<_, SourceFreshness>(FRESHNESS_SQL)
        .bind(STALE_AFTER_FALLBACK_SECS)
        .bind(SOURCE)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| analytics_error("bts analytics freshness", error))?;

    tx.commit()
        .await
        .map_err(|error| analytics_error("bts analytics commit", error))?;

    Ok(BtsAnalyticsResponse {
        generated_at,
        gated: false,
        totals,
        by_operator,
        by_match_state,
        by_member_source,
        by_location_precision,
        freshness,
    })
}
