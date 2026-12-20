//! Admin network curation, data-quality overview, import-run history,
//! deterministic conflict candidates, and gated/curated exports.
//!
//! Public API/MVT queries share [`visible_clause`] and [`approximate_clause`]
//! so SUPPRESS hides rows, MERGE hides the source entity (the target stays
//! visible and detail lookups resolve to it), and APPROXIMATE hides exact
//! locations. [`resolve_public_id`] follows active MERGE rules for detail
//! endpoints. Public responses never select rule reasons or actors.
//!
//! Admin responses and exports expose only allowlisted public fields: no raw
//! payloads, contacts, addresses, postcodes, e-mail/phone fields, IP/UUID
//! columns, consent references, API-key env names/values, or secrets.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, PgPool, QueryBuilder, Row};
use uuid::Uuid;

use super::query_error;
use crate::error::ApiError;
use crate::models::{
    NetworkAdminOverview, NetworkConflictCandidate, NetworkConflictEntity,
    NetworkCurationCreateRequest, NetworkCurationRule, NetworkImportRunSummary,
    NetworkSourceHealth, Page,
};

pub const CURATION_ACTIONS: [&str; 4] = ["SUPPRESS", "MERGE", "APPROXIMATE", "DISMISS_CONFLICT"];
pub const CURATION_ENTITY_TYPES: [&str; 8] = [
    "CITY", "FACILITY", "IXP", "OPERATOR", "ROUTE", "LANDING", "ASN", "CONFLICT",
];
pub const IMPORT_STATUSES: [&str; 3] = ["RUNNING", "SUCCEEDED", "FAILED"];
pub const AUDIT_CURATION_CREATE: &str = "NETWORK_CURATION_CREATE";
pub const AUDIT_CURATION_REMOVE: &str = "NETWORK_CURATION_REMOVE";
pub const AUDIT_CURATION_TARGET_TYPE: &str = "network_curation_rules";
pub const MAX_EXPORT_ROWS: usize = 100_000;
const RECENT_IMPORT_RUNS_LIMIT: i64 = 10;
const MAX_CONFLICTS: usize = 100;

/// SQL predicate: entity row is not the source of an active SUPPRESS/MERGE.
pub fn visible_clause(entity_type: &str, id_expr: &str) -> String {
    debug_assert!(CURATED_IMAGE_TYPES.contains(&entity_type));
    format!(
        "NOT EXISTS (SELECT 1 FROM network_curation_rules ncr_vis \
         WHERE ncr_vis.active AND ncr_vis.entity_type = '{entity_type}' \
           AND ncr_vis.entity_id = {id_expr} \
           AND ncr_vis.action IN ('SUPPRESS','MERGE'))"
    )
}

/// SQL predicate: entity row has an active APPROXIMATE rule.
pub fn approximate_clause(entity_type: &str, id_expr: &str) -> String {
    debug_assert!(CURATED_IMAGE_TYPES.contains(&entity_type));
    format!(
        "EXISTS (SELECT 1 FROM network_curation_rules ncr_approx \
         WHERE ncr_approx.active AND ncr_approx.entity_type = '{entity_type}' \
           AND ncr_approx.entity_id = {id_expr} \
           AND ncr_approx.action = 'APPROXIMATE')"
    )
}

/// SQL expression resolving a public entity id through one active MERGE rule
/// (falls back to the input id when no merge applies).
pub fn resolved_target_sql(entity_type: &str, id_expr: &str) -> String {
    debug_assert!(CURATED_IMAGE_TYPES.contains(&entity_type));
    format!(
        "COALESCE((SELECT ncr_resolved.target_id FROM network_curation_rules ncr_resolved \
         WHERE ncr_resolved.active AND ncr_resolved.entity_type = '{entity_type}' \
           AND ncr_resolved.entity_id = {id_expr} AND ncr_resolved.action = 'MERGE' \
         ORDER BY ncr_resolved.id LIMIT 1), {id_expr})"
    )
}

/// Shared source-catalog gate predicate including written-consent evidence.
pub fn source_gate_condition(alias: &str) -> String {
    format!(
        "{alias}.enabled AND {alias}.license_status = 'approved' AND (\
         NOT {alias}.consent_required OR (\
             {alias}.consent_reference IS NOT NULL \
             AND btrim({alias}.consent_reference) <> '' \
             AND {alias}.consent_date IS NOT NULL))"
    )
}

const CURATED_IMAGE_TYPES: [&str; 7] = [
    "CITY", "FACILITY", "IXP", "OPERATOR", "ROUTE", "LANDING", "ASN",
];

pub fn push_visible(query: &mut QueryBuilder<Postgres>, entity_type: &str, id_expr: &str) {
    query.push(" AND ");
    query.push(visible_clause(entity_type, id_expr));
}

pub fn push_approximate(query: &mut QueryBuilder<Postgres>, entity_type: &str, id_expr: &str) {
    query.push(approximate_clause(entity_type, id_expr));
}

/// Resolution of a public entity id through active curation rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicEntityResolution {
    Hidden,
    Visible(i64),
}

/// Resolves active MERGE chains and suppression for a public detail endpoint.
pub async fn resolve_public_entity(
    pool: &PgPool,
    entity_type: &str,
    id: i64,
) -> Result<PublicEntityResolution, ApiError> {
    let mut current = id;
    let mut visited = HashSet::new();
    for _ in 0..16 {
        if !visited.insert(current) {
            return Ok(PublicEntityResolution::Hidden);
        }
        let row = sqlx::query_as::<_, (bool, Option<i64>)>(
            "SELECT COALESCE(bool_or(action = 'SUPPRESS'), false),
                    (array_agg(target_id ORDER BY id) FILTER (WHERE action = 'MERGE'))[1]
             FROM network_curation_rules
             WHERE active AND entity_type = $1 AND entity_id = $2
               AND action IN ('SUPPRESS', 'MERGE')",
        )
        .bind(entity_type)
        .bind(current)
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "network curation detail resolution",
                "network curation detail resolution failed",
                "network data unavailable",
                error,
            )
        })?;
        if row.0 {
            return Ok(PublicEntityResolution::Hidden);
        }
        match row.1 {
            Some(target) if target != current => current = target,
            Some(_) => return Ok(PublicEntityResolution::Hidden),
            None => return Ok(PublicEntityResolution::Visible(current)),
        }
    }
    Ok(PublicEntityResolution::Hidden)
}

/// Convenience wrapper used by detail loaders: `None` when hidden/suppressed,
/// otherwise the resolved (possibly merged target) id.
pub async fn resolve_public_id(
    pool: &PgPool,
    entity_type: &str,
    id: i64,
) -> Result<Option<i64>, ApiError> {
    Ok(match resolve_public_entity(pool, entity_type, id).await? {
        PublicEntityResolution::Hidden => None,
        PublicEntityResolution::Visible(resolved) => Some(resolved),
    })
}

// ---------------------------------------------------------------------------
// Admin overview and import runs.
// ---------------------------------------------------------------------------

const SOURCE_HEALTH_SQL: &str = "\
    SELECT s.key, s.name, s.category, s.license, s.attribution, s.terms_url,
           s.enabled, s.license_status, s.consent_required, s.data_freshness,
           s.stale_after_secs::bigint AS stale_after_secs,
           f.last_success_at,
           (
               (
                   NOT s.consent_required
                   OR (
                       s.consent_reference IS NOT NULL
                       AND btrim(s.consent_reference) <> ''
                       AND s.consent_date IS NOT NULL
                   )
               )
               AND (
                   s.key <> 'IODA'
                   OR (
                       s.consent_reference IS NOT NULL
                       AND btrim(s.consent_reference) <> ''
                       AND s.consent_date IS NOT NULL
                   )
               )
               AND (
                   s.key <> 'IXP_TRAFFIC_OPTIONAL'
                   OR (
                       s.consent_reference IS NOT NULL
                       AND btrim(s.consent_reference) <> ''
                       AND s.consent_date IS NOT NULL
                   )
               )
           ) AS consent_ok,
           (
               (SELECT count(*) FROM network_cities t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_city_boundaries t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_facilities t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_ixps t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_operators t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_routes t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_landing_points t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_country_bandwidth t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_performance_samples t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_asns t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_prefixes t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_peering_edges t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_routing_observations t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_outage_events t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_network_metrics t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_ixp_traffic_samples t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_coverage_units t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_coverage_stats t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_facility_energy t WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_facility_context t WHERE t.source_key = s.key AND t.active)
             + CASE WHEN s.key = 'OSM' THEN
                   (SELECT count(*) FROM external_sites t WHERE t.source = 'OSM')
               ELSE 0 END
           ) AS record_count
    FROM source_catalog s
    LEFT JOIN source_freshness f ON f.source_key = s.key
    WHERE s.category = 'NETWORK_INFRA' OR s.key IN ('OSM', 'EMODNET_HA')
    ORDER BY s.key";

#[derive(Debug, sqlx::FromRow)]
struct SourceHealthRow {
    key: String,
    name: String,
    category: String,
    license: Option<String>,
    attribution: Option<String>,
    terms_url: Option<String>,
    enabled: bool,
    license_status: String,
    consent_required: bool,
    data_freshness: String,
    stale_after_secs: Option<i64>,
    last_success_at: Option<DateTime<Utc>>,
    consent_ok: bool,
    record_count: i64,
}

/// Deterministic freshness classification from catalog stale window + last
/// success timestamp.
pub fn freshness_status(
    last_success_at: Option<DateTime<Utc>>,
    stale_after_secs: Option<i64>,
    now: DateTime<Utc>,
) -> (&'static str, Option<i64>) {
    let age_seconds = last_success_at.map(|last| (now - last).num_seconds().max(0));
    match (last_success_at, stale_after_secs) {
        (Some(_), Some(stale_after)) if stale_after > 0 => {
            let age = age_seconds.unwrap_or(0);
            if age <= stale_after {
                ("FRESH", age_seconds)
            } else {
                ("STALE", age_seconds)
            }
        }
        _ => ("UNKNOWN", age_seconds),
    }
}

