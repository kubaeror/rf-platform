//! Wave 7 logical routing read/analytics query layer.
//!
//! All parent and related routing tables (`network_asns`, `network_prefixes`,
//! `network_peering_edges`, `network_routing_observations`) join
//! `source_catalog` with `enabled AND license_status = 'approved'`; edges also
//! require both endpoint ASNs to be active and gated, and prefixes expose the
//! origin ASN only when it is active and gated. Disabled/pending/rejected rows
//! are therefore hidden from lists, details, counters and analytics.
//!
//! The layer is a logical BGP topology only. No raw MRT data, peer IPs,
//! next-hop addresses, AS paths, e-mail/contact fields or consent references
//! are selected or serialized. `rpki_status` is passed through from storage
//! (rows default to `UNKNOWN`; no RPKI source is enabled).

use std::collections::HashMap;

use chrono::Utc;
use sqlx::PgPool;

use super::network::list_sources;
use super::network_curation::{
    resolve_public_id, resolved_target_sql, source_gate_condition, visible_clause,
};
use super::query_error;
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{
    NetworkAsnDetail, NetworkAsnIxpPresence, NetworkAsnSummary, NetworkPeeringEdgeSummary,
    NetworkPrefixSummary, NetworkRoutingAnalyticsResponse, NetworkRoutingCountryStats,
    NetworkRoutingRelationshipStats, NetworkRoutingSourceStats, NetworkRoutingTotals,
    NetworkSource, Page,
};

/// Logical topology notice attached to detail and analytics responses.
pub const LOGICAL_NOTICE: &str =
    "Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.";
/// Accepted peering relationship values.
pub const RELATIONSHIP_VALUES: &str = "UPSTREAM, DOWNSTREAM, PEER, UNKNOWN";
/// Accepted stored RPKI status values.
pub const RPKI_STATUS_VALUES: &str = "VALID, INVALID, UNKNOWN";

/// Routing data sources: one approved+enabled source (`ROUTEVIEWS`) plus the
/// conditional/restored pending seeds. `PEERINGDB` is only used for IXP
/// presence and is not part of the routing analytics gate/source list.
pub const ROUTING_SOURCE_KEYS: [&str; 8] = [
    "ROUTEVIEWS",
    "RIPE_RIS",
    "RIPESTAT",
    "RPKI_RIPE",
    "CAIDA_AS_RANK",
    "CAIDA_ITDK",
    "BGP_TOOLS",
    "TOPOLOGY_ZOO",
];

const ROUTING_GATED_SQL: &str = r#"
    SELECT NOT EXISTS (
        SELECT 1
        FROM source_catalog
        WHERE key IN (
            'ROUTEVIEWS', 'RIPE_RIS', 'RIPESTAT', 'RPKI_RIPE',
            'CAIDA_AS_RANK', 'CAIDA_ITDK', 'BGP_TOOLS', 'TOPOLOGY_ZOO'
        )
          AND enabled
          AND license_status = 'approved'
          AND (
              NOT consent_required
              OR (
                  consent_reference IS NOT NULL
                  AND btrim(consent_reference) <> ''
                  AND consent_date IS NOT NULL
              )
          )
    )
"#;

