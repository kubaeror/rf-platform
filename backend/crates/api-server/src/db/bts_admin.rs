//! Admin writes for the derived BTS layer.
//!
//! The first surface is the MNC -> operator alias map used by the matcher
//! before its built-in Polish MNC constants. `rf_api` owns the CRUD; the
//! matcher role has SELECT only. These queries never touch raw
//! `network_sites`/`cell_sites` rows.
//!
//! `DELETE` is a hard delete by contract: the primary key is the operator
//! identity `(mcc, mnc)`, and the next rebuild immediately falls back to the
//! built-in map. Inactive rows are kept for admins to re-enable.
//!
//! The second surface is the D01 match-override review queue. Overrides steer
//! one AMBIGUOUS cell on the next matcher run (`MATCH` to a chosen UKE site or
//! `LEAVE_CELL_ONLY`); `DELETE` here is a soft revoke via `revoked_at`/
//! `revoked_by`, so the audit trail survives. The ambiguous listing derives
//! candidates from the current derived layer and never selects raw fields.
//!
//! The third surface is the D19 read-only overview: `BTS_MATCH` and
//! `OPENCELLID` source state, the `bts-matcher` heartbeat and run history,
//! derived counts with `DataStatusCounts` semantics, and active
//! override/applied MCC 260 alias totals. It writes nothing and never selects
//! raw payloads.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::query_error;
use crate::error::ApiError;
use crate::models::{
    BtsAmbiguousCandidate, BtsAmbiguousCell, BtsAmbiguousResponse, BtsMatchOverride,
    BtsOperatorAlias, BtsOverviewCounts, BtsOverviewResponse, BtsOverviewSource, BtsOverviewWorker,
    GeoPoint,
};

/// The only operator keys the matcher knows. `unknown` is deliberately absent:
/// an alias must never turn an unknown MNC into an automatic match.
pub const OPERATOR_KEYS: [&str; 4] = ["plus", "t-mobile", "orange", "play"];

/// The matcher's verified built-in Polish MNC map. Public so the parity test
/// can pin this API copy against `worker_runtime::sources::bts_matcher`.
pub const POLISH_MNCS: [(i16, &str); 4] =
    [(1, "plus"), (2, "t-mobile"), (3, "orange"), (6, "play")];

/// The built-in operator key for a cell MNC: the fallback the matcher uses
/// when no active MCC 260 admin alias applies.
pub fn operator_key_for_mnc(mnc: Option<i16>) -> &'static str {
    let Some(mnc) = mnc else {
        return "unknown";
    };
    POLISH_MNCS
        .iter()
        .find(|(candidate, _)| *candidate == mnc)
        .map(|(_, key)| *key)
        .unwrap_or("unknown")
}

const ALIAS_COLUMNS: &str = "mcc, mnc, operator_key, operator_name, source_key, \
     is_active, created_by, created_at, updated_at";

/// The matcher's fixed candidate search window; ambiguous-listing candidates
/// must come from the same radius the matcher scores. Public so the parity test
/// can compare it with `worker_runtime::sources::bts_matcher`.
pub const CANDIDATE_RADIUS_M: f64 = 500.0;

/// `GSM`/`UMTS`/`LTE`/`NR` may cross-match at one mast; `GSM-R`, `CDMA`, and
/// `IOT` are isolated; `UNKNOWN` never matches. Mirrors the matcher's policy so
/// a listed candidate can actually be attached by a `MATCH` override. The
/// parity test cross-checks this function against the matcher's copy.
pub fn technologies_compatible(uke: &str, cell: &str) -> bool {
    let uke = uke.trim().to_ascii_uppercase();
    let cell = cell.trim().to_ascii_uppercase();
    if uke.is_empty() || cell.is_empty() || uke == "UNKNOWN" || cell == "UNKNOWN" {
        return false;
    }
    if uke == cell {
        return true;
    }
    const CELLULAR: [&str; 4] = ["GSM", "UMTS", "LTE", "NR"];
    CELLULAR.contains(&uke.as_str()) && CELLULAR.contains(&cell.as_str())
}

/// A validated create/upsert payload.
pub struct NewOperatorAlias {
    pub mcc: i16,
    pub mnc: i16,
    pub operator_key: String,
    pub operator_name: Option<String>,
    pub is_active: bool,
    pub created_by: Option<uuid::Uuid>,
}