pub async fn load_overview(pool: &PgPool) -> Result<NetworkAdminOverview, ApiError> {
    let generated_at = Utc::now();
    let rows = sqlx::query_as::<_, SourceHealthRow>(SOURCE_HEALTH_SQL)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network admin overview sources",
                "network admin overview source query failed",
                "network overview unavailable",
                error,
            )
        })?;

    let sources = rows
        .into_iter()
        .map(|row| {
            let (status, age_seconds) =
                freshness_status(row.last_success_at, row.stale_after_secs, generated_at);
            let data_available = row.enabled
                && row.license_status == "approved"
                && row.consent_ok
                && row.record_count > 0;
            NetworkSourceHealth {
                key: row.key,
                name: row.name,
                category: row.category,
                license: row.license,
                attribution: row.attribution,
                terms_url: row.terms_url,
                enabled: row.enabled,
                license_status: row.license_status,
                consent_required: row.consent_required,
                data_freshness: row.data_freshness,
                last_success_at: row.last_success_at,
                stale_after_secs: row.stale_after_secs,
                freshness_status: status.to_string(),
                age_seconds,
                record_count: row.record_count,
                data_available,
                notes: None,
            }
        })
        .collect();

    let import_runs_recent =
        list_import_runs(pool, None, None, RECENT_IMPORT_RUNS_LIMIT, 0).await?;
    let conflicts = load_conflict_candidates(pool).await?;
    let rules_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_curation_rules WHERE active")
            .fetch_one(pool)
            .await
            .map_err(|error| {
                query_error(
                    "network admin overview rules count",
                    "network admin overview rules count failed",
                    "network overview unavailable",
                    error,
                )
            })?;

    Ok(NetworkAdminOverview {
        generated_at,
        sources,
        import_runs_recent: import_runs_recent.items,
        conflicts_count: conflicts.len() as i64,
        rules_count,
    })
}

#[derive(Debug, sqlx::FromRow)]
struct RawImportRun {
    id: i64,
    source_key: String,
    import_kind: String,
    dataset_name: String,
    dataset_version: Option<String>,
    file_sha256: Option<String>,
    record_counts: Value,
    status: String,
    error: Option<String>,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
}

/// Sanitizes an import-run error: URLs, e-mail addresses and
/// secret/token/password values never reach the admin API response.
pub fn sanitize_import_error(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    fn is_secret_keyword(token: &str) -> Option<bool> {
        const KEYWORDS: [&str; 8] = [
            "password",
            "passwd",
            "secret",
            "token",
            "api_key",
            "apikey",
            "authorization",
            "bearer",
        ];
        for keyword in KEYWORDS {
            if token == keyword {
                return Some(true);
            }
            if token.starts_with(keyword)
                && token
                    .as_bytes()
                    .get(keyword.len())
                    .is_some_and(|byte| matches!(byte, b'=' | b':'))
            {
                // A trailing separator with no value still redacts the next token.
                return Some(token.len() == keyword.len() + 1);
            }
        }
        None
    }

    let mut out = String::new();
    let mut redact_next = false;
    for token in raw.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        let replacement = if redact_next {
            redact_next = false;
            if lower == "bearer" || is_secret_keyword(&lower) == Some(true) {
                redact_next = true;
            }
            "[redacted]".to_string()
        } else if let Some(exact) = is_secret_keyword(&lower) {
            if exact {
                redact_next = true;
            }
            "[redacted]".to_string()
        } else if token.contains('@') {
            "[redacted]".to_string()
        } else if lower.contains("://")
            || lower.starts_with("http:")
            || lower.starts_with("https:")
            || lower.starts_with("www.")
        {
            "[url]".to_string()
        } else if lower.contains("token=")
            || lower.contains("token:")
            || lower.contains("password=")
            || lower.contains("password:")
            || lower.contains("secret=")
            || lower.contains("secret:")
            || lower.contains("passwd=")
            || lower.contains("passwd:")
            || lower.contains("api_key=")
            || lower.contains("api_key:")
            || lower.contains("apikey=")
            || lower.contains("apikey:")
        {
            "[redacted]".to_string()
        } else {
            token.to_string()
        };
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&replacement);
    }

    let mut result: String = out.trim().chars().take(500).collect();
    while result.ends_with(' ') {
        result.pop();
    }
    if result.is_empty() {
        None
    } else {
        Some(result)
    }
}

fn map_import_run(row: RawImportRun) -> NetworkImportRunSummary {
    NetworkImportRunSummary {
        id: row.id,
        source_key: row.source_key,
        import_kind: row.import_kind,
        dataset_name: row.dataset_name,
        dataset_version: row.dataset_version,
        file_sha256: row.file_sha256.map(|value| value.trim().to_string()),
        record_counts: row.record_counts,
        status: row.status,
        error: sanitize_import_error(row.error.as_deref()),
        started_at: row.started_at,
        finished_at: row.finished_at,
    }
}

/// Lists import runs newest first (`started_at DESC, id DESC`) with exact
/// source/status filters and pagination bounds supplied by the route.
pub async fn list_import_runs(
    pool: &PgPool,
    source: Option<&str>,
    status: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Page<NetworkImportRunSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT id, source_key, import_kind, dataset_name, dataset_version,
                file_sha256, record_counts, status, error, started_at, finished_at
         FROM network_import_runs WHERE TRUE",
    );
    if let Some(source) = source {
        query.push(" AND source_key = ");
        query.push_bind(source.to_string());
    }
    if let Some(status) = status {
        query.push(" AND status = ");
        query.push_bind(status.to_string());
    }
    query.push(" ORDER BY started_at DESC, id DESC LIMIT ");
    query.push_bind(limit);
    query.push(" OFFSET ");
    query.push_bind(offset);

    let rows = query
        .build_query_as::<RawImportRun>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network import runs list",
                "network import runs list failed",
                "network import runs unavailable",
                error,
            )
        })?;

    let mut count =
        QueryBuilder::<Postgres>::new("SELECT count(*) FROM network_import_runs WHERE TRUE");
    if let Some(source) = source {
        count.push(" AND source_key = ");
        count.push_bind(source.to_string());
    }
    if let Some(status) = status {
        count.push(" AND status = ");
        count.push_bind(status.to_string());
    }
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "network import runs count",
                "network import runs count failed",
                "network import runs unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(map_import_run).collect(),
        total,
        limit,
        offset,
    })
}

// ---------------------------------------------------------------------------
// Deterministic conflict candidates.
// ---------------------------------------------------------------------------

fn conflict_key(entity_type: &str, ids: &[i64], normalized_key: &str) -> String {
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    let ids_text = sorted
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let digest = Sha256::digest(format!("{entity_type}|{ids_text}|{normalized_key}").as_bytes());
    hex::encode(digest)
}

fn sorted_name_key(a: &str, b: &str) -> String {
    let a = a.trim().to_lowercase();
    let b = b.trim().to_lowercase();
    if a <= b {
        format!("{a}~{b}")
    } else {
        format!("{b}~{a}")
    }
}

async fn load_dismissed_conflicts(pool: &PgPool) -> Result<HashSet<String>, ApiError> {
    let keys = sqlx::query_scalar::<_, String>(
        "SELECT conflict_key FROM network_curation_rules
         WHERE active AND action = 'DISMISS_CONFLICT' AND conflict_key IS NOT NULL",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "network conflict dismiss lookup",
            "network conflict dismiss lookup failed",
            "network conflicts unavailable",
            error,
        )
    })?;
    Ok(keys.into_iter().collect())
}