fn asn_summary_cte() -> String {
    let source_ids = "(SELECT m.entity_id FROM network_curation_rules m \
        WHERE m.active AND m.action = 'MERGE' AND m.entity_type = 'ASN' AND m.target_id = a.id)";
    let source_asns = "(SELECT src.asn FROM network_curation_rules m \
        JOIN network_asns src ON src.id = m.entity_id \
        WHERE m.active AND m.action = 'MERGE' AND m.entity_type = 'ASN' AND m.target_id = a.id)";
    let prefix_match = format!(
        "(p.origin_asn_id = a.id \
          OR p.origin_asn_id IN {source_ids} \
          OR (p.origin_asn_id IS NULL \
              AND (p.origin_asn = a.asn OR p.origin_asn IN {source_asns})))"
    );
    let city_resolved = resolved_target_sql("CITY", "ix.city_id");
    let operator_resolved = resolved_target_sql("OPERATOR", "a.operator_id");
    let edge_from_resolved = resolved_target_sql("ASN", "e.from_asn_id");
    let edge_to_resolved = resolved_target_sql("ASN", "e.to_asn_id");
    format!(
        r#"
    WITH asn_summary AS (
        SELECT
            a.id,
            a.asn,
            a.name,
            a.country_code::text AS country_code,
            op.id AS operator_id,
            op.name AS operator_name,
            (
                SELECT count(DISTINCT ix.id)::bigint
                FROM network_ixp_members m
                JOIN source_catalog msc ON msc.key = m.source_key
                 AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
                JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
                JOIN source_catalog isc ON isc.key = ix.source_key
                 AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
                WHERE m.active AND op.id IS NOT NULL AND m.operator_id = op.id
                  AND {ixp_visible}
            ) AS ixp_count,
            (
                SELECT count(DISTINCT cc.id)::bigint
                FROM network_ixp_members m
                JOIN source_catalog msc ON msc.key = m.source_key
                 AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
                JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
                JOIN source_catalog isc ON isc.key = ix.source_key
                 AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
                JOIN network_cities cc ON cc.id = {city_resolved} AND cc.active
                JOIN source_catalog ccs ON ccs.key = cc.source_key AND {city_source}
                WHERE m.active AND op.id IS NOT NULL AND m.operator_id = op.id
                  AND ix.city_id IS NOT NULL
                  AND {city_visible}
            ) AS city_count,
            (
                SELECT count(*)::bigint
                FROM network_prefixes p
                JOIN source_catalog psc ON psc.key = p.source_key
                 AND psc.enabled AND psc.license_status = 'approved' AND (NOT psc.consent_required OR (psc.consent_reference IS NOT NULL AND btrim(psc.consent_reference) <> '' AND psc.consent_date IS NOT NULL))
                WHERE p.active AND p.af = 4 AND {prefix_match}
            ) AS prefix_count_v4,
            (
                SELECT count(*)::bigint
                FROM network_prefixes p
                JOIN source_catalog psc ON psc.key = p.source_key
                 AND psc.enabled AND psc.license_status = 'approved' AND (NOT psc.consent_required OR (psc.consent_reference IS NOT NULL AND btrim(psc.consent_reference) <> '' AND psc.consent_date IS NOT NULL))
                WHERE p.active AND p.af = 6 AND {prefix_match}
            ) AS prefix_count_v6,
            (
                SELECT count(*)::bigint
                FROM network_prefixes p
                JOIN source_catalog psc ON psc.key = p.source_key
                 AND psc.enabled AND psc.license_status = 'approved' AND (NOT psc.consent_required OR (psc.consent_reference IS NOT NULL AND btrim(psc.consent_reference) <> '' AND psc.consent_date IS NOT NULL))
                WHERE p.active AND p.rpki_status = 'INVALID' AND {prefix_match}
            ) AS prefix_count_invalid_rpki,
            (
                SELECT COALESCE(array_agg(DISTINCT src_key ORDER BY src_key), ARRAY[]::text[])
                FROM (
                    SELECT a.source_key AS src_key
                    UNION
                    SELECT p.source_key
                    FROM network_prefixes p
                    JOIN source_catalog psc ON psc.key = p.source_key
                     AND psc.enabled AND psc.license_status = 'approved' AND (NOT psc.consent_required OR (psc.consent_reference IS NOT NULL AND btrim(psc.consent_reference) <> '' AND psc.consent_date IS NOT NULL))
                    WHERE p.active AND {prefix_match}
                    UNION
                    SELECT e.source_key
                    FROM network_peering_edges e
                    JOIN source_catalog esc ON esc.key = e.source_key
                     AND esc.enabled AND esc.license_status = 'approved' AND (NOT esc.consent_required OR (esc.consent_reference IS NOT NULL AND btrim(esc.consent_reference) <> '' AND esc.consent_date IS NOT NULL))
                    JOIN network_asns other
                      ON other.id = CASE
                          WHEN {edge_from_resolved} = a.id THEN {edge_to_resolved}
                          ELSE {edge_from_resolved}
                         END
                     AND other.active
                    JOIN source_catalog osc ON osc.key = other.source_key
                     AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
                    WHERE e.active
                      AND (e.from_asn_id = a.id OR e.to_asn_id = a.id
                           OR e.from_asn_id IN {source_ids}
                           OR e.to_asn_id IN {source_ids})
                      AND {other_asn_visible}
                    UNION
                    SELECT o.source_key
                    FROM network_routing_observations o
                    JOIN source_catalog osc ON osc.key = o.source_key
                     AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
                    WHERE o.active
                      AND (o.origin_asn = a.asn OR o.peer_asn = a.asn
                           OR o.origin_asn IN {source_asns}
                           OR o.peer_asn IN {source_asns})
                ) source_union
            ) AS sources,
            (
                SELECT max(observed_days.observed_day)
                FROM (
                    SELECT p.observed_at AS observed_day
                    FROM network_prefixes p
                    JOIN source_catalog psc ON psc.key = p.source_key
                     AND psc.enabled AND psc.license_status = 'approved' AND (NOT psc.consent_required OR (psc.consent_reference IS NOT NULL AND btrim(psc.consent_reference) <> '' AND psc.consent_date IS NOT NULL))
                    WHERE p.active AND {prefix_match}
                    UNION ALL
                    SELECT e.observed_at
                    FROM network_peering_edges e
                    JOIN source_catalog esc ON esc.key = e.source_key
                     AND esc.enabled AND esc.license_status = 'approved' AND (NOT esc.consent_required OR (esc.consent_reference IS NOT NULL AND btrim(esc.consent_reference) <> '' AND esc.consent_date IS NOT NULL))
                    JOIN network_asns other
                      ON other.id = CASE
                          WHEN {edge_from_resolved} = a.id THEN {edge_to_resolved}
                          ELSE {edge_from_resolved}
                         END
                     AND other.active
                    JOIN source_catalog osc ON osc.key = other.source_key
                     AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
                    WHERE e.active
                      AND (e.from_asn_id = a.id OR e.to_asn_id = a.id
                           OR e.from_asn_id IN {source_ids}
                           OR e.to_asn_id IN {source_ids})
                      AND {other_asn_visible}
                    UNION ALL
                    SELECT (o.observed_at AT TIME ZONE 'UTC')::date
                    FROM network_routing_observations o
                    JOIN source_catalog osc ON osc.key = o.source_key
                     AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
                    WHERE o.active
                      AND (o.origin_asn = a.asn OR o.peer_asn = a.asn
                           OR o.origin_asn IN {source_asns}
                           OR o.peer_asn IN {source_asns})
                ) observed_days
            ) AS observed_at
        FROM network_asns a
        JOIN source_catalog sc ON sc.key = a.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        LEFT JOIN LATERAL (
            SELECT op.id, op.name
            FROM network_operators op
            JOIN source_catalog osc ON osc.key = op.source_key
             AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
            WHERE op.active
              AND {operator_visible}
              AND (
                  op.id = {operator_resolved}
                  OR (a.operator_id IS NULL AND op.asn = a.asn)
              )
            ORDER BY (op.id = {operator_resolved}) DESC, op.id ASC
            LIMIT 1
        ) op ON true
        WHERE a.active
          AND {asn_visible}
    )
"#,
        asn_visible = visible_clause("ASN", "a.id"),
        ixp_visible = visible_clause("IXP", "ix.id"),
        city_visible = visible_clause("CITY", "cc.id"),
        city_source = source_gate_condition("ccs"),
        operator_visible = visible_clause("OPERATOR", "op.id"),
        other_asn_visible = visible_clause("ASN", "other.id"),
        city_resolved = city_resolved,
        operator_resolved = operator_resolved,
        prefix_match = prefix_match,
        source_ids = source_ids,
        source_asns = source_asns,
        edge_from_resolved = edge_from_resolved,
        edge_to_resolved = edge_to_resolved,
    )
}