/// A partial update. `None` leaves a field unchanged; a nested `None` clears
/// the nullable operator name.
#[derive(Default)]
pub struct OperatorAliasChanges {
    pub operator_key: Option<String>,
    pub operator_name: Option<Option<String>>,
    pub is_active: Option<bool>,
}

impl OperatorAliasChanges {
    pub fn is_empty(&self) -> bool {
        self.operator_key.is_none() && self.operator_name.is_none() && self.is_active.is_none()
    }
}

/// Every alias, active or inactive, ordered by the `(mcc, mnc)` identity.
pub async fn list_operator_aliases(pool: &PgPool) -> Result<Vec<BtsOperatorAlias>, ApiError> {
    sqlx::query_as::<_, BtsOperatorAlias>(
        "SELECT mcc, mnc, operator_key, operator_name, source_key, is_active,
                created_by, created_at, updated_at
           FROM bts_operator_mnc_aliases
          ORDER BY mcc, mnc",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts operator alias list",
            "BTS operator alias list failed",
            "nie udało się pobrać aliasów MNC",
            error,
        )
    })
}

/// Create a new alias or replace the existing `(mcc, mnc)` row.
///
/// Upsert is intentional: the primary key is the operator identity, and an
/// admin correcting a mapping should not have to delete the old row first.
pub async fn upsert_operator_alias(
    pool: &PgPool,
    alias: &NewOperatorAlias,
) -> Result<BtsOperatorAlias, ApiError> {
    sqlx::query_as::<_, BtsOperatorAlias>(
        "INSERT INTO bts_operator_mnc_aliases
             (mcc, mnc, operator_key, operator_name, source_key, is_active,
              created_by)
         VALUES ($1, $2, $3, $4, 'ADMIN', $5, $6)
         ON CONFLICT (mcc, mnc) DO UPDATE SET
             operator_key = EXCLUDED.operator_key,
             operator_name = EXCLUDED.operator_name,
             source_key = 'ADMIN',
             is_active = EXCLUDED.is_active,
             updated_at = now()
         RETURNING mcc, mnc, operator_key, operator_name, source_key, is_active,
                   created_by, created_at, updated_at",
    )
    .bind(alias.mcc)
    .bind(alias.mnc)
    .bind(&alias.operator_key)
    .bind(alias.operator_name.as_deref())
    .bind(alias.is_active)
    .bind(alias.created_by)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts operator alias upsert",
            "BTS operator alias upsert failed",
            "nie udało się zapisać aliasu MNC",
            error,
        )
    })
}

/// Apply a partial update and return the refreshed alias.
pub async fn update_operator_alias(
    pool: &PgPool,
    mcc: i16,
    mnc: i16,
    changes: &OperatorAliasChanges,
) -> Result<Option<BtsOperatorAlias>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("UPDATE bts_operator_mnc_aliases SET ");
    let mut comma = false;

    if let Some(operator_key) = changes.operator_key.as_deref() {
        if comma {
            query.push(", ");
        }
        query.push("operator_key = ");
        query.push_bind(operator_key);
        comma = true;
    }

    if let Some(operator_name) = changes.operator_name.as_ref().map(Option::as_deref) {
        if comma {
            query.push(", ");
        }
        query.push("operator_name = ");
        match operator_name {
            Some(value) => {
                query.push_bind(value);
            }
            None => {
                query.push("NULL");
            }
        }
        comma = true;
    }

    if let Some(is_active) = changes.is_active {
        if comma {
            query.push(", ");
        }
        query.push("is_active = ");
        query.push_bind(is_active);
        comma = true;
    }

    if comma {
        query.push(", ");
    }
    query.push("updated_at = now()");
    query.push(" WHERE mcc = ");
    query.push_bind(mcc);
    query.push(" AND mnc = ");
    query.push_bind(mnc);
    query.push(" RETURNING ");
    query.push(ALIAS_COLUMNS);

    query
        .build_query_as::<BtsOperatorAlias>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "admin bts operator alias update",
                "BTS operator alias update failed",
                "nie udało się zapisać aliasu MNC",
                error,
            )
        })
}