/// Loads all deterministic candidate conflicts (before the route's max-100
/// cap). Excludes rows hidden by active SUPPRESS/MERGE rules, hidden parent
/// sources, and conflicts dismissed by active DISMISS_CONFLICT rules.
pub async fn load_conflict_candidates(
    pool: &PgPool,
) -> Result<Vec<NetworkConflictCandidate>, ApiError> {
    let dismissed = load_dismissed_conflicts(pool).await?;
    let mut candidates: Vec<NetworkConflictCandidate> = Vec::new();

    let city_sql = format!(
        "SELECT a.id AS a_id, a.name AS a_name, a.country_code::text AS a_country,
                a.normalized_name AS a_normalized, a.source_key AS a_source,
                b.id AS b_id, b.name AS b_name, b.country_code::text AS b_country,
                b.normalized_name AS b_normalized, b.source_key AS b_source,
                ST_Distance(a.location, b.location)::float8 AS distance_m
         FROM network_cities a
         JOIN source_catalog sca ON sca.key = a.source_key
          AND sca.enabled AND sca.license_status = 'approved'
          AND (NOT sca.consent_required OR (sca.consent_reference IS NOT NULL
               AND btrim(sca.consent_reference) <> '' AND sca.consent_date IS NOT NULL))
         JOIN network_cities b ON b.id > a.id AND b.country_code = a.country_code
         JOIN source_catalog scb ON scb.key = b.source_key
          AND scb.enabled AND scb.license_status = 'approved'
          AND (NOT scb.consent_required OR (scb.consent_reference IS NOT NULL
               AND btrim(scb.consent_reference) <> '' AND scb.consent_date IS NOT NULL))
         WHERE a.active AND b.active
           AND {}
           AND {}
           AND (
               lower(btrim(a.normalized_name)) = lower(btrim(b.normalized_name))
               OR ST_DWithin(a.location, b.location, 10000)
           )
         ORDER BY a.id ASC, b.id ASC",
        visible_clause("CITY", "a.id"),
        visible_clause("CITY", "b.id"),
    );
    let city_rows = sqlx::query(sqlx::AssertSqlSafe(city_sql))
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network city conflicts",
                "network city conflict query failed",
                "network conflicts unavailable",
                error,
            )
        })?;
    for row in city_rows {
        let a_norm: String = row.try_get("a_normalized").unwrap_or_default();
        let b_norm: String = row.try_get("b_normalized").unwrap_or_default();
        let a_id: i64 = row.try_get("a_id").unwrap_or_default();
        let b_id: i64 = row.try_get("b_id").unwrap_or_default();
        let distance: Option<f64> = row.try_get("distance_m").ok().flatten();
        let same_name = a_norm.trim().eq_ignore_ascii_case(b_norm.trim());
        let reason = if same_name {
            "SAME_COUNTRY_NORMALIZED_NAME"
        } else {
            "WITHIN_10KM"
        };
        let normalized_key = if same_name {
            a_norm.trim().to_lowercase()
        } else {
            sorted_name_key(&a_norm, &b_norm)
        };
        let key = conflict_key("CITY", &[a_id, b_id], &normalized_key);
        if dismissed.contains(&key) {
            continue;
        }
        let entities = vec![
            NetworkConflictEntity {
                entity_type: "CITY".to_string(),
                id: a_id,
                name: row.try_get("a_name").unwrap_or_default(),
                country_code: row.try_get("a_country").ok(),
                city_name: None,
                location_precision: None,
                status: None,
                source_key: row.try_get("a_source").ok(),
                facility_type: None,
                route_type: None,
                distance_m: distance,
            },
            NetworkConflictEntity {
                entity_type: "CITY".to_string(),
                id: b_id,
                name: row.try_get("b_name").unwrap_or_default(),
                country_code: row.try_get("b_country").ok(),
                city_name: None,
                location_precision: None,
                status: None,
                source_key: row.try_get("b_source").ok(),
                facility_type: None,
                route_type: None,
                distance_m: distance,
            },
        ];
        candidates.push(NetworkConflictCandidate {
            conflict_key: key,
            entity_type: "CITY".to_string(),
            reason: reason.to_string(),
            entities,
        });
    }

    let facility_sql = format!(
        "SELECT a.id AS a_id, a.name AS a_name, a.country_code::text AS a_country,
                COALESCE(fca.name, a.city_name) AS a_city_name,
                a.location_precision AS a_precision, a.status AS a_status,
                a.source_key AS a_source, a.facility_type AS a_facility_type,
                b.id AS b_id, b.name AS b_name, b.country_code::text AS b_country,
                COALESCE(fcb.name, b.city_name) AS b_city_name,
                b.location_precision AS b_precision, b.status AS b_status,
                b.source_key AS b_source, b.facility_type AS b_facility_type,
                ST_Distance(a.location, b.location)::float8 AS distance_m
         FROM network_facilities a
         JOIN source_catalog sca ON sca.key = a.source_key
          AND sca.enabled AND sca.license_status = 'approved'
          AND (NOT sca.consent_required OR (sca.consent_reference IS NOT NULL
               AND btrim(sca.consent_reference) <> '' AND sca.consent_date IS NOT NULL))
         JOIN network_facilities b ON b.id > a.id AND a.country_code = b.country_code
         JOIN source_catalog scb ON scb.key = b.source_key
          AND scb.enabled AND scb.license_status = 'approved'
          AND (NOT scb.consent_required OR (scb.consent_reference IS NOT NULL
               AND btrim(scb.consent_reference) <> '' AND scb.consent_date IS NOT NULL))
         LEFT JOIN network_cities fca ON fca.id = a.city_id
         LEFT JOIN network_cities fcb ON fcb.id = b.city_id
         WHERE a.active AND b.active
           AND {}
           AND {}
           AND (
               (
                   lower(btrim(a.name)) = lower(btrim(b.name))
                   AND lower(btrim(COALESCE(fca.name, a.city_name, ''))) <> ''
                   AND lower(btrim(COALESCE(fca.name, a.city_name, ''))) =
                       lower(btrim(COALESCE(fcb.name, b.city_name, '')))
               )
               OR (
                   a.location IS NOT NULL AND b.location IS NOT NULL
                   AND ST_DWithin(a.location, b.location, 200)
               )
           )
         ORDER BY a.id ASC, b.id ASC",
        visible_clause("FACILITY", "a.id"),
        visible_clause("FACILITY", "b.id"),
    );
    let facility_rows = sqlx::query(sqlx::AssertSqlSafe(facility_sql))
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network facility conflicts",
                "network facility conflict query failed",
                "network conflicts unavailable",
                error,
            )
        })?;
    for row in facility_rows {
        let a_id: i64 = row.try_get("a_id").unwrap_or_default();
        let b_id: i64 = row.try_get("b_id").unwrap_or_default();
        let a_name: String = row.try_get("a_name").unwrap_or_default();
        let b_name: String = row.try_get("b_name").unwrap_or_default();
        let a_city: Option<String> = row.try_get("a_city_name").ok();
        let b_city: Option<String> = row.try_get("b_city_name").ok();
        let distance: Option<f64> = row.try_get("distance_m").ok().flatten();
        let norm_name = |value: &str| value.trim().to_lowercase();
        let norm_city = |value: Option<&str>| value.unwrap_or("").trim().to_lowercase();
        let a_city_norm = norm_city(a_city.as_deref());
        let same_name_city = norm_name(&a_name) == norm_name(&b_name)
            && !a_city_norm.is_empty()
            && a_city_norm == norm_city(b_city.as_deref());
        let reason = if same_name_city {
            "SAME_COUNTRY_NORMALIZED_NAME_AND_CITY"
        } else {
            "WITHIN_200M"
        };
        let normalized_key = if same_name_city {
            format!("{}:{a_city_norm}", norm_name(&a_name))
        } else {
            sorted_name_key(&a_name, &b_name)
        };
        let key = conflict_key("FACILITY", &[a_id, b_id], &normalized_key);
        if dismissed.contains(&key) {
            continue;
        }
        let entities = vec![
            NetworkConflictEntity {
                entity_type: "FACILITY".to_string(),
                id: a_id,
                name: a_name,
                country_code: row.try_get("a_country").ok(),
                city_name: a_city,
                location_precision: row.try_get("a_precision").ok(),
                status: row.try_get("a_status").ok(),
                source_key: row.try_get("a_source").ok(),
                facility_type: row.try_get("a_facility_type").ok(),
                route_type: None,
                distance_m: distance,
            },
            NetworkConflictEntity {
                entity_type: "FACILITY".to_string(),
                id: b_id,
                name: b_name,
                country_code: row.try_get("b_country").ok(),
                city_name: b_city,
                location_precision: row.try_get("b_precision").ok(),
                status: row.try_get("b_status").ok(),
                source_key: row.try_get("b_source").ok(),
                facility_type: row.try_get("b_facility_type").ok(),
                route_type: None,
                distance_m: distance,
            },
        ];
        candidates.push(NetworkConflictCandidate {
            conflict_key: key,
            entity_type: "FACILITY".to_string(),
            reason: reason.to_string(),
            entities,
        });
    }

    let route_sql = format!(
        "SELECT a.id AS a_id, a.name AS a_name, a.normalized_name AS a_normalized,
                a.route_type AS a_route_type, a.status AS a_status,
                a.source_key AS a_source,
                b.id AS b_id, b.name AS b_name, b.normalized_name AS b_normalized,
                b.route_type AS b_route_type, b.status AS b_status,
                b.source_key AS b_source
         FROM network_routes a
         JOIN source_catalog sca ON sca.key = a.source_key
          AND sca.enabled AND sca.license_status = 'approved'
          AND (NOT sca.consent_required OR (sca.consent_reference IS NOT NULL
               AND btrim(sca.consent_reference) <> '' AND sca.consent_date IS NOT NULL))
         JOIN network_routes b
           ON b.id > a.id
          AND b.route_type = a.route_type
          AND lower(btrim(b.normalized_name)) = lower(btrim(a.normalized_name))
         JOIN source_catalog scb ON scb.key = b.source_key
          AND scb.enabled AND scb.license_status = 'approved'
          AND (NOT scb.consent_required OR (scb.consent_reference IS NOT NULL
               AND btrim(scb.consent_reference) <> '' AND scb.consent_date IS NOT NULL))
         WHERE a.active AND b.active
           AND {}
           AND {}
         ORDER BY a.id ASC, b.id ASC",
        visible_clause("ROUTE", "a.id"),
        visible_clause("ROUTE", "b.id"),
    );
    let route_rows = sqlx::query(sqlx::AssertSqlSafe(route_sql))
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network route conflicts",
                "network route conflict query failed",
                "network conflicts unavailable",
                error,
            )
        })?;
    for row in route_rows {
        let a_id: i64 = row.try_get("a_id").unwrap_or_default();
        let b_id: i64 = row.try_get("b_id").unwrap_or_default();
        let a_normalized: String = row.try_get("a_normalized").unwrap_or_default();
        let a_route_type: String = row.try_get("a_route_type").unwrap_or_default();
        let normalized_key = format!(
            "{}:{}",
            a_normalized.trim().to_lowercase(),
            a_route_type.trim().to_lowercase()
        );
        let key = conflict_key("ROUTE", &[a_id, b_id], &normalized_key);
        if dismissed.contains(&key) {
            continue;
        }
        let entities = vec![
            NetworkConflictEntity {
                entity_type: "ROUTE".to_string(),
                id: a_id,
                name: row.try_get("a_name").unwrap_or_default(),
                country_code: None,
                city_name: None,
                location_precision: None,
                status: row.try_get("a_status").ok(),
                source_key: row.try_get("a_source").ok(),
                facility_type: None,
                route_type: row.try_get("a_route_type").ok(),
                distance_m: None,
            },
            NetworkConflictEntity {
                entity_type: "ROUTE".to_string(),
                id: b_id,
                name: row.try_get("b_name").unwrap_or_default(),
                country_code: None,
                city_name: None,
                location_precision: None,
                status: row.try_get("b_status").ok(),
                source_key: row.try_get("b_source").ok(),
                facility_type: None,
                route_type: row.try_get("b_route_type").ok(),
                distance_m: None,
            },
        ];
        candidates.push(NetworkConflictCandidate {
            conflict_key: key,
            entity_type: "ROUTE".to_string(),
            reason: "SAME_NORMALIZED_NAME_AND_TYPE".to_string(),
            entities,
        });
    }

    candidates.sort_by(|a, b| {
        a.entity_type
            .cmp(&b.entity_type)
            .then_with(|| a.conflict_key.cmp(&b.conflict_key))
    });
    for candidate in &mut candidates {
        candidate.entities.sort_by_key(|entity| entity.id);
    }
    Ok(candidates)
}

/// Returns at most 100 deterministic conflict candidates for the admin API.
pub async fn list_conflicts(pool: &PgPool) -> Result<Vec<NetworkConflictCandidate>, ApiError> {
    let mut candidates = load_conflict_candidates(pool).await?;
    candidates.truncate(MAX_CONFLICTS);
    Ok(candidates)
}

// ---------------------------------------------------------------------------
// Curation rule writes.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ValidatedCuration {
    action: String,
    entity_type: String,
    entity_id: Option<i64>,
    target_id: Option<i64>,
    conflict_key: Option<String>,
    reason: String,
}

fn entity_table(entity_type: &str) -> Option<&'static str> {
    match entity_type {
        "CITY" => Some("network_cities"),
        "FACILITY" => Some("network_facilities"),
        "IXP" => Some("network_ixps"),
        "OPERATOR" => Some("network_operators"),
        "ROUTE" => Some("network_routes"),
        "LANDING" => Some("network_landing_points"),
        "ASN" => Some("network_asns"),
        _ => None,
    }
}

