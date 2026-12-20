//! Wave 5 BTS analytics snapshot.
//!
//! Read-only aggregate over the derived `bts_sites` and `bts_site_members`
//! tables using the same canonical visibility as `/api/v1/bts`: `BTS_MATCH`
//! must be enabled and licence-approved, and each site's visible membership
//! set is re-derived from a valid UKE `network_sites` member and/or an active
//! OpenCelliD `cell_sites` member while `OPENCELLID` is enabled and
//! licence-approved. Sites with no visible member disappear; `match_state`,
//! `sites`, `matched`, `uke_permits`, `opencellid_cells`, operator labels
//! (top 20 from visible UKE `network_sites`), `by_match_state`,
//! `by_member_source`, and `by_location_precision` are all computed from that
//! visible set. No raw `network_sites`, `cell_sites`, or payload columns are
//! selected beyond the visibility joins; the only other joins are the UKE
//! `operators` lookup for the operator label shown by `/api/v1/bts` and the
//! `source_catalog` gates and freshness metadata. `BTS_MATCH`
//! being disabled, pending, or rejected makes the endpoint answer 200 with
//! `gated=true`, zero totals, empty lists, and `freshness=null`.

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

// Shared canonical visibility CTE mirroring `db::bts::push_sites_query`.
//
// `visible` is one row per visible member: UKE members require an existing
// `network_sites` row, OpenCelliD members require an existing active
// `cell_sites` row while the OPENCELLID catalog gate is enabled+approved.
// `visible_sites` collapses members to one row per derived site and
// `derived_sites` re-derives `match_state` with the same precedence as
// `/api/v1/bts`: MATCHED when both sources are visible, UKE_ONLY when only a
// UKE member is visible, otherwise AMBIGUOUS only when the stored state was
// AMBIGUOUS, else OPENCELLID_ONLY. Every query includes the BTS_MATCH gate so
// a concurrent gate change cannot expose stale rows.
macro_rules! visible_sites_sql {
    ($tail:literal) => {
        concat!(
            "\
    WITH visible AS ( \
        SELECT bs.site_key, bs.operator_key, bs.location_precision, \
               bs.match_state AS stored_match_state, \
               m.source_key, \
               n.id AS network_site_id, \
               o.name AS uke_operator_name, \
               c.id AS cell_site_id \
        FROM bts_sites bs \
        JOIN source_catalog bts_gate ON bts_gate.key = 'BTS_MATCH' \
         AND bts_gate.enabled AND bts_gate.license_status = 'approved' \
        JOIN bts_site_members m ON m.site_key = bs.site_key \
        LEFT JOIN network_sites n \
               ON n.id = m.network_site_id AND m.source_key = 'UKE' \
        LEFT JOIN operators o ON o.id = n.operator_id \
        LEFT JOIN cell_sites c \
               ON c.id = m.cell_site_id AND m.source_key = 'OPENCELLID' \
              AND c.active \
              AND EXISTS ( \
                  SELECT 1 FROM source_catalog opencellid \
                  WHERE opencellid.key = 'OPENCELLID' \
                    AND opencellid.enabled \
                    AND opencellid.license_status = 'approved' \
              ) \
        WHERE n.id IS NOT NULL OR c.id IS NOT NULL \
    ), \
    visible_sites AS ( \
        SELECT v.site_key, \
               min(v.operator_key) AS operator_key, \
               min(v.location_precision) AS location_precision, \
               min(v.stored_match_state) AS stored_match_state, \
               (array_agg(v.uke_operator_name ORDER BY v.network_site_id) \
                   FILTER (WHERE v.network_site_id IS NOT NULL))[1] AS operator_name, \
               count(v.network_site_id) > 0 AS has_uke, \
               count(v.cell_site_id) > 0 AS has_opencellid \
        FROM visible v \
        GROUP BY v.site_key \
    ), \
    derived_sites AS ( \
        SELECT s.site_key, s.operator_key, s.location_precision, s.operator_name, \
               s.has_uke, s.has_opencellid, \
               CASE WHEN s.has_uke AND s.has_opencellid THEN 'MATCHED' \
                    WHEN s.has_uke THEN 'UKE_ONLY' \
                    WHEN s.stored_match_state = 'AMBIGUOUS' THEN 'AMBIGUOUS' \
                    ELSE 'OPENCELLID_ONLY' END AS match_state \
        FROM visible_sites s \
    ) ",
            $tail
        )
    };
}

const TOTALS_SQL: &str = visible_sites_sql!(
    "\
    SELECT (SELECT count(*) FROM derived_sites) AS sites, \
           (SELECT count(*) FROM derived_sites WHERE match_state = 'MATCHED') AS matched, \
           (SELECT count(*) FROM derived_sites WHERE match_state = 'UKE_ONLY') AS uke_only, \
           (SELECT count(*) FROM derived_sites WHERE match_state = 'OPENCELLID_ONLY') AS opencellid_only, \
           (SELECT count(*) FROM derived_sites WHERE match_state = 'AMBIGUOUS') AS ambiguous, \
           (SELECT count(*) FROM visible WHERE network_site_id IS NOT NULL) AS uke_permits, \
           (SELECT count(*) FROM visible WHERE cell_site_id IS NOT NULL) AS opencellid_cells"
);

/// Top 20 operators by visible derived site count. The label mirrors
/// `/api/v1/bts`: the first visible UKE member's operator name, or null when
/// no visible UKE member has a name; non-visible UKE network sites never
/// contribute.
const BY_OPERATOR_SQL: &str = visible_sites_sql!(
    "\
    SELECT operator_key, \
           (array_agg(operator_name ORDER BY site_key) \
               FILTER (WHERE operator_name IS NOT NULL))[1] AS operator_name, \
           count(*) AS sites, \
           count(*) FILTER (WHERE match_state = 'MATCHED') AS matched \
    FROM derived_sites \
    GROUP BY operator_key \
    ORDER BY sites DESC, operator_key ASC \
    LIMIT 20"
);

const BY_MATCH_STATE_SQL: &str = visible_sites_sql!(
    "\
    SELECT match_state, count(*) AS sites \
    FROM derived_sites \
    GROUP BY match_state \
    ORDER BY match_state"
);

/// Member counts by visible derived-layer source key (`UKE` for UKE permits
/// with a visible `network_sites` member, `OPENCELLID` for visible active
/// cells while the OPENCELLID gate is open), grouped directly from the
/// visible member set without a catalog join beyond the gate checks.
const BY_MEMBER_SOURCE_SQL: &str = visible_sites_sql!(
    "\
    SELECT source_key, count(*) AS members \
    FROM visible \
    GROUP BY source_key \
    ORDER BY source_key"
);

const BY_LOCATION_PRECISION_SQL: &str = visible_sites_sql!(
    "\
    SELECT location_precision, count(*) AS sites \
    FROM derived_sites \
    GROUP BY location_precision \
    ORDER BY location_precision"
);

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