/// Hard-delete one alias. Returns `false` when it does not exist.
pub async fn delete_operator_alias(pool: &PgPool, mcc: i16, mnc: i16) -> Result<bool, ApiError> {
    let deleted = sqlx::query("DELETE FROM bts_operator_mnc_aliases WHERE mcc = $1 AND mnc = $2")
        .bind(mcc)
        .bind(mnc)
        .execute(pool)
        .await
        .map_err(|error| {
            query_error(
                "admin bts operator alias delete",
                "BTS operator alias delete failed",
                "nie udało się usunąć aliasu MNC",
                error,
            )
        })?
        .rows_affected();

    Ok(deleted > 0)
}

/// A validated create payload for a match override.
pub struct NewMatchOverride {
    pub cell_site_id: i64,
    pub action: &'static str,
    pub target_site_key: Option<String>,
    pub reason: String,
    pub created_by: Option<uuid::Uuid>,
}

/// Every active override, newest first. Revoked rows are audit history and
/// stay out of the list.
pub async fn list_active_match_overrides(pool: &PgPool) -> Result<Vec<BtsMatchOverride>, ApiError> {
    sqlx::query_as::<_, BtsMatchOverride>(
        "SELECT id, cell_site_id, action, target_site_key, reason, created_by,
                created_at, revoked_at, revoked_by
           FROM bts_match_overrides
          WHERE revoked_at IS NULL
          ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts match override list",
            "BTS match override list failed",
            "nie udało się pobrać nadpisań BTS",
            error,
        )
    })
}

/// Create an active override. One active override per cell is enforced by the
/// partial unique index; a conflict becomes a 409 so the admin first revokes
/// the existing decision.
pub async fn create_match_override(
    pool: &PgPool,
    override_row: &NewMatchOverride,
) -> Result<BtsMatchOverride, ApiError> {
    sqlx::query_as::<_, BtsMatchOverride>(
        "INSERT INTO bts_match_overrides
             (cell_site_id, action, target_site_key, reason, created_by)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, cell_site_id, action, target_site_key, reason,
                   created_by, created_at, revoked_at, revoked_by",
    )
    .bind(override_row.cell_site_id)
    .bind(override_row.action)
    .bind(override_row.target_site_key.as_deref())
    .bind(&override_row.reason)
    .bind(override_row.created_by)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        if error
            .as_database_error()
            .and_then(|database_error| database_error.code())
            .is_some_and(|code| code == "23505")
        {
            return ApiError::conflict(
                "aktywne nadpisanie dla tej komórki już istnieje — najpierw je cofnij",
            );
        }
        query_error(
            "admin bts match override create",
            "BTS match override create failed",
            "nie udało się zapisać nadpisania BTS",
            error,
        )
    })
}

/// Soft-revoke one active override. Returns `false` when it does not exist or
/// is already revoked.
pub async fn revoke_match_override(
    pool: &PgPool,
    id: i64,
    revoked_by: uuid::Uuid,
) -> Result<bool, ApiError> {
    let revoked = sqlx::query(
        "UPDATE bts_match_overrides
            SET revoked_at = now(), revoked_by = $2
          WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(revoked_by)
    .execute(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts match override revoke",
            "BTS match override revoke failed",
            "nie udało się cofnąć nadpisania BTS",
            error,
        )
    })?
    .rows_affected();

    Ok(revoked > 0)
}

/// One active OpenCelliD observation, reduced to the fields the override
/// validator and the matcher use to resolve operator/radio compatibility.
pub struct OverrideCell {
    pub radio: String,
    pub mnc: Option<i16>,
}

/// Whether a `MATCH` override target is applicable under the matcher's
/// operator/technology policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOverrideTarget {
    Compatible,
    /// Not a current derived `uke:` site.
    Missing,
    /// A current `uke:` site the matcher would always skip.
    Incompatible,
}

/// The active OpenCelliD observation behind an override, or `None` when the id
/// is unknown or inactive.
pub async fn active_opencellid_cell(
    pool: &PgPool,
    cell_site_id: i64,
) -> Result<Option<OverrideCell>, ApiError> {
    let row: Option<(String, Option<i16>)> = sqlx::query_as(
        "SELECT radio, mnc FROM cell_sites
          WHERE id = $1 AND source_key = 'OPENCELLID' AND active",
    )
    .bind(cell_site_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts override cell check",
            "BTS override cell check failed",
            "nie udało się sprawdzić komórki BTS",
            error,
        )
    })?;

    Ok(row.map(|(radio, mnc)| OverrideCell { radio, mnc }))
}