async fn active_entity_exists(pool: &PgPool, entity_type: &str, id: i64) -> Result<bool, ApiError> {
    let Some(table) = entity_table(entity_type) else {
        return Ok(false);
    };
    let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = $1 AND active)");
    sqlx::query_scalar::<_, bool>(AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "network curation entity lookup",
                "network curation entity lookup failed",
                "network curation unavailable",
                error,
            )
        })
}

fn validate_curation(
    payload: &NetworkCurationCreateRequest,
) -> Result<ValidatedCuration, ApiError> {
    let action = payload.action.trim().to_ascii_uppercase();
    if !CURATION_ACTIONS.contains(&action.as_str()) {
        return Err(ApiError::bad_request(format!(
            "action must be one of {}",
            CURATION_ACTIONS.join(", ")
        )));
    }
    let entity_type = payload.entity_type.trim().to_ascii_uppercase();
    if !CURATION_ENTITY_TYPES.contains(&entity_type.as_str()) {
        return Err(ApiError::bad_request(format!(
            "entity_type must be one of {}",
            CURATION_ENTITY_TYPES.join(", ")
        )));
    }
    let reason = payload.reason.trim();
    let reason_chars = reason.chars().count();
    if reason_chars == 0 || reason_chars > 500 {
        return Err(ApiError::bad_request("reason must be 1 to 500 characters"));
    }

    let mut entity_id = payload.entity_id;
    let mut target_id = payload.target_id;
    let mut conflict_key = payload
        .conflict_key
        .as_deref()
        .map(str::trim)
        .map(str::to_string);
    if conflict_key.as_deref().is_some_and(str::is_empty) {
        return Err(ApiError::bad_request("conflict_key must not be blank"));
    }
    if conflict_key
        .as_ref()
        .is_some_and(|key| key.chars().count() > 256)
    {
        return Err(ApiError::bad_request("conflict_key is too long"));
    }

    match action.as_str() {
        "SUPPRESS" | "APPROXIMATE" => {
            if entity_type == "CONFLICT" {
                return Err(ApiError::bad_request(
                    "entity_type CONFLICT is only valid for DISMISS_CONFLICT",
                ));
            }
            let Some(id) = entity_id.filter(|id| *id > 0) else {
                return Err(ApiError::bad_request(
                    "entity_id must be a positive integer",
                ));
            };
            if target_id.is_some() {
                return Err(ApiError::bad_request("target_id is only valid for MERGE"));
            }
            if conflict_key.is_some() {
                return Err(ApiError::bad_request(
                    "conflict_key is only valid for DISMISS_CONFLICT",
                ));
            }
            entity_id = Some(id);
            target_id = None;
            conflict_key = None;
        }
        "MERGE" => {
            if entity_type == "CONFLICT" {
                return Err(ApiError::bad_request(
                    "entity_type CONFLICT is only valid for DISMISS_CONFLICT",
                ));
            }
            let Some(id) = entity_id.filter(|id| *id > 0) else {
                return Err(ApiError::bad_request(
                    "entity_id must be a positive integer",
                ));
            };
            let Some(target) = target_id.filter(|id| *id > 0) else {
                return Err(ApiError::bad_request(
                    "target_id must be a positive integer for MERGE",
                ));
            };
            if id == target {
                return Err(ApiError::bad_request(
                    "MERGE entity_id and target_id must differ",
                ));
            }
            if conflict_key.is_some() {
                return Err(ApiError::bad_request(
                    "conflict_key is only valid for DISMISS_CONFLICT",
                ));
            }
            entity_id = Some(id);
            target_id = Some(target);
            conflict_key = None;
        }
        "DISMISS_CONFLICT" => {
            let Some(key) = conflict_key.clone() else {
                return Err(ApiError::bad_request(
                    "conflict_key is required for DISMISS_CONFLICT",
                ));
            };
            if entity_id.is_some() || target_id.is_some() {
                return Err(ApiError::bad_request(
                    "entity_id and target_id must be omitted for DISMISS_CONFLICT",
                ));
            }
            conflict_key = Some(key);
            entity_id = None;
            target_id = None;
        }
        _ => unreachable!("action allowlist checked above"),
    }

    Ok(ValidatedCuration {
        action,
        entity_type,
        entity_id,
        target_id,
        conflict_key,
        reason: reason.to_string(),
    })
}

pub async fn create_curation_rule(
    pool: &PgPool,
    actor_user_id: Uuid,
    payload: &NetworkCurationCreateRequest,
) -> Result<NetworkCurationRule, ApiError> {
    let validated = validate_curation(payload)?;
    if let Some(entity_id) = validated.entity_id
        && !active_entity_exists(pool, &validated.entity_type, entity_id).await?
    {
        return Err(ApiError::bad_request("entity not found"));
    }
    if let Some(target_id) = validated.target_id
        && !active_entity_exists(pool, &validated.entity_type, target_id).await?
    {
        return Err(ApiError::bad_request("target not found"));
    }

    let mut transaction = pool.begin().await.map_err(|error| {
        query_error(
            "network curation create begin",
            "network curation create begin failed",
            "network curation unavailable",
            error,
        )
    })?;

    if validated.action == "MERGE" {
        let Some(entity_id) = validated.entity_id else {
            return Err(ApiError::bad_request("entity_id is required for MERGE"));
        };
        let Some(target_id) = validated.target_id else {
            return Err(ApiError::bad_request("target_id is required for MERGE"));
        };
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("network_curation_merge:{}", validated.entity_type))
            .execute(&mut *transaction)
            .await
            .map_err(|error| {
                query_error(
                    "network curation merge lock",
                    "network curation merge lock failed",
                    "network curation unavailable",
                    error,
                )
            })?;
        // Fan-in (several sources -> one canonical target) is allowed; only
        // source reuse, target chains and cycles are rejected.
        let involved: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM network_curation_rules
             WHERE active AND action = 'MERGE' AND entity_type = $1
               AND (entity_id = $2 OR entity_id = $3 OR target_id = $2)
             ORDER BY id LIMIT 1",
        )
        .bind(&validated.entity_type)
        .bind(entity_id)
        .bind(target_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "network curation merge lookup",
                "network curation merge lookup failed",
                "network curation unavailable",
                error,
            )
        })?;
        if involved.is_some() {
            transaction.rollback().await.ok();
            return Err(ApiError::conflict("an active curation rule already exists"));
        }
    }

    let result = sqlx::query_as::<_, NetworkCurationRule>(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, conflict_key,
             reason, actor_user_id, active
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, true)
         RETURNING id, action, entity_type, entity_id, target_id, conflict_key,
                   reason, actor_user_id, active, created_at, updated_at",
    )
    .bind(&validated.action)
    .bind(&validated.entity_type)
    .bind(validated.entity_id)
    .bind(validated.target_id)
    .bind(validated.conflict_key.as_deref())
    .bind(&validated.reason)
    .bind(actor_user_id)
    .fetch_one(&mut *transaction)
    .await;

    let rule = match result {
        Ok(rule) => rule,
        Err(error) => {
            transaction.rollback().await.ok();
            if let sqlx::Error::Database(database_error) = &error {
                let constraint = database_error.constraint().unwrap_or("");
                if constraint == "network_curation_active_uq"
                    || database_error.is_unique_violation()
                {
                    return Err(ApiError::conflict("an active curation rule already exists"));
                }
            }
            return Err(query_error(
                "network curation create",
                "network curation create failed",
                "network curation unavailable",
                error,
            ));
        }
    };

    transaction.commit().await.map_err(|error| {
        query_error(
            "network curation create commit",
            "network curation create commit failed",
            "network curation unavailable",
            error,
        )
    })?;
    Ok(rule)
}

/// Lists active curation rules newest first (`created_at DESC, id DESC`).
pub async fn list_active_curation_rules(
    pool: &PgPool,
) -> Result<Vec<NetworkCurationRule>, ApiError> {
    sqlx::query_as::<_, NetworkCurationRule>(
        "SELECT id, action, entity_type, entity_id, target_id, conflict_key,
                reason, actor_user_id, active, created_at, updated_at
         FROM network_curation_rules
         WHERE active
         ORDER BY created_at DESC, id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "network curation rules list",
            "network curation rules list failed",
            "network curation unavailable",
            error,
        )
    })
}

pub async fn deactivate_curation_rule(
    pool: &PgPool,
    id: i64,
) -> Result<Option<NetworkCurationRule>, ApiError> {
    if id <= 0 {
        return Ok(None);
    }
    sqlx::query_as::<_, NetworkCurationRule>(
        "UPDATE network_curation_rules
         SET active = false
         WHERE id = $1 AND active
         RETURNING id, action, entity_type, entity_id, target_id, conflict_key,
                   reason, actor_user_id, active, created_at, updated_at",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "network curation remove",
            "network curation remove failed",
            "network curation unavailable",
            error,
        )
    })
}

// ---------------------------------------------------------------------------
// Admin exports: gated + curated, safe allowlist only.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportDataset {
    Routes,
    Landings,
    Facilities,
    Ixps,
    Operators,
    Coverage,
}