fn asn_filters_sql() -> String {
    format!(
        r#"
    WHERE ($1::text IS NULL OR s.country_code = $1::text)
      AND (
          $2::text IS NULL
          OR s.name ILIKE $2::text ESCAPE '\'
          OR ('AS' || s.asn::text) ILIKE $2::text ESCAPE '\'
      )
      AND (
          $3::boolean IS NULL
          OR ($3::boolean AND s.ixp_count > 0)
          OR (NOT $3::boolean AND s.ixp_count = 0)
      )
      AND (
          $4::boolean IS NULL
          OR ($4::boolean AND (s.prefix_count_v4 + s.prefix_count_v6) > 0)
          OR (NOT $4::boolean AND (s.prefix_count_v4 + s.prefix_count_v6) = 0)
      )
      AND (
          $5::text IS NULL
          OR EXISTS (
              SELECT 1
              FROM network_peering_edges re
              JOIN source_catalog resc ON resc.key = re.source_key
               AND resc.enabled AND resc.license_status = 'approved' AND (NOT resc.consent_required OR (resc.consent_reference IS NOT NULL AND btrim(resc.consent_reference) <> '' AND resc.consent_date IS NOT NULL))
              JOIN network_asns fa ON fa.id = re.from_asn_id AND fa.active
              JOIN source_catalog fasc ON fasc.key = fa.source_key
               AND fasc.enabled AND fasc.license_status = 'approved' AND (NOT fasc.consent_required OR (fasc.consent_reference IS NOT NULL AND btrim(fasc.consent_reference) <> '' AND fasc.consent_date IS NOT NULL))
              JOIN network_asns ta ON ta.id = re.to_asn_id AND ta.active
              JOIN source_catalog tasc ON tasc.key = ta.source_key
               AND tasc.enabled AND tasc.license_status = 'approved' AND (NOT tasc.consent_required OR (tasc.consent_reference IS NOT NULL AND btrim(tasc.consent_reference) <> '' AND tasc.consent_date IS NOT NULL))
              WHERE re.active AND re.relationship = $5::text
                AND {fa_visible}
                AND {ta_visible}
                AND (re.from_asn_id = s.id OR re.to_asn_id = s.id)
          )
      )
"#,
        fa_visible = visible_clause("ASN", "fa.id"),
        ta_visible = visible_clause("ASN", "ta.id"),
    )
}

fn prefix_from_sql() -> String {
    format!(
        r#"
    FROM network_prefixes p
    JOIN source_catalog sc ON sc.key = p.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
    LEFT JOIN LATERAL (
        SELECT a.id, a.asn, a.name, a.country_code
        FROM network_asns a
        JOIN source_catalog asrc ON asrc.key = a.source_key
         AND asrc.enabled AND asrc.license_status = 'approved' AND (NOT asrc.consent_required OR (asrc.consent_reference IS NOT NULL AND btrim(asrc.consent_reference) <> '' AND asrc.consent_date IS NOT NULL))
        WHERE a.active
          AND {asn_visible}
          AND (
              (p.origin_asn_id IS NOT NULL AND a.id = {origin_id_resolved})
              OR (
                  p.origin_asn_id IS NULL
                  AND (
                      a.asn = p.origin_asn
                      OR a.id = (
                          SELECT m.target_id
                          FROM network_curation_rules m
                          JOIN network_asns src ON src.id = m.entity_id
                          WHERE m.active AND m.action = 'MERGE'
                            AND m.entity_type = 'ASN'
                            AND src.asn = p.origin_asn AND src.active
                          ORDER BY m.id LIMIT 1
                      )
                  )
              )
          )
        ORDER BY
            (p.origin_asn_id IS NOT NULL AND a.id = {origin_id_resolved}) DESC,
            (a.asn = p.origin_asn) DESC,
            a.id ASC
        LIMIT 1
    ) oa ON true
"#,
        asn_visible = visible_clause("ASN", "a.id"),
        origin_id_resolved = resolved_target_sql("ASN", "p.origin_asn_id"),
    )
}