/// The cell operator as the matcher resolves it: an active MCC 260 admin alias
/// first, then the verified built-in map. Unsupported alias keys are ignored
/// defensively, exactly like the matcher's loader.
async fn cell_operator_key(pool: &PgPool, mnc: Option<i16>) -> Result<String, ApiError> {
    let Some(mnc) = mnc else {
        return Ok("unknown".to_string());
    };

    let alias: Option<String> = sqlx::query_scalar(
        "SELECT operator_key FROM bts_operator_mnc_aliases
          WHERE mcc = 260 AND mnc = $1 AND is_active",
    )
    .bind(mnc)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts override cell operator",
            "BTS override cell operator check failed",
            "nie udało się sprawdzić operatora komórki BTS",
            error,
        )
    })?;

    if let Some(alias) = alias.filter(|key| OPERATOR_KEYS.contains(&key.as_str())) {
        return Ok(alias);
    }

    Ok(operator_key_for_mnc(Some(mnc)).to_string())
}

/// Validates a `MATCH` target with the same policy the matcher applies: the
/// target must be a current `uke:` site whose operator key equals the cell
/// operator (active MCC 260 alias first, built-in map fallback) and whose live
/// UKE technologies are compatible with the cell radio. Distance is not gated:
/// the matcher deliberately applies a manual match at any distance and only
/// uses the distance/range formula for its confidence.
pub async fn check_match_override_target(
    pool: &PgPool,
    cell: &OverrideCell,
    target_site_key: &str,
) -> Result<MatchOverrideTarget, ApiError> {
    let target_operator: Option<String> = sqlx::query_scalar(
        "SELECT operator_key FROM bts_sites
          WHERE site_key = $1 AND site_key LIKE 'uke:%'",
    )
    .bind(target_site_key)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts override target check",
            "BTS override target check failed",
            "nie udało się sprawdzić celu nadpisania BTS",
            error,
        )
    })?;

    let Some(target_operator) = target_operator else {
        return Ok(MatchOverrideTarget::Missing);
    };

    let live_techs: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(
                    (SELECT array_agg(DISTINCT tech ORDER BY tech)
                       FROM (
                           SELECT n.network_type AS tech
                             FROM bts_site_members m
                             JOIN network_sites n ON n.id = m.network_site_id
                            WHERE m.site_key = $1
                              AND m.source_key = 'UKE'
                              AND n.status IN ('ACTIVE', 'EXPIRED')
                       ) live_techs),
                    ARRAY[]::text[]
                )",
    )
    .bind(target_site_key)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts override target technologies",
            "BTS override target technology check failed",
            "nie udało się sprawdzić technologii celu nadpisania BTS",
            error,
        )
    })?;

    let cell_operator = cell_operator_key(pool, cell.mnc).await?;
    let cell_radio = cell.radio.trim().to_ascii_uppercase();
    let compatible = cell_operator != "unknown"
        && target_operator == cell_operator
        && live_techs
            .iter()
            .any(|tech| technologies_compatible(tech, &cell_radio));

    Ok(if compatible {
        MatchOverrideTarget::Compatible
    } else {
        MatchOverrideTarget::Incompatible
    })
}

#[derive(Debug, sqlx::FromRow)]
struct AmbiguousCellRow {
    cell_site_id: i64,
    radio: String,
    mcc: i16,
    mnc: Option<i16>,
    lac: Option<i64>,
    cid: Option<i64>,
    range_m: Option<i32>,
    samples: Option<i32>,
    lat: Option<f64>,
    lon: Option<f64>,
    operator_key: String,
}

#[derive(Debug, sqlx::FromRow)]
struct AmbiguousCandidateRow {
    cell_site_id: i64,
    site_key: String,
    operator_key: String,
    distance_m: f64,
    network_types: Vec<String>,
    permit_number: Option<String>,
    site_ref: Option<String>,
}