impl ExportDataset {
    pub const VALUES: &'static str = "routes, landings, facilities, ixps, operators, coverage";

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "routes" => Some(Self::Routes),
            "landings" => Some(Self::Landings),
            "facilities" => Some(Self::Facilities),
            "ixps" => Some(Self::Ixps),
            "operators" => Some(Self::Operators),
            "coverage" => Some(Self::Coverage),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Routes => "routes",
            Self::Landings => "landings",
            Self::Facilities => "facilities",
            Self::Ixps => "ixps",
            Self::Operators => "operators",
            Self::Coverage => "coverage",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportRow {
    pub geometry: Value,
    pub properties: Vec<(&'static str, Value)>,
}

#[derive(Debug, Clone)]
pub struct ExportPayload {
    pub columns: Vec<&'static str>,
    pub rows: Vec<ExportRow>,
    pub source_keys: Vec<String>,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub notices: Vec<String>,
}

const EXPORT_NOTICE: &str = "Dane sieciowe pochodzą ze źródeł zewnętrznych; przed dalszym wykorzystaniem sprawdź licencję i atrybucję źródła.";
const EXPORT_APPROX_NOTICE: &str =
    "Lokalizacje przybliżone (CITY/UNKNOWN) nie zawierają dokładnych współrzędnych.";

const CONSENT_GATE: &str = "AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))";

fn point_geometry(lon: Option<f64>, lat: Option<f64>) -> Value {
    match (lon, lat) {
        (Some(lon), Some(lat)) if lon.is_finite() && lat.is_finite() => {
            json!({"type": "Point", "coordinates": [lon, lat]})
        }
        _ => Value::Null,
    }
}

fn value_or_null<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn text_list(values: &[String]) -> Option<String> {
    let mut unique = BTreeSet::new();
    for value in values {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            unique.insert(trimmed.to_string());
        }
    }
    if unique.is_empty() {
        None
    } else {
        Some(unique.into_iter().collect::<Vec<_>>().join(" | "))
    }
}

async fn export_routes(
    pool: &PgPool,
    source: Option<&str>,
    country: Option<&str>,
    budget: i64,
) -> Result<(Vec<&'static str>, Vec<ExportRow>), ApiError> {
    let sql = format!(
        "SELECT r.id, r.name, r.route_type, r.status, r.cross_border,
                COALESCE(r.owners, ARRAY[]::text[]) AS owners,
                r.length_km::float8 AS length_km,
                r.capacity_gbps::float8 AS capacity_gbps,
                r.fiber_pairs, r.rfs_year, r.confidence, r.source_key
         FROM network_routes r
         JOIN source_catalog sc ON sc.key = r.source_key
          AND sc.enabled AND sc.license_status = 'approved' {CONSENT_GATE}
         WHERE r.active
           AND {}
           AND ($1::text IS NULL OR r.source_key = $1)
           AND (
               $2::text IS NULL
               OR EXISTS (
                   SELECT 1 FROM network_route_segments fs
                   JOIN source_catalog fssc ON fssc.key = fs.source_key
                    AND fssc.enabled AND fssc.license_status = 'approved' AND (NOT fssc.consent_required OR (fssc.consent_reference IS NOT NULL AND btrim(fssc.consent_reference) <> '' AND fssc.consent_date IS NOT NULL))
                   WHERE fs.route_id = r.id AND fs.active
                     AND (fs.from_country_code::text = $2 OR fs.to_country_code::text = $2)
               )
               OR EXISTS (
                   SELECT 1 FROM network_route_landings frl
                   JOIN source_catalog frlsc ON frlsc.key = frl.source_key
                    AND frlsc.enabled AND frlsc.license_status = 'approved' AND (NOT frlsc.consent_required OR (frlsc.consent_reference IS NOT NULL AND btrim(frlsc.consent_reference) <> '' AND frlsc.consent_date IS NOT NULL))
                   JOIN network_landing_points flp
                     ON flp.id = {landing_resolved} AND flp.active
                   JOIN source_catalog flpsc ON flpsc.key = flp.source_key
                    AND flpsc.enabled AND flpsc.license_status = 'approved' AND (NOT flpsc.consent_required OR (flpsc.consent_reference IS NOT NULL AND btrim(flpsc.consent_reference) <> '' AND flpsc.consent_date IS NOT NULL))
                   WHERE frl.route_id = r.id AND frl.active
                     AND {landing_visible}
                     AND (flp.country_code::text = $2 OR flp.external_country_code::text = $2)
               )
           )
         ORDER BY r.id ASC
         LIMIT {budget}",
        visible_clause("ROUTE", "r.id"),
        landing_resolved = resolved_target_sql("LANDING", "frl.landing_id"),
        landing_visible = visible_clause("LANDING", "flp.id"),
    );
    let rows = sqlx::query(AssertSqlSafe(sql))
        .bind(source)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network export routes",
                "network export routes query failed",
                "network export unavailable",
                error,
            )
        })?;
    let columns = vec![
        "id",
        "name",
        "route_type",
        "status",
        "cross_border",
        "owners",
        "length_km",
        "capacity_gbps",
        "fiber_pairs",
        "rfs_year",
        "confidence",
        "source_key",
    ];
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let owners: Vec<String> = row.try_get("owners").unwrap_or_default();
        out.push(ExportRow {
            geometry: Value::Null,
            properties: vec![
                ("id", value_or_null(row.try_get::<i64, _>("id").ok())),
                ("name", value_or_null(row.try_get::<String, _>("name").ok())),
                (
                    "route_type",
                    value_or_null(row.try_get::<String, _>("route_type").ok()),
                ),
                (
                    "status",
                    value_or_null(row.try_get::<String, _>("status").ok()),
                ),
                (
                    "cross_border",
                    value_or_null(row.try_get::<bool, _>("cross_border").ok()),
                ),
                ("owners", value_or_null(owners.join("; "))),
                (
                    "length_km",
                    value_or_null(row.try_get::<Option<f64>, _>("length_km").ok().flatten()),
                ),
                (
                    "capacity_gbps",
                    value_or_null(
                        row.try_get::<Option<f64>, _>("capacity_gbps")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "fiber_pairs",
                    value_or_null(row.try_get::<Option<i16>, _>("fiber_pairs").ok().flatten()),
                ),
                (
                    "rfs_year",
                    value_or_null(row.try_get::<Option<i16>, _>("rfs_year").ok().flatten()),
                ),
                (
                    "confidence",
                    value_or_null(row.try_get::<String, _>("confidence").ok()),
                ),
                (
                    "source_key",
                    value_or_null(row.try_get::<String, _>("source_key").ok()),
                ),
            ],
        });
    }
    Ok((columns, out))
}