const PREFIX_FILTERS: &str = r#"
    WHERE p.active
      AND ($1::text IS NULL OR p.prefix = $1::text::cidr)
      AND (
          $2::bigint IS NULL
          OR COALESCE(oa.asn, p.origin_asn) = $2::bigint
      )
      AND ($3::text IS NULL OR oa.country_code::text = $3::text)
      AND ($4::text IS NULL OR p.rpki_status = $4::text)
"#;

const PREFIX_SELECT: &str = r#"
    SELECT p.prefix::text AS prefix,
           p.af,
           COALESCE(oa.asn, p.origin_asn) AS origin_asn,
           oa.name AS origin_name,
           oa.country_code::text AS country_code,
           p.rpki_status,
           p.observed_at,
           p.source_key
"#;

fn peering_from_sql() -> String {
    format!(
        r#"
    FROM network_peering_edges e
    JOIN source_catalog esc ON esc.key = e.source_key
     AND esc.enabled AND esc.license_status = 'approved' AND (NOT esc.consent_required OR (esc.consent_reference IS NOT NULL AND btrim(esc.consent_reference) <> '' AND esc.consent_date IS NOT NULL))
    JOIN network_asns fa ON fa.id = {from_resolved} AND fa.active
    JOIN source_catalog fasc ON fasc.key = fa.source_key
     AND fasc.enabled AND fasc.license_status = 'approved' AND (NOT fasc.consent_required OR (fasc.consent_reference IS NOT NULL AND btrim(fasc.consent_reference) <> '' AND fasc.consent_date IS NOT NULL))
    JOIN network_asns ta ON ta.id = {to_resolved} AND ta.active
    JOIN source_catalog tasc ON tasc.key = ta.source_key
     AND tasc.enabled AND tasc.license_status = 'approved' AND (NOT tasc.consent_required OR (tasc.consent_reference IS NOT NULL AND btrim(tasc.consent_reference) <> '' AND tasc.consent_date IS NOT NULL))
    WHERE {fa_visible}
      AND {ta_visible}
      AND fa.id <> ta.id
"#,
        from_resolved = resolved_target_sql("ASN", "e.from_asn_id"),
        to_resolved = resolved_target_sql("ASN", "e.to_asn_id"),
        fa_visible = visible_clause("ASN", "fa.id"),
        ta_visible = visible_clause("ASN", "ta.id"),
    )
}

const PEERING_FILTERS: &str = r#"
    AND e.active
      AND ($1::bigint IS NULL OR fa.asn = $1::bigint OR ta.asn = $1::bigint)
      AND ($2::text IS NULL OR e.relationship = $2::text)
"#;

const PEERING_SELECT: &str = r#"
    SELECT fa.asn AS from_asn,
           fa.name AS from_name,
           ta.asn AS to_asn,
           ta.name AS to_name,
           e.relationship,
           e.collectors_count,
           e.observed_at,
           e.source_key
"#;

fn asn_ixp_presence_sql() -> String {
    format!(
        r#"
    SELECT d.ix_name, d.city_name, d.country_code, d.location_precision
    FROM (
        SELECT DISTINCT
               ix.id AS ixp_id,
               ix.name AS ix_name,
               COALESCE(c.name, CASE WHEN ix.city_id IS NULL THEN ix.city_name ELSE NULL END) AS city_name,
               ix.country_code::text AS country_code,
               CASE WHEN ix.location_precision = 'CITY'
                    THEN 'CITY' ELSE 'UNKNOWN' END AS location_precision
        FROM network_asns a
        JOIN source_catalog asrc ON asrc.key = a.source_key
         AND asrc.enabled AND asrc.license_status = 'approved' AND (NOT asrc.consent_required OR (asrc.consent_reference IS NOT NULL AND btrim(asrc.consent_reference) <> '' AND asrc.consent_date IS NOT NULL))
        JOIN network_operators op
          ON op.active
         AND (
             op.id = {operator_resolved}
             OR (a.operator_id IS NULL AND op.asn = a.asn)
         )
        JOIN source_catalog osc ON osc.key = op.source_key
         AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
        JOIN network_ixp_members m ON m.operator_id = op.id AND m.active
        JOIN source_catalog msc ON msc.key = m.source_key
         AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
        JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
        JOIN source_catalog isc ON isc.key = ix.source_key
         AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
        LEFT JOIN LATERAL (
            SELECT c.name
            FROM network_cities c
            JOIN source_catalog csc ON csc.key = c.source_key
             AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
            WHERE c.id = {city_resolved} AND c.active
              AND {city_visible}
            LIMIT 1
        ) c ON true
        WHERE a.id = $1 AND a.active
          AND {asn_visible}
          AND {operator_visible}
          AND {ixp_visible}
    ) d
    ORDER BY d.ix_name ASC, d.country_code ASC NULLS LAST,
             d.city_name ASC NULLS LAST, d.ixp_id ASC
    LIMIT 50
"#,
        city_resolved = resolved_target_sql("CITY", "ix.city_id"),
        city_visible = visible_clause("CITY", "c.id"),
        asn_visible = visible_clause("ASN", "a.id"),
        operator_visible = visible_clause("OPERATOR", "op.id"),
        operator_resolved = resolved_target_sql("OPERATOR", "a.operator_id"),
        ixp_visible = visible_clause("IXP", "ix.id"),
    )
}