/// The ambiguous review queue: every gated-visible AMBIGUOUS cell with its
/// compatible candidate UKE sites inside the matcher radius and its active
/// override, if any. Gating the BTS or OpenCelliD source empties the list;
/// `cell_sites.raw` and raw `network_sites` fields are never selected.
pub async fn list_ambiguous_cells(pool: &PgPool) -> Result<BtsAmbiguousResponse, ApiError> {
    let cells: Vec<AmbiguousCellRow> = sqlx::query_as(
        "SELECT c.id AS cell_site_id, c.radio, c.mcc, c.mnc, c.lac, c.cid,
                c.range_m, c.samples,
                ST_Y(c.location::geometry)::float8 AS lat,
                ST_X(c.location::geometry)::float8 AS lon,
                s.operator_key
           FROM bts_sites s
           JOIN bts_site_members m
             ON m.site_key = s.site_key AND m.source_key = 'OPENCELLID'
           JOIN cell_sites c ON c.id = m.cell_site_id AND c.active
          WHERE s.match_state = 'AMBIGUOUS'
            AND c.location IS NOT NULL
            AND EXISTS (
                SELECT 1 FROM source_catalog bts
                WHERE bts.key = 'BTS_MATCH'
                  AND bts.enabled
                  AND bts.license_status = 'approved'
            )
            AND EXISTS (
                SELECT 1 FROM source_catalog opencellid
                WHERE opencellid.key = 'OPENCELLID'
                  AND opencellid.enabled
                  AND opencellid.license_status = 'approved'
            )
          ORDER BY c.id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts ambiguous cells",
            "BTS ambiguous cell query failed",
            "nie udało się pobrać kolejki BTS",
            error,
        )
    })?;

    let cell_ids: Vec<i64> = cells.iter().map(|cell| cell.cell_site_id).collect();
    if cell_ids.is_empty() {
        return Ok(BtsAmbiguousResponse { cells: Vec::new() });
    }

    let candidates: Vec<AmbiguousCandidateRow> = sqlx::query_as(
        "SELECT c.id AS cell_site_id,
                s.site_key,
                s.operator_key,
                ST_Distance(s.location, c.location)::float8 AS distance_m,
                COALESCE(
                    (SELECT array_agg(DISTINCT tech ORDER BY tech)
                       FROM (
                           SELECT n.network_type AS tech
                             FROM bts_site_members m
                             JOIN network_sites n ON n.id = m.network_site_id
                            WHERE m.site_key = s.site_key
                              AND m.source_key = 'UKE'
                              AND n.status IN ('ACTIVE', 'EXPIRED')
                       ) live_techs),
                    ARRAY[]::text[]
                ) AS network_types,
                (SELECT n.permit_number
                   FROM bts_site_members m
                   JOIN network_sites n ON n.id = m.network_site_id
                  WHERE m.site_key = s.site_key AND m.source_key = 'UKE'
                  ORDER BY n.id LIMIT 1) AS permit_number,
                (SELECT n.site_ref
                   FROM bts_site_members m
                   JOIN network_sites n ON n.id = m.network_site_id
                  WHERE m.site_key = s.site_key AND m.source_key = 'UKE'
                  ORDER BY n.id LIMIT 1) AS site_ref
           FROM cell_sites c
           JOIN bts_sites s
             ON s.site_key LIKE 'uke:%'
            AND s.location IS NOT NULL
            AND ST_DWithin(s.location, c.location, $2)
          WHERE c.id = ANY($1)
            AND c.active
          ORDER BY c.id, ST_Distance(s.location, c.location) ASC, s.site_key",
    )
    .bind(cell_ids.as_slice())
    .bind(CANDIDATE_RADIUS_M)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts ambiguous candidates",
            "BTS ambiguous candidate query failed",
            "nie udało się pobrać kandydatów BTS",
            error,
        )
    })?;

    let overrides: Vec<BtsMatchOverride> = sqlx::query_as::<_, BtsMatchOverride>(
        "SELECT id, cell_site_id, action, target_site_key, reason, created_by,
                created_at, revoked_at, revoked_by
           FROM bts_match_overrides
          WHERE revoked_at IS NULL AND cell_site_id = ANY($1)
          ORDER BY id",
    )
    .bind(cell_ids.as_slice())
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts ambiguous overrides",
            "BTS ambiguous override query failed",
            "nie udało się pobrać nadpisań BTS",
            error,
        )
    })?;

    let candidates_by_cell: BTreeMap<i64, Vec<AmbiguousCandidateRow>> = candidates
        .into_iter()
        .fold(BTreeMap::new(), |mut map, row| {
            map.entry(row.cell_site_id).or_default().push(row);
            map
        });
    let override_by_cell: BTreeMap<i64, BtsMatchOverride> = overrides
        .into_iter()
        .map(|override_row| (override_row.cell_site_id, override_row))
        .collect();

    let mut response_cells = Vec::with_capacity(cells.len());
    for cell in cells {
        let compatible: Vec<BtsAmbiguousCandidate> = candidates_by_cell
            .get(&cell.cell_site_id)
            .into_iter()
            .flatten()
            .filter(|candidate| {
                candidate.operator_key == cell.operator_key
                    && candidate
                        .network_types
                        .iter()
                        .any(|tech| technologies_compatible(tech, &cell.radio))
            })
            .map(|candidate| BtsAmbiguousCandidate {
                site_key: candidate.site_key.clone(),
                operator_key: candidate.operator_key.clone(),
                distance_m: candidate.distance_m.round() as i64,
                network_types: candidate.network_types.clone(),
                permit_number: candidate.permit_number.clone(),
                site_ref: candidate.site_ref.clone(),
            })
            .collect();

        let location = match (cell.lat, cell.lon) {
            (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
            _ => None,
        };

        response_cells.push(BtsAmbiguousCell {
            cell_site_id: cell.cell_site_id,
            mcc: cell.mcc,
            mnc: cell.mnc,
            lac: cell.lac,
            cid: cell.cid,
            radio: cell.radio,
            range_m: cell.range_m,
            samples: cell.samples,
            location,
            active_override: override_by_cell.get(&cell.cell_site_id).cloned(),
            candidates: compatible,
        });
    }

    Ok(BtsAmbiguousResponse {
        cells: response_cells,
    })
}