async fn export_landings(
    pool: &PgPool,
    source: Option<&str>,
    country: Option<&str>,
    budget: i64,
) -> Result<(Vec<&'static str>, Vec<ExportRow>), ApiError> {
    let approx = approximate_clause("LANDING", "lp.id");
    let city_resolved = resolved_target_sql("CITY", "lp.city_id");
    let city_visible = visible_clause("CITY", "c.id");
    let sql = format!(
        "SELECT lp.id, lp.name, lp.scope,
                CASE WHEN lp.city_id IS NULL THEN NULL ELSE c.id END AS city_id,
                COALESCE(c.name, CASE WHEN lp.city_id IS NULL THEN lp.city_name ELSE NULL END) AS city_name,
                lp.country_code::text AS country_code,
                lp.external_country_code::text AS external_country_code,
                lp.external_country_name,
                CASE WHEN {approx} THEN
                    CASE WHEN lp.city_id IS NOT NULL
                              OR (lp.city_name IS NOT NULL AND btrim(lp.city_name) <> '')
                         THEN 'CITY' ELSE 'UNKNOWN' END
                    ELSE lp.location_precision END AS location_precision,
                lp.status,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_Y(lp.location::geometry)::float8 END AS lat,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_X(lp.location::geometry)::float8 END AS lon,
                lp.source_key
         FROM network_landing_points lp
         JOIN source_catalog sc ON sc.key = lp.source_key
          AND sc.enabled AND sc.license_status = 'approved' {CONSENT_GATE}
         LEFT JOIN LATERAL (
             SELECT c.id, c.name FROM network_cities c
             JOIN source_catalog csc ON csc.key = c.source_key
              AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
             WHERE c.id = {city_resolved} AND c.active
               AND {city_visible}
             LIMIT 1
         ) c ON true
         WHERE lp.active
           AND {}
           AND ($1::text IS NULL OR lp.source_key = $1)
           AND ($2::text IS NULL OR COALESCE(lp.country_code, lp.external_country_code)::text = $2)
         ORDER BY lp.id ASC
         LIMIT {budget}",
        visible_clause("LANDING", "lp.id"),
        city_resolved = city_resolved,
        city_visible = city_visible,
    );
    let rows = sqlx::query(AssertSqlSafe(sql))
        .bind(source)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network export landings",
                "network export landings query failed",
                "network export unavailable",
                error,
            )
        })?;
    let columns = vec![
        "id",
        "name",
        "scope",
        "city_id",
        "city_name",
        "country_code",
        "external_country_code",
        "external_country_name",
        "location_precision",
        "status",
        "lat",
        "lon",
        "source_key",
    ];
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let lat: Option<f64> = row.try_get("lat").ok().flatten();
        let lon: Option<f64> = row.try_get("lon").ok().flatten();
        out.push(ExportRow {
            geometry: point_geometry(lon, lat),
            properties: vec![
                ("id", value_or_null(row.try_get::<i64, _>("id").ok())),
                ("name", value_or_null(row.try_get::<String, _>("name").ok())),
                (
                    "scope",
                    value_or_null(row.try_get::<String, _>("scope").ok()),
                ),
                (
                    "city_id",
                    value_or_null(row.try_get::<Option<i64>, _>("city_id").ok().flatten()),
                ),
                (
                    "city_name",
                    value_or_null(row.try_get::<Option<String>, _>("city_name").ok().flatten()),
                ),
                (
                    "country_code",
                    value_or_null(
                        row.try_get::<Option<String>, _>("country_code")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "external_country_code",
                    value_or_null(
                        row.try_get::<Option<String>, _>("external_country_code")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "external_country_name",
                    value_or_null(
                        row.try_get::<Option<String>, _>("external_country_name")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "location_precision",
                    value_or_null(row.try_get::<String, _>("location_precision").ok()),
                ),
                (
                    "status",
                    value_or_null(row.try_get::<String, _>("status").ok()),
                ),
                ("lat", value_or_null(lat)),
                ("lon", value_or_null(lon)),
                (
                    "source_key",
                    value_or_null(row.try_get::<String, _>("source_key").ok()),
                ),
            ],
        });
    }
    Ok((columns, out))
}

async fn export_facilities(
    pool: &PgPool,
    source: Option<&str>,
    country: Option<&str>,
    budget: i64,
) -> Result<(Vec<&'static str>, Vec<ExportRow>), ApiError> {
    let approx = approximate_clause("FACILITY", "f.id");
    let city_resolved = resolved_target_sql("CITY", "f.city_id");
    let city_visible = visible_clause("CITY", "c.id");
    let operator_resolved = resolved_target_sql("OPERATOR", "f.operator_id");
    let operator_visible = visible_clause("OPERATOR", "op.id");
    let ixp_visible = visible_clause("IXP", "ix.id");
    let sql = format!(
        "SELECT f.id, f.name, op.name AS operator_name,
                CASE WHEN f.city_id IS NULL THEN NULL ELSE c.id END AS city_id,
                COALESCE(c.name, CASE WHEN f.city_id IS NULL THEN f.city_name ELSE NULL END) AS city_name,
                f.country_code::text AS country_code, f.facility_type, f.status,
                CASE WHEN {approx} THEN
                    CASE WHEN f.city_id IS NOT NULL
                              OR (f.city_name IS NOT NULL AND btrim(f.city_name) <> '')
                         THEN 'CITY' ELSE 'UNKNOWN' END
                    ELSE f.location_precision END AS location_precision,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_Y(f.location::geometry)::float8 END AS lat,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_X(f.location::geometry)::float8 END AS lon,
                f.net_count, f.ix_count, f.carrier_count,
                agg.declared_ixp_speed_mbps, agg.operational_ixp_speed_mbps,
                agg.declared_ixp_port_count, f.source_key, f.fetched_at
         FROM network_facilities f
         JOIN source_catalog sc ON sc.key = f.source_key
          AND sc.enabled AND sc.license_status = 'approved' {CONSENT_GATE}
         LEFT JOIN LATERAL (
             SELECT op.name FROM network_operators op
             JOIN source_catalog osc ON osc.key = op.source_key
              AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
             WHERE op.id = {operator_resolved} AND op.active
               AND {operator_visible}
             LIMIT 1
         ) op ON true
         LEFT JOIN LATERAL (
             SELECT c.id, c.name FROM network_cities c
             JOIN source_catalog csc ON csc.key = c.source_key
              AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
             WHERE c.id = {city_resolved} AND c.active
               AND {city_visible}
             LIMIT 1
         ) c ON true
         LEFT JOIN LATERAL (
             SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint AS declared_ixp_speed_mbps,
                    COALESCE(SUM(m.operational_speed_mbps), 0)::bigint AS operational_ixp_speed_mbps,
                    COALESCE(SUM(m.port_count), 0)::bigint AS declared_ixp_port_count
             FROM network_ixp_facilities ixf
             JOIN source_catalog ixfc ON ixfc.key = ixf.source_key
              AND ixfc.enabled AND ixfc.license_status = 'approved' AND (NOT ixfc.consent_required OR (ixfc.consent_reference IS NOT NULL AND btrim(ixfc.consent_reference) <> '' AND ixfc.consent_date IS NOT NULL))
             JOIN network_ixps ix ON ix.id = ixf.ixp_id AND ix.active
              AND {ixp_visible}
             JOIN source_catalog isc ON isc.key = ix.source_key
              AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
             JOIN network_ixp_members m ON m.ixp_id = ix.id AND m.active
             JOIN source_catalog msc ON msc.key = m.source_key
              AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
             WHERE ixf.facility_id = f.id AND ixf.active
         ) agg ON true
         WHERE f.active
           AND {}
           AND ($1::text IS NULL OR f.source_key = $1)
           AND ($2::text IS NULL OR f.country_code::text = $2)
         ORDER BY f.id ASC
         LIMIT {budget}",
        visible_clause("FACILITY", "f.id"),
        city_resolved = city_resolved,
        city_visible = city_visible,
        operator_resolved = operator_resolved,
        operator_visible = operator_visible,
        ixp_visible = ixp_visible,
    );
    let rows = sqlx::query(AssertSqlSafe(sql))
        .bind(source)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network export facilities",
                "network export facilities query failed",
                "network export unavailable",
                error,
            )
        })?;
    let columns = vec![
        "id",
        "name",
        "operator_name",
        "city_id",
        "city_name",
        "country_code",
        "facility_type",
        "status",
        "location_precision",
        "lat",
        "lon",
        "net_count",
        "ix_count",
        "carrier_count",
        "declared_ixp_speed_mbps",
        "operational_ixp_speed_mbps",
        "declared_ixp_port_count",
        "source_key",
        "fetched_at",
    ];
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let lat: Option<f64> = row.try_get("lat").ok().flatten();
        let lon: Option<f64> = row.try_get("lon").ok().flatten();
        let fetched_at: DateTime<Utc> = row.try_get("fetched_at").map_err(|error| {
            query_error(
                "network export timestamp",
                "network export timestamp decode failed",
                "network export unavailable",
                error,
            )
        })?;
        out.push(ExportRow {
            geometry: point_geometry(lon, lat),
            properties: vec![
                ("id", value_or_null(row.try_get::<i64, _>("id").ok())),
                ("name", value_or_null(row.try_get::<String, _>("name").ok())),
                (
                    "operator_name",
                    value_or_null(
                        row.try_get::<Option<String>, _>("operator_name")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "city_id",
                    value_or_null(row.try_get::<Option<i64>, _>("city_id").ok().flatten()),
                ),
                (
                    "city_name",
                    value_or_null(row.try_get::<Option<String>, _>("city_name").ok().flatten()),
                ),
                (
                    "country_code",
                    value_or_null(
                        row.try_get::<Option<String>, _>("country_code")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "facility_type",
                    value_or_null(row.try_get::<String, _>("facility_type").ok()),
                ),
                (
                    "status",
                    value_or_null(row.try_get::<String, _>("status").ok()),
                ),
                (
                    "location_precision",
                    value_or_null(row.try_get::<String, _>("location_precision").ok()),
                ),
                ("lat", value_or_null(lat)),
                ("lon", value_or_null(lon)),
                (
                    "net_count",
                    value_or_null(row.try_get::<Option<i32>, _>("net_count").ok().flatten()),
                ),
                (
                    "ix_count",
                    value_or_null(row.try_get::<Option<i32>, _>("ix_count").ok().flatten()),
                ),
                (
                    "carrier_count",
                    value_or_null(
                        row.try_get::<Option<i32>, _>("carrier_count")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "declared_ixp_speed_mbps",
                    value_or_null(row.try_get::<i64, _>("declared_ixp_speed_mbps").ok()),
                ),
                (
                    "operational_ixp_speed_mbps",
                    value_or_null(row.try_get::<i64, _>("operational_ixp_speed_mbps").ok()),
                ),
                (
                    "declared_ixp_port_count",
                    value_or_null(row.try_get::<i64, _>("declared_ixp_port_count").ok()),
                ),
                (
                    "source_key",
                    value_or_null(row.try_get::<String, _>("source_key").ok()),
                ),
                ("fetched_at", value_or_null(fetched_at.to_rfc3339())),
            ],
        });
    }
    Ok((columns, out))
}

async fn export_ixps(
    pool: &PgPool,
    source: Option<&str>,
    country: Option<&str>,
    budget: i64,
) -> Result<(Vec<&'static str>, Vec<ExportRow>), ApiError> {
    let approx = approximate_clause("IXP", "ix.id");
    let city_resolved = resolved_target_sql("CITY", "ix.city_id");
    let city_visible = visible_clause("CITY", "c.id");
    let city_approx = approximate_clause("CITY", "c.id");
    let operator_resolved = resolved_target_sql("OPERATOR", "ix.operator_id");
    let operator_visible = visible_clause("OPERATOR", "op.id");
    let sql = format!(
        "SELECT ix.id, ix.name, op.name AS operator_name,
                CASE WHEN ix.city_id IS NULL THEN NULL ELSE c.id END AS city_id,
                COALESCE(c.name, CASE WHEN ix.city_id IS NULL THEN ix.city_name ELSE NULL END) AS city_name,
                ix.country_code::text AS country_code, ix.status,
                CASE WHEN {approx} THEN
                    CASE WHEN ix.city_id IS NOT NULL
                              OR (ix.city_name IS NOT NULL AND btrim(ix.city_name) <> '')
                         THEN 'CITY' ELSE 'UNKNOWN' END
                    WHEN ix.location IS NULL AND c.location IS NOT NULL AND NOT {city_approx} THEN 'CITY'
                    ELSE ix.location_precision END AS location_precision,
                CASE WHEN {approx} OR (ix.location IS NULL AND {city_approx}) THEN NULL::float8
                     ELSE ST_Y(COALESCE(ix.location, c.location)::geometry)::float8 END AS lat,
                CASE WHEN {approx} OR (ix.location IS NULL AND {city_approx}) THEN NULL::float8
                     ELSE ST_X(COALESCE(ix.location, c.location)::geometry)::float8 END AS lon,
                ix.net_count, ix.fac_count,
                agg.declared_speed_mbps, agg.operational_speed_mbps,
                agg.declared_port_count, agg.operational_port_count,
                agg.rs_peer_port_count, ix.source_key, ix.fetched_at
         FROM network_ixps ix
         JOIN source_catalog sc ON sc.key = ix.source_key
          AND sc.enabled AND sc.license_status = 'approved' {CONSENT_GATE}
         LEFT JOIN LATERAL (
             SELECT op.name FROM network_operators op
             JOIN source_catalog osc ON osc.key = op.source_key
              AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
             WHERE op.id = {operator_resolved} AND op.active
               AND {operator_visible}
             LIMIT 1
         ) op ON true
         LEFT JOIN LATERAL (
             SELECT c.id, c.name, c.location FROM network_cities c
             JOIN source_catalog csc ON csc.key = c.source_key
              AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
             WHERE c.id = {city_resolved} AND c.active
               AND {city_visible}
             LIMIT 1
         ) c ON true
         LEFT JOIN LATERAL (
             SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint AS declared_speed_mbps,
                    COALESCE(SUM(m.operational_speed_mbps), 0)::bigint AS operational_speed_mbps,
                    COALESCE(SUM(m.port_count), 0)::bigint AS declared_port_count,
                    COALESCE(SUM(m.operational_port_count), 0)::bigint AS operational_port_count,
                    COALESCE(SUM(m.rs_peer_port_count), 0)::bigint AS rs_peer_port_count
             FROM network_ixp_members m
             JOIN source_catalog msc ON msc.key = m.source_key
              AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
             WHERE m.ixp_id = ix.id AND m.active
         ) agg ON true
         WHERE ix.active
           AND {}
           AND ($1::text IS NULL OR ix.source_key = $1)
           AND ($2::text IS NULL OR ix.country_code::text = $2)
         ORDER BY ix.id ASC
         LIMIT {budget}",
        visible_clause("IXP", "ix.id"),
        city_resolved = city_resolved,
        city_visible = city_visible,
        city_approx = city_approx,
        operator_resolved = operator_resolved,
        operator_visible = operator_visible,
    );
    let rows = sqlx::query(AssertSqlSafe(sql))
        .bind(source)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network export ixps",
                "network export ixps query failed",
                "network export unavailable",
                error,
            )
        })?;
    let columns = vec![
        "id",
        "name",
        "operator_name",
        "city_id",
        "city_name",
        "country_code",
        "status",
        "location_precision",
        "lat",
        "lon",
        "net_count",
        "fac_count",
        "declared_speed_mbps",
        "operational_speed_mbps",
        "declared_port_count",
        "operational_port_count",
        "rs_peer_port_count",
        "source_key",
        "fetched_at",
    ];
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let lat: Option<f64> = row.try_get("lat").ok().flatten();
        let lon: Option<f64> = row.try_get("lon").ok().flatten();
        let fetched_at: DateTime<Utc> = row.try_get("fetched_at").map_err(|error| {
            query_error(
                "network export timestamp",
                "network export timestamp decode failed",
                "network export unavailable",
                error,
            )
        })?;
        out.push(ExportRow {
            geometry: point_geometry(lon, lat),
            properties: vec![
                ("id", value_or_null(row.try_get::<i64, _>("id").ok())),
                ("name", value_or_null(row.try_get::<String, _>("name").ok())),
                (
                    "operator_name",
                    value_or_null(
                        row.try_get::<Option<String>, _>("operator_name")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "city_id",
                    value_or_null(row.try_get::<Option<i64>, _>("city_id").ok().flatten()),
                ),
                (
                    "city_name",
                    value_or_null(row.try_get::<Option<String>, _>("city_name").ok().flatten()),
                ),
                (
                    "country_code",
                    value_or_null(
                        row.try_get::<Option<String>, _>("country_code")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "status",
                    value_or_null(row.try_get::<String, _>("status").ok()),
                ),
                (
                    "location_precision",
                    value_or_null(row.try_get::<String, _>("location_precision").ok()),
                ),
                ("lat", value_or_null(lat)),
                ("lon", value_or_null(lon)),
                (
                    "net_count",
                    value_or_null(row.try_get::<Option<i32>, _>("net_count").ok().flatten()),
                ),
                (
                    "fac_count",
                    value_or_null(row.try_get::<Option<i32>, _>("fac_count").ok().flatten()),
                ),
                (
                    "declared_speed_mbps",
                    value_or_null(row.try_get::<i64, _>("declared_speed_mbps").ok()),
                ),
                (
                    "operational_speed_mbps",
                    value_or_null(row.try_get::<i64, _>("operational_speed_mbps").ok()),
                ),
                (
                    "declared_port_count",
                    value_or_null(row.try_get::<i64, _>("declared_port_count").ok()),
                ),
                (
                    "operational_port_count",
                    value_or_null(row.try_get::<i64, _>("operational_port_count").ok()),
                ),
                (
                    "rs_peer_port_count",
                    value_or_null(row.try_get::<i64, _>("rs_peer_port_count").ok()),
                ),
                (
                    "source_key",
                    value_or_null(row.try_get::<String, _>("source_key").ok()),
                ),
                ("fetched_at", value_or_null(fetched_at.to_rfc3339())),
            ],
        });
    }
    Ok((columns, out))
}