fn routing_cte() -> String {
    format!(
        r#"
    WITH gated_asns AS (
        SELECT a.id, a.asn, a.country_code::text AS country_code, a.source_key
        FROM network_asns a
        JOIN source_catalog sc ON sc.key = a.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        WHERE a.active
          AND {asn_visible}
    ),
    gated_edges AS (
        SELECT e.id, e.source_key, e.relationship, e.collectors_count,
               e.observed_at, e.from_asn_id, e.to_asn_id,
               fa.asn AS from_asn, ta.asn AS to_asn,
               fa.country_code AS from_country, ta.country_code AS to_country
        FROM network_peering_edges e
        JOIN source_catalog esc ON esc.key = e.source_key
         AND esc.enabled AND esc.license_status = 'approved' AND (NOT esc.consent_required OR (esc.consent_reference IS NOT NULL AND btrim(esc.consent_reference) <> '' AND esc.consent_date IS NOT NULL))
        JOIN gated_asns fa ON fa.id = {from_resolved}
        JOIN gated_asns ta ON ta.id = {to_resolved}
        WHERE e.active AND fa.id <> ta.id
    ),
    gated_prefixes AS (
        SELECT p.prefix, p.af,
               COALESCE(oa.asn, p.origin_asn) AS origin_asn,
               p.rpki_status, p.source_key, p.observed_at, oa.country_code
        FROM network_prefixes p
        JOIN source_catalog psc ON psc.key = p.source_key
         AND psc.enabled AND psc.license_status = 'approved' AND (NOT psc.consent_required OR (psc.consent_reference IS NOT NULL AND btrim(psc.consent_reference) <> '' AND psc.consent_date IS NOT NULL))
        LEFT JOIN LATERAL (
            SELECT a.asn, a.country_code
            FROM gated_asns a
            WHERE a.id = {origin_resolved}
               OR (
                   p.origin_asn_id IS NULL
                   AND (
                       a.asn = p.origin_asn
                       OR a.id = (
                           SELECT m.target_id
                           FROM network_curation_rules m
                           JOIN network_asns src ON src.id = m.entity_id
                           WHERE m.active AND m.action = 'MERGE'
                             AND m.entity_type = 'ASN'
                             AND src.asn = p.origin_asn AND src.active
                           ORDER BY m.id LIMIT 1
                       )
                   )
               )
            ORDER BY
                (a.id = {origin_resolved}) DESC,
                (a.asn = p.origin_asn) DESC,
                a.id ASC
            LIMIT 1
        ) oa ON true
        WHERE p.active
    ),
    gated_observations AS (
        SELECT o.id, o.source_key, o.collector, o.origin_asn, o.peer_asn,
               o.observed_at, oa.country_code AS origin_country
        FROM network_routing_observations o
        JOIN source_catalog osc ON osc.key = o.source_key
         AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
        LEFT JOIN LATERAL (
            SELECT a.country_code
            FROM gated_asns a
            WHERE a.asn = o.origin_asn
               OR a.id = (
                   SELECT m.target_id
                   FROM network_curation_rules m
                   JOIN network_asns src ON src.id = m.entity_id
                   WHERE m.active AND m.action = 'MERGE'
                     AND m.entity_type = 'ASN'
                     AND src.asn = o.origin_asn AND src.active
                   ORDER BY m.id LIMIT 1
               )
            ORDER BY (a.asn = o.origin_asn) DESC, a.id ASC
            LIMIT 1
        ) oa ON true
        WHERE o.active
    )
"#,
        asn_visible = visible_clause("ASN", "a.id"),
        from_resolved = resolved_target_sql("ASN", "e.from_asn_id"),
        to_resolved = resolved_target_sql("ASN", "e.to_asn_id"),
        origin_resolved = resolved_target_sql("ASN", "p.origin_asn_id"),
    )
}

const ROUTING_TOTALS_SQL: &str = r#"
    SELECT
        (
            SELECT count(*)::bigint
            FROM gated_asns a
            WHERE $1::text IS NULL OR a.country_code = $1::text
        ) AS asns,
        (
            SELECT count(*)::bigint
            FROM gated_prefixes p
            WHERE p.af = 4
              AND ($1::text IS NULL OR p.country_code = $1::text)
        ) AS prefixes_v4,
        (
            SELECT count(*)::bigint
            FROM gated_prefixes p
            WHERE p.af = 6
              AND ($1::text IS NULL OR p.country_code = $1::text)
        ) AS prefixes_v6,
        (
            SELECT count(DISTINCT (e.from_asn_id, e.to_asn_id))::bigint
            FROM gated_edges e
            WHERE $1::text IS NULL
               OR e.from_country = $1::text
               OR e.to_country = $1::text
        ) AS edges,
        (
            SELECT count(*)::bigint
            FROM gated_edges e
            WHERE $1::text IS NULL
               OR e.from_country = $1::text
               OR e.to_country = $1::text
        ) AS peering_edges,
        (
            SELECT count(*)::bigint
            FROM gated_observations o
            WHERE $1::text IS NULL OR o.origin_country = $1::text
        ) AS observations,
        (
            SELECT count(DISTINCT o.collector)::bigint
            FROM gated_observations o
            WHERE $1::text IS NULL OR o.origin_country = $1::text
        ) AS collectors