/// The derived source key of the admin overview.
pub const OVERVIEW_SOURCE_KEY: &str = "BTS_MATCH";
/// The physical-observation source the ambiguous queue also gates on.
pub const OVERVIEW_OPENCELLID_KEY: &str = "OPENCELLID";
/// The matcher worker key of the admin overview.
pub const OVERVIEW_WORKER_KEY: &str = "bts-matcher";

#[derive(Debug, sqlx::FromRow)]
struct OverviewRow {
    source_enabled: bool,
    license_status: Option<String>,
    opencellid_enabled: bool,
    opencellid_license_status: Option<String>,
    worker_enabled: bool,
    worker_status: String,
    has_run: bool,
    last_started_at: Option<DateTime<Utc>>,
    last_finished_at: Option<DateTime<Utc>>,
    worker_last_success_at: Option<DateTime<Utc>>,
    worker_last_error: Option<String>,
    bts_canonical_sites: i64,
    bts_matched_sites: i64,
    bts_ambiguous_sites: i64,
    opencellid_cells: i64,
    active_overrides: i64,
    active_operator_aliases: i64,
    last_matcher_success_at: Option<DateTime<Utc>>,
    last_matcher_failure_at: Option<DateTime<Utc>>,
}

/// The read-only admin BTS overview (D19) in one snapshot query.
///
/// The anchor row always exists, so an empty database answers with a disabled
/// source, an `UNKNOWN` worker that has never run, and zero counts instead of
/// a 404. Both gates are read raw from `source_catalog`: `BTS_MATCH` in
/// `source` and the physical `OPENCELLID` source in `opencellid_source`.
/// Counts reuse `DataStatusCounts` semantics: all current `bts_sites`
/// rows, matched/ambiguous by `match_state`, and active physical OpenCelliD
/// rows regardless of the source gate. Worker state mirrors `WorkerStatus`
/// (catalog joined with the latest heartbeat). The top-level success/failure
/// timestamps come from the `worker_runs` history — the newest finished `OK`
/// resp. `FAILED` run — falling back to the heartbeat/freshness timestamps
/// when no run row exists. Only derived counts and worker/source metadata are
/// selected; raw `cell_sites.raw` and `network_sites` payloads never are.
pub async fn load_bts_overview(pool: &PgPool) -> Result<BtsOverviewResponse, ApiError> {
    let row = sqlx::query_as::<_, OverviewRow>(
        "SELECT \
             COALESCE((SELECT enabled FROM source_catalog WHERE key = 'BTS_MATCH'), false) \
                 AS source_enabled, \
             (SELECT license_status FROM source_catalog WHERE key = 'BTS_MATCH') \
                 AS license_status, \
             COALESCE((SELECT enabled FROM source_catalog WHERE key = 'OPENCELLID'), false) \
                 AS opencellid_enabled, \
             (SELECT license_status FROM source_catalog WHERE key = 'OPENCELLID') \
                 AS opencellid_license_status, \
             COALESCE(w.enabled, false) AS worker_enabled, \
             COALESCE(h.status, 'UNKNOWN') AS worker_status, \
             (h.worker IS NOT NULL) AS has_run, \
             h.last_started_at, h.last_finished_at, \
             h.last_success_at AS worker_last_success_at, \
             h.last_error AS worker_last_error, \
             (SELECT count(*) FROM bts_sites) AS bts_canonical_sites, \
             (SELECT count(*) FROM bts_sites WHERE match_state = 'MATCHED') \
                 AS bts_matched_sites, \
             (SELECT count(*) FROM bts_sites WHERE match_state = 'AMBIGUOUS') \
                 AS bts_ambiguous_sites, \
             (SELECT count(*) FROM cell_sites \
              WHERE source_key = 'OPENCELLID' AND active) AS opencellid_cells, \
             (SELECT count(*) FROM bts_match_overrides WHERE revoked_at IS NULL) \
                 AS active_overrides, \
             (SELECT count(*) FROM bts_operator_mnc_aliases \
              WHERE is_active AND mcc = 260) \
                 AS active_operator_aliases, \
             COALESCE( \
                 (SELECT max(COALESCE(finished_at, started_at)) FROM worker_runs \
                  WHERE worker = 'bts-matcher' AND status = 'OK'), \
                 h.last_success_at, f.last_success_at \
             ) AS last_matcher_success_at, \
             COALESCE( \
                 (SELECT max(COALESCE(finished_at, started_at)) FROM worker_runs \
                  WHERE worker = 'bts-matcher' AND status = 'FAILED'), \
                 CASE WHEN h.status = 'FAILED' THEN h.last_finished_at END \
             ) AS last_matcher_failure_at \
         FROM (SELECT 1 AS anchor) a \
         LEFT JOIN source_freshness f ON f.source_key = 'BTS_MATCH' \
         LEFT JOIN worker_catalog w ON w.worker = 'bts-matcher' \
         LEFT JOIN worker_heartbeats h ON h.worker = 'bts-matcher'",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts overview",
            "BTS overview query failed",
            "nie udało się pobrać przeglądu BTS",
            error,
        )
    })?;

    Ok(BtsOverviewResponse {
        source: BtsOverviewSource {
            key: OVERVIEW_SOURCE_KEY.to_string(),
            enabled: row.source_enabled,
            license_status: row.license_status,
        },
        opencellid_source: BtsOverviewSource {
            key: OVERVIEW_OPENCELLID_KEY.to_string(),
            enabled: row.opencellid_enabled,
            license_status: row.opencellid_license_status,
        },
        worker: BtsOverviewWorker {
            worker: OVERVIEW_WORKER_KEY.to_string(),
            status: row.worker_status,
            enabled: row.worker_enabled,
            has_run: row.has_run,
            last_started_at: row.last_started_at,
            last_finished_at: row.last_finished_at,
            last_success_at: row.worker_last_success_at,
            last_error: row.worker_last_error,
        },
        counts: BtsOverviewCounts {
            bts_canonical_sites: row.bts_canonical_sites,
            bts_matched_sites: row.bts_matched_sites,
            bts_ambiguous_sites: row.bts_ambiguous_sites,
            opencellid_cells: row.opencellid_cells,
        },
        active_overrides: row.active_overrides,
        active_operator_aliases: row.active_operator_aliases,
        last_matcher_success_at: row.last_matcher_success_at,
        last_matcher_failure_at: row.last_matcher_failure_at,
    })
}