async fn export_operators(
    pool: &PgPool,
    source: Option<&str>,
    country: Option<&str>,
    budget: i64,
) -> Result<(Vec<&'static str>, Vec<ExportRow>), ApiError> {
    let sql = format!(
        "SELECT op.id, op.name, op.asn, op.operator_type,
                op.country_code::text AS country_code,
                op.info_traffic, op.info_scope, op.info_types,
                op.info_prefixes4, op.info_prefixes6, op.source_key,
                (SELECT count(DISTINCT f.id)
                 FROM network_facilities f
                 JOIN source_catalog fsc ON fsc.key = f.source_key
                  AND fsc.enabled AND fsc.license_status = 'approved' AND (NOT fsc.consent_required OR (fsc.consent_reference IS NOT NULL AND btrim(fsc.consent_reference) <> '' AND fsc.consent_date IS NOT NULL))
                 WHERE f.active AND {facility_visible} AND (
                     {f_operator_resolved} = op.id
                     OR EXISTS (
                         SELECT 1 FROM network_facility_operators fo
                         JOIN source_catalog fosc ON fosc.key = fo.source_key
                          AND fosc.enabled AND fosc.license_status = 'approved' AND (NOT fosc.consent_required OR (fosc.consent_reference IS NOT NULL AND btrim(fosc.consent_reference) <> '' AND fosc.consent_date IS NOT NULL))
                         WHERE fo.facility_id = f.id
                           AND {fo_operator_resolved} = op.id AND fo.active
                     )
                 )) AS facility_count,
                (SELECT count(DISTINCT ix.id)
                 FROM network_ixps ix
                 JOIN source_catalog isc ON isc.key = ix.source_key
                  AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
                 WHERE ix.active AND {ixp_visible} AND (
                     {ix_operator_resolved} = op.id
                     OR EXISTS (
                         SELECT 1 FROM network_ixp_members m
                         JOIN source_catalog msc ON msc.key = m.source_key
                          AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
                         WHERE m.ixp_id = ix.id
                           AND {m_operator_resolved} = op.id AND m.active
                     )
                 )) AS ixp_count,
                (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint
                 FROM network_ixp_members m
                 JOIN source_catalog msc ON msc.key = m.source_key
                  AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
                 JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
                  AND {ixp_visible}
                 JOIN source_catalog isc ON isc.key = ix.source_key
                  AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
                 WHERE {m_operator_resolved} = op.id AND m.active) AS declared_ixp_speed_mbps
         FROM network_operators op
         JOIN source_catalog sc ON sc.key = op.source_key
          AND sc.enabled AND sc.license_status = 'approved' {CONSENT_GATE}
         WHERE op.active
           AND {}
           AND ($1::text IS NULL OR op.source_key = $1)
           AND ($2::text IS NULL OR op.country_code::text = $2)
         ORDER BY op.id ASC
         LIMIT {budget}",
        visible_clause("OPERATOR", "op.id"),
        facility_visible = visible_clause("FACILITY", "f.id"),
        ixp_visible = visible_clause("IXP", "ix.id"),
        f_operator_resolved = resolved_target_sql("OPERATOR", "f.operator_id"),
        fo_operator_resolved = resolved_target_sql("OPERATOR", "fo.operator_id"),
        ix_operator_resolved = resolved_target_sql("OPERATOR", "ix.operator_id"),
        m_operator_resolved = resolved_target_sql("OPERATOR", "m.operator_id"),
    );
    let rows = sqlx::query(AssertSqlSafe(sql))
        .bind(source)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network export operators",
                "network export operators query failed",
                "network export unavailable",
                error,
            )
        })?;
    let columns = vec![
        "id",
        "name",
        "asn",
        "operator_type",
        "country_code",
        "info_traffic",
        "info_scope",
        "info_types",
        "info_prefixes4",
        "info_prefixes6",
        "facility_count",
        "ixp_count",
        "declared_ixp_speed_mbps",
        "source_key",
    ];
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let info_types: Vec<String> = row.try_get("info_types").unwrap_or_default();
        out.push(ExportRow {
            geometry: Value::Null,
            properties: vec![
                ("id", value_or_null(row.try_get::<i64, _>("id").ok())),
                ("name", value_or_null(row.try_get::<String, _>("name").ok())),
                (
                    "asn",
                    value_or_null(row.try_get::<Option<i64>, _>("asn").ok().flatten()),
                ),
                (
                    "operator_type",
                    value_or_null(row.try_get::<String, _>("operator_type").ok()),
                ),
                (
                    "country_code",
                    value_or_null(
                        row.try_get::<Option<String>, _>("country_code")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "info_traffic",
                    value_or_null(
                        row.try_get::<Option<String>, _>("info_traffic")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "info_scope",
                    value_or_null(
                        row.try_get::<Option<String>, _>("info_scope")
                            .ok()
                            .flatten(),
                    ),
                ),
                ("info_types", value_or_null(info_types.join("; "))),
                (
                    "info_prefixes4",
                    value_or_null(
                        row.try_get::<Option<i32>, _>("info_prefixes4")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "info_prefixes6",
                    value_or_null(
                        row.try_get::<Option<i32>, _>("info_prefixes6")
                            .ok()
                            .flatten(),
                    ),
                ),
                (
                    "facility_count",
                    value_or_null(row.try_get::<i64, _>("facility_count").ok()),
                ),
                (
                    "ixp_count",
                    value_or_null(row.try_get::<i64, _>("ixp_count").ok()),
                ),
                (
                    "declared_ixp_speed_mbps",
                    value_or_null(row.try_get::<i64, _>("declared_ixp_speed_mbps").ok()),
                ),
                (
                    "source_key",
                    value_or_null(row.try_get::<String, _>("source_key").ok()),
                ),
            ],
        });
    }
    Ok((columns, out))
}

async fn export_coverage(
    pool: &PgPool,
    source: Option<&str>,
    country: Option<&str>,
    budget: i64,
) -> Result<(Vec<&'static str>, Vec<ExportRow>), ApiError> {
    let sql = format!(
        "WITH latest AS (
             SELECT s.unit_id, MAX(s.period_date) AS period_date
             FROM network_coverage_stats s
             JOIN source_catalog ssc ON ssc.key = s.source_key
              AND ssc.enabled AND ssc.license_status = 'approved' AND (NOT ssc.consent_required OR (ssc.consent_reference IS NOT NULL AND btrim(ssc.consent_reference) <> '' AND ssc.consent_date IS NOT NULL))
             WHERE s.active AND s.metric = 'COVERAGE_PCT'
               AND s.technology IN ('GIGABIT', 'FTTH', '5G', 'FWA')
             GROUP BY s.unit_id
         ),
         pivoted AS (
             SELECT s.unit_id, MAX(s.period_date) AS period_date,
                    MAX(s.value) FILTER (WHERE s.technology = 'GIGABIT') AS gigabit_pct,
                    MAX(s.value) FILTER (WHERE s.technology = 'FTTH') AS ftth_pct,
                    MAX(s.value) FILTER (WHERE s.technology = '5G') AS \"5g_pct\",
                    MAX(s.value) FILTER (WHERE s.technology = 'FWA') AS fwa_pct
             FROM network_coverage_stats s
             JOIN latest l ON l.unit_id = s.unit_id AND l.period_date = s.period_date
             JOIN source_catalog ssc ON ssc.key = s.source_key
              AND ssc.enabled AND ssc.license_status = 'approved' AND (NOT ssc.consent_required OR (ssc.consent_reference IS NOT NULL AND btrim(ssc.consent_reference) <> '' AND ssc.consent_date IS NOT NULL))
             WHERE s.active AND s.metric = 'COVERAGE_PCT'
               AND s.technology IN ('GIGABIT', 'FTTH', '5G', 'FWA')
             GROUP BY s.unit_id
         )
         SELECT u.id AS unit_id, u.unit_code, u.unit_name,
                u.country_code::text AS country_code, u.level,
                p.period_date, p.gigabit_pct::float8 AS gigabit_pct,
                p.ftth_pct::float8 AS ftth_pct,
                p.\"5g_pct\"::float8 AS \"5g_pct\", p.fwa_pct::float8 AS fwa_pct,
                u.source_key,
                CASE WHEN u.geom IS NULL THEN NULL
                     ELSE ST_AsGeoJSON(u.geom)::json END AS geometry
         FROM network_coverage_units u
         JOIN source_catalog sc ON sc.key = u.source_key
          AND sc.enabled AND sc.license_status = 'approved' {CONSENT_GATE}
         LEFT JOIN pivoted p ON p.unit_id = u.id
         WHERE u.active
           AND ($1::text IS NULL OR u.source_key = $1)
           AND ($2::text IS NULL OR u.country_code::text = $2)
         ORDER BY u.id ASC
         LIMIT {budget}",
    );
    let rows = sqlx::query(AssertSqlSafe(sql))
        .bind(source)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network export coverage",
                "network export coverage query failed",
                "network export unavailable",
                error,
            )
        })?;
    let columns = vec![
        "unit_id",
        "unit_code",
        "unit_name",
        "country_code",
        "level",
        "period_date",
        "gigabit_pct",
        "ftth_pct",
        "5g_pct",
        "fwa_pct",
        "source_key",
    ];
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let geometry: Value = row
            .try_get("geometry")
            .ok()
            .flatten()
            .unwrap_or(Value::Null);
        let period_date: Option<chrono::NaiveDate> = row.try_get("period_date").ok();
        out.push(ExportRow {
            geometry,
            properties: vec![
                (
                    "unit_id",
                    value_or_null(row.try_get::<i64, _>("unit_id").ok()),
                ),
                (
                    "unit_code",
                    value_or_null(row.try_get::<String, _>("unit_code").ok()),
                ),
                (
                    "unit_name",
                    value_or_null(row.try_get::<String, _>("unit_name").ok()),
                ),
                (
                    "country_code",
                    value_or_null(row.try_get::<String, _>("country_code").ok()),
                ),
                (
                    "level",
                    value_or_null(row.try_get::<String, _>("level").ok()),
                ),
                (
                    "period_date",
                    value_or_null(period_date.map(|date| date.format("%Y-%m-%d").to_string())),
                ),
                (
                    "gigabit_pct",
                    value_or_null(row.try_get::<Option<f64>, _>("gigabit_pct").ok().flatten()),
                ),
                (
                    "ftth_pct",
                    value_or_null(row.try_get::<Option<f64>, _>("ftth_pct").ok().flatten()),
                ),
                (
                    "5g_pct",
                    value_or_null(row.try_get::<Option<f64>, _>("5g_pct").ok().flatten()),
                ),
                (
                    "fwa_pct",
                    value_or_null(row.try_get::<Option<f64>, _>("fwa_pct").ok().flatten()),
                ),
                (
                    "source_key",
                    value_or_null(row.try_get::<String, _>("source_key").ok()),
                ),
            ],
        });
    }
    Ok((columns, out))
}