"#;

const ROUTING_BY_COUNTRY_SQL: &str = r#"
    SELECT c.country_code,
           gc.name_pl AS country_name_pl,
           (
               SELECT count(*)::bigint
               FROM gated_asns a
               WHERE a.country_code = c.country_code
           ) AS asns,
           (
               SELECT count(*)::bigint
               FROM gated_prefixes p
               WHERE p.country_code = c.country_code AND p.af = 4
           ) AS prefixes_v4,
           (
               SELECT count(*)::bigint
               FROM gated_prefixes p
               WHERE p.country_code = c.country_code AND p.af = 6
           ) AS prefixes_v6,
           (
               SELECT count(DISTINCT (e.from_asn_id, e.to_asn_id))::bigint
               FROM gated_edges e
               WHERE e.from_country = c.country_code
                  OR e.to_country = c.country_code
           ) AS edges,
           (
               SELECT count(*)::bigint
               FROM gated_observations o
               WHERE o.origin_country = c.country_code
           ) AS observations
    FROM (
        SELECT DISTINCT country_code
        FROM gated_asns
        WHERE country_code IS NOT NULL
    ) c
    JOIN geo_countries gc ON gc.code::text = c.country_code
    WHERE $1::text IS NULL OR c.country_code = $1::text
    ORDER BY asns DESC, prefixes_v4 DESC, prefixes_v6 DESC,
             edges DESC, c.country_code ASC
    LIMIT 30
"#;

const ROUTING_BY_RELATIONSHIP_SQL: &str = r#"
    SELECT e.relationship,
           count(DISTINCT (e.from_asn_id, e.to_asn_id))::bigint AS edges
    FROM gated_edges e
    WHERE $1::text IS NULL
       OR e.from_country = $1::text
       OR e.to_country = $1::text
    GROUP BY e.relationship
    ORDER BY e.relationship ASC
"#;

/// Per-source counters. `edge` intentionally counts every gated active
/// `network_peering_edges` row (including duplicate same-pair/same-relationship
/// observations), matching the peering list total; totals/`by_relationship`/
/// `by_country` instead count distinct ordered `(from_asn_id, to_asn_id)`
/// pairs.
const ROUTING_SOURCE_COUNTS_SQL: &str = r#"
    SELECT 'asn'::text AS kind, a.source_key, count(*)::bigint AS count
    FROM gated_asns a
    WHERE $1::text IS NULL OR a.country_code = $1::text
    GROUP BY a.source_key
    UNION ALL
    SELECT 'prefix'::text, p.source_key, count(*)::bigint
    FROM gated_prefixes p
    WHERE $1::text IS NULL OR p.country_code = $1::text
    GROUP BY p.source_key
    UNION ALL
    SELECT 'edge'::text, e.source_key, count(*)::bigint
    FROM gated_edges e
    WHERE $1::text IS NULL
       OR e.from_country = $1::text
       OR e.to_country = $1::text
    GROUP BY e.source_key
    UNION ALL
    SELECT 'observation'::text, o.source_key, count(*)::bigint
    FROM gated_observations o
    WHERE $1::text IS NULL OR o.origin_country = $1::text
    GROUP BY o.source_key
"#;

/// Filters accepted by `GET /api/infra/v1/network/asns`.
#[derive(Debug, Clone, Default)]
pub struct AsnFilters {
    pub country: Option<String>,
    pub q: Option<String>,
    pub has_ixp: Option<bool>,
    pub has_prefix: Option<bool>,
    pub relationship: Option<String>,
}

/// Filters accepted by `GET /api/infra/v1/network/prefixes`.
#[derive(Debug, Clone, Default)]
pub struct PrefixFilters {
    pub prefix: Option<String>,
    pub origin_asn: Option<i64>,
    pub country: Option<String>,
    pub rpki_status: Option<String>,
}

/// Filters accepted by `GET /api/infra/v1/network/peering`.
#[derive(Debug, Clone, Default)]
pub struct PeeringFilters {
    pub asn: Option<i64>,
    pub relationship: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct SourceCountRow {
    kind: String,
    source_key: String,
    count: i64,
}

fn routing_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network routing query failed",
        "network routing unavailable",
        error,
    )
}

/// Lists gated active ASNs ordered by `asn ASC` with gated presence/prefix
/// counters, source list and latest observation date.
pub async fn list_asns(
    pool: &PgPool,
    filters: &AsnFilters,
    page: Pagination,
) -> Result<Page<NetworkAsnSummary>, ApiError> {
    let pattern = filters.q.as_deref().map(super::like_pattern);
    let asn_filters = asn_filters_sql();
    let rows = sqlx::query_as::<_, NetworkAsnSummary>(sqlx::AssertSqlSafe(format!(
        "{} SELECT s.* FROM asn_summary s {asn_filters}
         ORDER BY s.asn ASC LIMIT $6 OFFSET $7",
        asn_summary_cte()
    )))
    .bind(filters.country.as_deref())
    .bind(pattern.as_deref())
    .bind(filters.has_ixp)
    .bind(filters.has_prefix)
    .bind(filters.relationship.as_deref())
    .bind(page.limit)
    .bind(page.offset)
    .fetch_all(pool)
    .await
    .map_err(|error| routing_error("network ASN list", error))?;

    let total = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
        "{} SELECT count(*) FROM asn_summary s {asn_filters}",
        asn_summary_cte()
    )))
    .bind(filters.country.as_deref())
    .bind(pattern.as_deref())
    .bind(filters.has_ixp)
    .bind(filters.has_prefix)
    .bind(filters.relationship.as_deref())
    .fetch_one(pool)
    .await
    .map_err(|error| routing_error("network ASN count", error))?;

    Ok(Page {
        items: rows,
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

async fn list_prefixes_query(
    pool: &PgPool,
    filters: &PrefixFilters,
    page: Pagination,
) -> Result<Page<NetworkPrefixSummary>, ApiError> {
    let prefix_from = prefix_from_sql();
    let rows = sqlx::query_as::<_, NetworkPrefixSummary>(sqlx::AssertSqlSafe(format!(
        "{PREFIX_SELECT} {prefix_from} {PREFIX_FILTERS}
         ORDER BY p.prefix ASC, COALESCE(oa.asn, p.origin_asn) ASC NULLS LAST,
                  p.observed_at DESC, p.id ASC
         LIMIT $5 OFFSET $6"
    )))
    .bind(filters.prefix.as_deref())
    .bind(filters.origin_asn)
    .bind(filters.country.as_deref())
    .bind(filters.rpki_status.as_deref())
    .bind(page.limit)
    .bind(page.offset)
    .fetch_all(pool)
    .await
    .map_err(|error| routing_error("network prefix list", error))?;

    let total = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) {prefix_from} {PREFIX_FILTERS}"
    )))
    .bind(filters.prefix.as_deref())
    .bind(filters.origin_asn)
    .bind(filters.country.as_deref())
    .bind(filters.rpki_status.as_deref())
    .fetch_one(pool)
    .await
    .map_err(|error| routing_error("network prefix count", error))?;

    Ok(Page {
        items: rows,
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Lists gated active prefixes ordered by `prefix, origin_asn NULLS LAST`.
pub async fn list_prefixes(
    pool: &PgPool,
    filters: &PrefixFilters,
    page: Pagination,
) -> Result<Page<NetworkPrefixSummary>, ApiError> {
    list_prefixes_query(pool, filters, page).await
}

async fn list_peering_query(
    pool: &PgPool,
    filters: &PeeringFilters,
    page: Pagination,
) -> Result<Page<NetworkPeeringEdgeSummary>, ApiError> {
    let peering_from = peering_from_sql();
    let rows = sqlx::query_as::<_, NetworkPeeringEdgeSummary>(sqlx::AssertSqlSafe(format!(
        "{PEERING_SELECT} {peering_from} {PEERING_FILTERS}
         ORDER BY e.collectors_count DESC, fa.asn ASC, ta.asn ASC,
                  e.observed_at DESC, e.id ASC
         LIMIT $3 OFFSET $4"
    )))
    .bind(filters.asn)
    .bind(filters.relationship.as_deref())
    .bind(page.limit)
    .bind(page.offset)
    .fetch_all(pool)
    .await
    .map_err(|error| routing_error("network peering list", error))?;

    let total = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) {peering_from} {PEERING_FILTERS}"
    )))
    .bind(filters.asn)
    .bind(filters.relationship.as_deref())
    .fetch_one(pool)
    .await
    .map_err(|error| routing_error("network peering count", error))?;

    Ok(Page {
        items: rows,
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Lists gated active peering edges ordered by `collectors_count DESC,
/// from_asn, to_asn`.
pub async fn list_peering(
    pool: &PgPool,
    filters: &PeeringFilters,
    page: Pagination,
) -> Result<Page<NetworkPeeringEdgeSummary>, ApiError> {
    list_peering_query(pool, filters, page).await
}

/// Loads one gated active ASN detail, or `None` for missing/pending/inactive
/// ASNs.
pub async fn get_asn_detail(pool: &PgPool, asn: i64) -> Result<Option<NetworkAsnDetail>, ApiError> {
    let requested_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM network_asns WHERE asn = $1")
            .bind(asn)
            .fetch_optional(pool)
            .await
            .map_err(|error| routing_error("network ASN resolution", error))?;
    let asn = match requested_id {
        Some(id) => match resolve_public_id(pool, "ASN", id).await? {
            Some(target_id) => {
                sqlx::query_scalar::<_, i64>("SELECT asn FROM network_asns WHERE id = $1")
                    .bind(target_id)
                    .fetch_one(pool)
                    .await
                    .map_err(|error| routing_error("network ASN target", error))?
            }
            None => return Ok(None),
        },
        None => return Ok(None),
    };
    let summary = sqlx::query_as::<_, NetworkAsnSummary>(sqlx::AssertSqlSafe(format!(
        "{} SELECT s.* FROM asn_summary s WHERE s.asn = $1",
        asn_summary_cte()
    )))
    .bind(asn)
    .fetch_optional(pool)
    .await
    .map_err(|error| routing_error("network ASN detail", error))?;
    let Some(summary) = summary else {
        return Ok(None);
    };

    let prefixes = list_prefixes_query(
        pool,
        &PrefixFilters {
            origin_asn: Some(asn),
            ..PrefixFilters::default()
        },
        Pagination {
            limit: 100,
            offset: 0,
        },
    )
    .await?
    .items;
    let edges = list_peering_query(
        pool,
        &PeeringFilters {
            asn: Some(asn),
            relationship: None,
        },
        Pagination {
            limit: 100,
            offset: 0,
        },
    )
    .await?
    .items;
    let ixps =
        sqlx::query_as::<_, NetworkAsnIxpPresence>(sqlx::AssertSqlSafe(asn_ixp_presence_sql()))
            .bind(summary.id)
            .fetch_all(pool)
            .await
            .map_err(|error| routing_error("network ASN IXP presence", error))?;

    Ok(Some(NetworkAsnDetail {
        asn: summary,
        prefixes,
        edges,
        ixps,
        logical_notice: LOGICAL_NOTICE.to_string(),
    }))
}

/// Loads gated current logical routing analytics, optionally narrowed to one
/// ISO2 country across all aggregates and breakdowns.
pub async fn load_routing_analytics(
    pool: &PgPool,
    country: Option<&str>,
) -> Result<NetworkRoutingAnalyticsResponse, ApiError> {
    let generated_at = Utc::now();
    let routing_cte = routing_cte();
    let gated = sqlx::query_scalar::<_, bool>(ROUTING_GATED_SQL)
        .fetch_one(pool)
        .await
        .map_err(|error| routing_error("network routing gate", error))?;

    let totals = sqlx::query_as::<_, NetworkRoutingTotals>(sqlx::AssertSqlSafe(format!(
        "{routing_cte} {ROUTING_TOTALS_SQL}"
    )))
    .bind(country)
    .fetch_one(pool)
    .await
    .map_err(|error| routing_error("network routing totals", error))?;

    let by_country = sqlx::query_as::<_, NetworkRoutingCountryStats>(sqlx::AssertSqlSafe(format!(
        "{routing_cte} {ROUTING_BY_COUNTRY_SQL}"
    )))
    .bind(country)
    .fetch_all(pool)
    .await
    .map_err(|error| routing_error("network routing countries", error))?;

    let by_relationship = sqlx::query_as::<_, NetworkRoutingRelationshipStats>(
        sqlx::AssertSqlSafe(format!("{routing_cte} {ROUTING_BY_RELATIONSHIP_SQL}")),
    )
    .bind(country)
    .fetch_all(pool)
    .await
    .map_err(|error| routing_error("network routing relationships", error))?;

    let source_counts = sqlx::query_as::<_, SourceCountRow>(sqlx::AssertSqlSafe(format!(
        "{routing_cte} {ROUTING_SOURCE_COUNTS_SQL}"
    )))
    .bind(country)
    .fetch_all(pool)
    .await
    .map_err(|error| routing_error("network routing source counts", error))?;
    let mut counts: HashMap<(String, String), i64> = HashMap::new();
    for row in source_counts {
        counts.insert((row.kind, row.source_key), row.count);
    }

    let freshness_response = list_sources(pool).await?;
    let selected: Vec<NetworkSource> = freshness_response
        .sources
        .into_iter()
        .filter(|source| ROUTING_SOURCE_KEYS.contains(&source.key.as_str()))
        .collect();
    let by_source: Vec<NetworkRoutingSourceStats> = selected
        .iter()
        .map(|source| {
            let get = |kind: &str| {
                counts
                    .get(&(kind.to_string(), source.key.clone()))
                    .copied()
                    .unwrap_or(0)
            };
            NetworkRoutingSourceStats {
                source_key: source.key.clone(),
                asns: get("asn"),
                prefixes: get("prefix"),
                edges: get("edge"),
                observations: get("observation"),
                data_available: source.data_available,
            }
        })
        .collect();

    Ok(NetworkRoutingAnalyticsResponse {
        generated_at,
        gated,
        logical_notice: LOGICAL_NOTICE.to_string(),
        totals,
        by_country,
        by_relationship,
        by_source,
        freshness: selected,
    })
}

#[cfg(test)]
mod tests {
    use super::{LOGICAL_NOTICE, ROUTING_SOURCE_KEYS};

    #[test]
    fn routing_contract_constants_are_stable() {
        assert_eq!(
            LOGICAL_NOTICE,
            "Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza."
        );
        assert_eq!(ROUTING_SOURCE_KEYS.len(), 8);
        assert!(ROUTING_SOURCE_KEYS.contains(&"ROUTEVIEWS"));
        assert!(!ROUTING_SOURCE_KEYS.contains(&"PEERINGDB"));
    }
}