async fn load_export_source_metadata(
    pool: &PgPool,
    source_keys: &[String],
) -> Result<(Option<String>, Option<String>, Option<String>), ApiError> {
    if source_keys.is_empty() {
        return Ok((None, None, None));
    }
    let rows = sqlx::query(
        "SELECT key, license, attribution, terms_url
         FROM source_catalog
         WHERE key = ANY($1::text[])
           AND enabled AND license_status = 'approved'
           AND (NOT consent_required OR (consent_reference IS NOT NULL
                AND btrim(consent_reference) <> '' AND consent_date IS NOT NULL))
         ORDER BY key ASC",
    )
    .bind(source_keys)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "network export source metadata",
            "network export source metadata query failed",
            "network export unavailable",
            error,
        )
    })?;
    let mut licenses = Vec::new();
    let mut attributions = Vec::new();
    let mut terms = Vec::new();
    for row in rows {
        if let Ok(value) = row.try_get::<Option<String>, _>("license")
            && let Some(value) = value
        {
            licenses.push(value);
        }
        if let Ok(value) = row.try_get::<Option<String>, _>("attribution")
            && let Some(value) = value
        {
            attributions.push(value);
        }
        if let Ok(value) = row.try_get::<Option<String>, _>("terms_url")
            && let Some(value) = value
        {
            terms.push(value);
        }
    }
    Ok((
        text_list(&licenses),
        text_list(&attributions),
        text_list(&terms),
    ))
}

pub async fn export_dataset(
    pool: &PgPool,
    dataset: ExportDataset,
    source: Option<&str>,
    country: Option<&str>,
) -> Result<ExportPayload, ApiError> {
    let budget = (MAX_EXPORT_ROWS as i64) + 1;
    let (columns, rows) = match dataset {
        ExportDataset::Routes => export_routes(pool, source, country, budget).await?,
        ExportDataset::Landings => export_landings(pool, source, country, budget).await?,
        ExportDataset::Facilities => export_facilities(pool, source, country, budget).await?,
        ExportDataset::Ixps => export_ixps(pool, source, country, budget).await?,
        ExportDataset::Operators => export_operators(pool, source, country, budget).await?,
        ExportDataset::Coverage => export_coverage(pool, source, country, budget).await?,
    };
    if rows.len() > MAX_EXPORT_ROWS {
        return Err(ApiError::bad_request_with_code(
            "export_too_large",
            format!("export exceeds {MAX_EXPORT_ROWS} rows"),
        ));
    }

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for row in &rows {
        if let Some((_, Value::String(source_key))) = row
            .properties
            .iter()
            .find(|(name, _)| *name == "source_key")
        {
            *counts.entry(source_key.clone()).or_default() += 1;
        }
    }
    let source_keys: Vec<String> = counts.keys().cloned().collect();
    let (license, attribution, terms_url) = load_export_source_metadata(pool, &source_keys).await?;

    let mut notices = vec![EXPORT_NOTICE.to_string()];
    if matches!(
        dataset,
        ExportDataset::Landings | ExportDataset::Facilities | ExportDataset::Ixps
    ) {
        notices.push(EXPORT_APPROX_NOTICE.to_string());
    }

    Ok(ExportPayload {
        columns,
        rows,
        source_keys,
        license,
        attribution,
        terms_url,
        notices,
    })
}

/// Renders the deterministic per-source count metadata object.
pub fn counts_object(payload: &ExportPayload) -> Value {
    let mut by_source = serde_json::Map::new();
    for row in &payload.rows {
        if let Some((_, Value::String(source_key))) = row
            .properties
            .iter()
            .find(|(name, _)| *name == "source_key")
        {
            let entry = by_source
                .entry(source_key.clone())
                .or_insert_with(|| Value::from(0_u64));
            if let Some(count) = entry.as_u64() {
                *entry = Value::from(count + 1);
            }
        }
    }
    json!({
        "rows": payload.rows.len(),
        "total": payload.rows.len(),
        "by_source": Value::Object(by_source),
    })
}

#[cfg(test)]
mod tests {
    use super::{ExportDataset, conflict_key, freshness_status, sanitize_import_error};
    use chrono::{Duration, Utc};

    #[test]
    fn freshness_is_fresh_stale_or_unknown() {
        let now = Utc::now();
        let fresh = freshness_status(Some(now - Duration::seconds(10)), Some(60), now);
        assert_eq!(fresh.0, "FRESH");
        assert_eq!(fresh.1, Some(10));
        let stale = freshness_status(Some(now - Duration::seconds(61)), Some(60), now);
        assert_eq!(stale.0, "STALE");
        assert_eq!(stale.1, Some(61));
        assert_eq!(freshness_status(None, Some(60), now).0, "UNKNOWN");
        assert_eq!(freshness_status(Some(now), None, now).0, "UNKNOWN");
        assert_eq!(freshness_status(Some(now), Some(0), now).0, "UNKNOWN");
        assert_eq!(freshness_status(None, None, now).1, None);
    }

    #[test]
    fn conflict_key_is_order_independent_and_stable_sha256_hex() {
        let first = conflict_key("CITY", &[3, 1], "warsaw");
        let second = conflict_key("CITY", &[1, 3], "warsaw");
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, conflict_key("CITY", &[1, 3], "berlin"));
        assert_ne!(first, conflict_key("FACILITY", &[1, 3], "warsaw"));
    }

    #[test]
    fn import_error_sanitizer_redacts_urls_emails_and_secrets() {
        for raw in [
            "failed https://example.test/x?api_key=SECRET for bob@example.test",
            "token: SECRET password hunter2",
            "authorization bearer abc123",
            "secret=abc, next",
        ] {
            let sanitized = sanitize_import_error(Some(raw)).expect("sanitized");
            for forbidden in [
                "example.test",
                "@",
                "SECRET",
                "hunter2",
                "abc123",
                "abc,",
                "bearer",
                "token",
                "password",
                "secret",
                "authorization",
            ] {
                assert!(
                    !sanitized.to_lowercase().contains(&forbidden.to_lowercase()),
                    "{raw} -> {sanitized} leaked {forbidden}"
                );
            }
        }
        assert_eq!(sanitize_import_error(None), None);
        assert_eq!(sanitize_import_error(Some("   ")), None);
        assert_eq!(
            sanitize_import_error(Some("download failed")),
            Some("download failed".to_string())
        );
        assert!(
            sanitize_import_error(Some(&"x".repeat(800)))
                .unwrap()
                .chars()
                .count()
                <= 500
        );
    }

    #[test]
    fn export_dataset_allowlist_parses_case_insensitively() {
        for (raw, expected) in [
            ("routes", ExportDataset::Routes),
            ("LANDINGS", ExportDataset::Landings),
            (" facilities ", ExportDataset::Facilities),
            ("ixps", ExportDataset::Ixps),
            ("operators", ExportDataset::Operators),
            ("coverage", ExportDataset::Coverage),
        ] {
            assert_eq!(ExportDataset::from_str(raw), Some(expected));
        }
        assert_eq!(ExportDataset::from_str("bogus"), None);
        assert_eq!(ExportDataset::from_str(""), None);
    }
}
