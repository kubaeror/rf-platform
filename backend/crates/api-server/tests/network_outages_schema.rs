//! Migration 0063 outage, network metric and IXP traffic schema, seeds,
//! constraints, triggers, and grants.
//!
//! Run with a local PostGIS database:
//! `set -a; . ./.env; set +a; cargo test -p api-server --test network_outages_schema -- --ignored`

use sqlx::PgPool;

const OUTAGE_TABLES: &[&str] = &[
    "network_outage_events",
    "network_network_metrics",
    "network_ixp_traffic_samples",
];

const OUTAGE_SEQUENCES: &[&str] = &[
    "network_outage_events_id_seq",
    "network_network_metrics_id_seq",
    "network_ixp_traffic_samples_id_seq",
];

fn constraint_of(error: &sqlx::Error) -> Option<&str> {
    error.as_database_error().and_then(|db| db.constraint())
}

async fn assert_check_violation(pool: &PgPool, label: &str, sql: &str, expected: &[&str]) {
    let error = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
        .expect_err(label);
    let actual = constraint_of(&error);
    assert!(
        actual.is_some_and(|constraint| expected.contains(&constraint)),
        "{label}: expected one of {expected:?}, got {actual:?}: {error}"
    );
}

async fn assert_unique_violation(pool: &PgPool, label: &str, sql: &str, expected: &[&str]) {
    let error = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
        .expect_err(label);
    let actual = constraint_of(&error);
    assert!(
        actual.is_some_and(|constraint| expected.contains(&constraint)),
        "{label}: expected unique violation {expected:?}, got {actual:?}: {error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outage_metric_traffic_tables_have_exact_columns_types_indexes_and_triggers(pool: PgPool) {
    type ColumnSpec = (
        &'static str,
        &'static str,
        &'static str,
        Option<i32>,
        Option<i32>,
    );
    type ColumnRow = (String, String, String, Option<i32>, Option<i32>);
    let expected_columns: &[(&str, &[ColumnSpec])] = &[
        (
            "network_outage_events",
            &[
                ("id", "bigint", "NO", Some(64), Some(0)),
                ("source_key", "text", "NO", None, None),
                ("external_id", "text", "NO", None, None),
                ("title", "text", "NO", None, None),
                ("scope", "text", "NO", None, None),
                ("country_code", "character", "YES", None, None),
                ("asn", "bigint", "YES", Some(64), Some(0)),
                ("city_id", "bigint", "YES", Some(64), Some(0)),
                ("ixp_id", "bigint", "YES", Some(64), Some(0)),
                ("severity", "text", "YES", None, None),
                ("started_at", "timestamp with time zone", "YES", None, None),
                ("ended_at", "timestamp with time zone", "YES", None, None),
                ("detected_at", "timestamp with time zone", "NO", None, None),
                ("source_url", "text", "YES", None, None),
                ("fetched_at", "timestamp with time zone", "NO", None, None),
                ("active", "boolean", "NO", None, None),
                ("created_at", "timestamp with time zone", "NO", None, None),
                ("updated_at", "timestamp with time zone", "NO", None, None),
            ],
        ),
        (
            "network_network_metrics",
            &[
                ("id", "bigint", "NO", Some(64), Some(0)),
                ("source_key", "text", "NO", None, None),
                ("scope", "text", "NO", None, None),
                ("entity_code", "text", "NO", None, None),
                ("metric", "text", "NO", None, None),
                ("period_start", "timestamp with time zone", "NO", None, None),
                ("period_end", "timestamp with time zone", "NO", None, None),
                ("value", "numeric", "NO", Some(18), Some(4)),
                ("unit", "text", "NO", None, None),
                ("fetched_at", "timestamp with time zone", "NO", None, None),
                ("active", "boolean", "NO", None, None),
                ("created_at", "timestamp with time zone", "NO", None, None),
                ("updated_at", "timestamp with time zone", "NO", None, None),
            ],
        ),
        (
            "network_ixp_traffic_samples",
            &[
                ("id", "bigint", "NO", Some(64), Some(0)),
                ("source_key", "text", "NO", None, None),
                ("ixp_id", "bigint", "YES", Some(64), Some(0)),
                ("ixp_external_id", "text", "NO", None, None),
                ("metric", "text", "NO", None, None),
                ("period_start", "date", "NO", None, None),
                ("period_end", "date", "NO", None, None),
                ("value", "numeric", "NO", Some(18), Some(3)),
                ("sample_kind", "text", "NO", None, None),
                ("fetched_at", "timestamp with time zone", "NO", None, None),
                ("active", "boolean", "NO", None, None),
                ("created_at", "timestamp with time zone", "NO", None, None),
                ("updated_at", "timestamp with time zone", "NO", None, None),
            ],
        ),
    ];

    for (table, columns) in expected_columns {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM information_schema.tables
                 WHERE table_schema = 'public' AND table_name = $1
             )",
        )
        .bind(table)
        .fetch_one(&pool)
        .await
        .expect("inspect table existence");
        assert!(exists, "missing outage/metrics table {table}");

        let rows: Vec<ColumnRow> = sqlx::query_as(
            "SELECT column_name::text, data_type::text, is_nullable::text,
                    numeric_precision, numeric_scale
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
             ORDER BY ordinal_position",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .expect("inspect table columns");
        let expected: Vec<ColumnRow> = columns
            .iter()
            .map(|(name, data_type, nullable, precision, scale)| {
                (
                    (*name).to_string(),
                    (*data_type).to_string(),
                    (*nullable).to_string(),
                    *precision,
                    *scale,
                )
            })
            .collect();
        assert_eq!(
            &rows, &expected,
            "{table} columns/types/nullability drifted"
        );

        let forbidden: Vec<String> = sqlx::query_scalar(
            "SELECT column_name::text
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
               AND (column_name IN (
                   'raw', 'raw_data', 'raw_record', 'raw_payload', 'ip', 'ip_address',
                   'ipaddr', 'ipaddr4', 'ipaddr6', 'probe_id', 'measurement_id', 'uuid',
                   'email', 'phone', 'contact', 'contact_email', 'contact_phone',
                   'url', 'test_url', 'input', 'consent_reference', 'consent_date'
               ) OR column_name LIKE 'raw_%' OR column_name LIKE 'probe_%'
                 OR column_name LIKE 'contact_%')",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .expect("inspect forbidden columns");
        assert!(
            forbidden.is_empty(),
            "{table} exposes forbidden raw/PII/probe columns: {forbidden:?}"
        );
    }

    let country_meta: (Option<i32>, String) = sqlx::query_as(
        "SELECT character_maximum_length, udt_name::text
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'network_outage_events'
           AND column_name = 'country_code'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect country_code");
    assert_eq!(country_meta, (Some(2), "bpchar".to_string()));

    let expected_constraints: &[(&str, &str, &str)] = &[
        (
            "network_outage_events",
            "network_outage_events_uq",
            "UNIQUE (source_key, external_id)",
        ),
        (
            "network_outage_events",
            "network_outage_events_entity_chk",
            "scope = 'COUNTRY'",
        ),
        (
            "network_outage_events",
            "network_outage_events_title_chk",
            "char_length(title) >= 1",
        ),
        (
            "network_outage_events",
            "network_outage_events_ended_chk",
            "ended_at >= started_at",
        ),
        (
            "network_outage_events",
            "network_outage_events_scope_check",
            "'COUNTRY'",
        ),
        (
            "network_outage_events",
            "network_outage_events_asn_check",
            "4294967295",
        ),
        (
            "network_outage_events",
            "network_outage_events_source_key_fkey",
            "REFERENCES source_catalog(key)",
        ),
        (
            "network_outage_events",
            "network_outage_events_country_code_fkey",
            "REFERENCES geo_countries(code)",
        ),
        (
            "network_outage_events",
            "network_outage_events_city_id_fkey",
            "REFERENCES network_cities(id) ON DELETE SET NULL",
        ),
        (
            "network_outage_events",
            "network_outage_events_ixp_id_fkey",
            "REFERENCES network_ixps(id) ON DELETE SET NULL",
        ),
        (
            "network_network_metrics",
            "network_network_metrics_uq",
            "UNIQUE (source_key, scope, entity_code, metric, period_start, period_end)",
        ),
        (
            "network_network_metrics",
            "network_network_metrics_period_chk",
            "period_end > period_start",
        ),
        (
            "network_network_metrics",
            "network_network_metrics_scope_check",
            "'COUNTRY'",
        ),
        (
            "network_network_metrics",
            "network_network_metrics_metric_check",
            "ANOMALY_INDEX",
        ),
        (
            "network_network_metrics",
            "network_network_metrics_source_key_fkey",
            "REFERENCES source_catalog(key)",
        ),
        (
            "network_ixp_traffic_samples",
            "network_ixp_traffic_samples_uq",
            "UNIQUE NULLS NOT DISTINCT (source_key, ixp_id, ixp_external_id, metric, period_start, period_end)",
        ),
        (
            "network_ixp_traffic_samples",
            "network_ixp_traffic_samples_period_chk",
            "period_end >= period_start",
        ),
        (
            "network_ixp_traffic_samples",
            "network_ixp_traffic_samples_metric_check",
            "TRAFFIC_GBPS_95TH",
        ),
        (
            "network_ixp_traffic_samples",
            "network_ixp_traffic_samples_sample_kind_check",
            "CUSTOMER_SCOPED",
        ),
        (
            "network_ixp_traffic_samples",
            "network_ixp_traffic_samples_value_check",
            "value >= (0)::numeric",
        ),
        (
            "network_ixp_traffic_samples",
            "network_ixp_traffic_samples_source_key_fkey",
            "REFERENCES source_catalog(key)",
        ),
        (
            "network_ixp_traffic_samples",
            "network_ixp_traffic_samples_ixp_id_fkey",
            "REFERENCES network_ixps(id) ON DELETE SET NULL",
        ),
    ];
    for (table, name, fragment) in expected_constraints {
        let definition: Option<String> = sqlx::query_scalar(
            "SELECT pg_get_constraintdef(c.oid)
             FROM pg_constraint c
             JOIN pg_class r ON r.oid = c.conrelid
             WHERE r.relname = $1 AND c.conname = $2",
        )
        .bind(table)
        .bind(name)
        .fetch_optional(&pool)
        .await
        .expect("inspect constraint");
        let definition = definition.unwrap_or_else(|| panic!("missing constraint {table}.{name}"));
        assert!(
            definition.contains(fragment),
            "{table}.{name} definition {definition:?} lacks {fragment:?}"
        );
    }

    let expected_indexes: &[(&str, &str, &str)] = &[
        (
            "network_outage_events_country_idx",
            "network_outage_events",
            "(country_code, detected_at DESC)",
        ),
        (
            "network_outage_events_asn_idx",
            "network_outage_events",
            "(asn, detected_at DESC)",
        ),
        (
            "network_outage_events_active_idx",
            "network_outage_events",
            "(active, detected_at DESC)",
        ),
        (
            "network_network_metrics_entity_idx",
            "network_network_metrics",
            "(scope, entity_code, metric, period_end DESC)",
        ),
        (
            "network_ixp_traffic_samples_ixp_idx",
            "network_ixp_traffic_samples",
            "(ixp_id, period_end DESC)",
        ),
    ];
    for (index, table, columns) in expected_indexes {
        let definition: Option<String> = sqlx::query_scalar(
            "SELECT indexdef FROM pg_indexes
             WHERE schemaname = 'public' AND tablename = $1 AND indexname = $2",
        )
        .bind(table)
        .bind(index)
        .fetch_optional(&pool)
        .await
        .expect("inspect index");
        let definition = definition.unwrap_or_else(|| panic!("missing index {index} on {table}"));
        assert!(
            definition.contains(columns),
            "{index} must index {columns}: {definition}"
        );
    }

    for table in OUTAGE_TABLES {
        let trigger = format!("{table}_set_updated_at");
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*)
             FROM pg_trigger t
             JOIN pg_class c ON c.oid = t.tgrelid
             JOIN pg_proc p ON p.oid = t.tgfoid
             WHERE c.relname = $1 AND t.tgname = $2
               AND NOT t.tgisinternal AND p.proname = 'set_updated_at'",
        )
        .bind(table)
        .bind(&trigger)
        .fetch_one(&pool)
        .await
        .expect("inspect trigger");
        assert_eq!(count, 1, "missing set_updated_at trigger on {table}");
    }

    for sequence in OUTAGE_SEQUENCES {
        let qualified = format!("public.{sequence}");
        let exists: Option<String> = sqlx::query_scalar("SELECT to_regclass($1)::text")
            .bind(&qualified)
            .fetch_one(&pool)
            .await
            .expect("inspect sequence");
        assert!(exists.is_some(), "missing sequence {qualified}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outage_tables_and_sequences_are_read_only_for_api_backup_and_service_roles(pool: PgPool) {
    let denied_roles = [
        "rf_ingestor",
        "rf_live",
        "rf_watchdog",
        "rf_maint",
        "rf_bts_matcher",
    ];
    let all_privileges = [
        "SELECT",
        "INSERT",
        "UPDATE",
        "DELETE",
        "TRUNCATE",
        "REFERENCES",
        "TRIGGER",
    ];
    for table in OUTAGE_TABLES {
        let qualified = format!("public.{table}");
        for privilege in all_privileges {
            let expected = privilege == "SELECT";
            let api: bool =
                sqlx::query_scalar("SELECT has_table_privilege('rf_api', $1::text, $2::text)")
                    .bind(&qualified)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect rf_api table privilege");
            assert_eq!(
                api, expected,
                "rf_api {privilege} on {qualified} must be {expected}"
            );

            let backup: bool =
                sqlx::query_scalar("SELECT has_table_privilege('rf_backup', $1::text, $2::text)")
                    .bind(&qualified)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect rf_backup table privilege");
            assert_eq!(
                backup, expected,
                "rf_backup {privilege} on {qualified} must be {expected}"
            );

            for role in denied_roles {
                let granted: bool =
                    sqlx::query_scalar("SELECT has_table_privilege($1::name, $2::text, $3::text)")
                        .bind(role)
                        .bind(&qualified)
                        .bind(privilege)
                        .fetch_one(&pool)
                        .await
                        .expect("inspect denied role table privilege");
                assert!(!granted, "{role} must not have {privilege} on {qualified}");
            }
        }
        let public_privileges: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1
                 FROM pg_class c,
                      aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
                 WHERE c.oid = to_regclass($1)
                   AND acl.grantee = 0
             )",
        )
        .bind(&qualified)
        .fetch_one(&pool)
        .await
        .expect("inspect PUBLIC table ACL");
        assert!(
            !public_privileges,
            "PUBLIC must not have privileges on table {qualified}"
        );
    }

    for sequence in OUTAGE_SEQUENCES {
        let qualified = format!("public.{sequence}");
        for privilege in ["USAGE", "SELECT", "UPDATE"] {
            let api: bool =
                sqlx::query_scalar("SELECT has_sequence_privilege('rf_api', $1::text, $2::text)")
                    .bind(&qualified)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect rf_api sequence privilege");
            assert!(!api, "rf_api must not have {privilege} on {qualified}");

            let backup: bool = sqlx::query_scalar(
                "SELECT has_sequence_privilege('rf_backup', $1::text, $2::text)",
            )
            .bind(&qualified)
            .bind(privilege)
            .fetch_one(&pool)
            .await
            .expect("inspect rf_backup sequence privilege");
            if privilege == "UPDATE" {
                assert!(!backup, "rf_backup must not have UPDATE on {qualified}");
            } else {
                assert!(backup, "rf_backup must have {privilege} on {qualified}");
            }

            for role in denied_roles {
                let granted: bool = sqlx::query_scalar(
                    "SELECT has_sequence_privilege($1::name, $2::text, $3::text)",
                )
                .bind(role)
                .bind(&qualified)
                .bind(privilege)
                .fetch_one(&pool)
                .await
                .expect("inspect denied role sequence privilege");
                assert!(
                    !granted,
                    "{role} must not have {privilege} on sequence {qualified}"
                );
            }
        }
        let public_privileges: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1
                 FROM pg_class c,
                      aclexplode(COALESCE(c.relacl, acldefault('S', c.relowner))) acl
                 WHERE c.oid = to_regclass($1)
                   AND acl.grantee = 0
             )",
        )
        .bind(&qualified)
        .fetch_one(&pool)
        .await
        .expect("inspect PUBLIC sequence ACL");
        assert!(
            !public_privileges,
            "PUBLIC must not have privileges on sequence {qualified}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outage_source_seeds_freshness_and_worker_match_contract(pool: PgPool) {
    type SourceRow = (
        String,
        String,
        String,
        bool,
        String,
        bool,
        String,
        Option<String>,
        String,
        i32,
        i32,
        i32,
        String,
        Option<String>,
        Option<chrono::NaiveDate>,
    );
    let expected: &[SourceRow] = &[
        (
            "CLOUDFLARE_RADAR".to_string(),
            "CC BY-NC 4.0".to_string(),
            "Cloudflare Radar (https://radar.cloudflare.com/)".to_string(),
            true,
            "approved".to_string(),
            false,
            "FREE_KEY".to_string(),
            Some("CLOUDFLARE_RADAR_API_TOKEN".to_string()),
            "DAILY".to_string(),
            3600,
            12,
            172_800,
            "MEDIUM".to_string(),
            None,
            None,
        ),
        (
            "IODA".to_string(),
            "No formal open license — Copyright Georgia Tech Research Corporation; written permission required".to_string(),
            "IODA, Georgia Institute of Technology".to_string(),
            false,
            "pending".to_string(),
            true,
            "FREE_NO_KEY".to_string(),
            None,
            "UNKNOWN".to_string(),
            86_400,
            1,
            86_400,
            "LOW".to_string(),
            None,
            None,
        ),
        (
            "IXP_TRAFFIC_OPTIONAL".to_string(),
            "Per-IXP written agreement (IX-API partner/contract; public stats pages have no verified open licence)".to_string(),
            "Per-IXP (do ustalenia w umowie)".to_string(),
            false,
            "pending".to_string(),
            true,
            "FREE_KEY".to_string(),
            Some("IXP_TRAFFIC_API_TOKEN".to_string()),
            "UNKNOWN".to_string(),
            86_400,
            1,
            86_400,
            "LOW".to_string(),
            None,
            None,
        ),
        (
            "ISOC_PULSE".to_string(),
            "Internet Society Pulse T&C (non-commercial, aggregated only, no resale/sublicense)".to_string(),
            "Provided by Internet Society — Pulse".to_string(),
            false,
            "pending".to_string(),
            false,
            "FREE_KEY".to_string(),
            Some("ISOC_PULSE_TOKEN".to_string()),
            "UNKNOWN".to_string(),
            2_592_000,
            1,
            31_536_000,
            "MEDIUM".to_string(),
            None,
            None,
        ),
        (
            "OONI".to_string(),
            "CC BY-NC-SA 4.0".to_string(),
            "Open Observatory of Network Interference (OONI) — data CC BY-NC-SA 4.0".to_string(),
            true,
            "approved".to_string(),
            false,
            "FREE_NO_KEY".to_string(),
            None,
            "MONTHLY".to_string(),
            2_592_000,
            1,
            3_888_000,
            "MEDIUM".to_string(),
            None,
            None,
        ),
        (
            "PCH_IXP_DIRECTORY".to_string(),
            "CC BY-NC-SA 3.0 Unported (PCH API data; site footer CC BY-NC-SA 4.0; non-commercial, attribution, share-alike)".to_string(),
            "PCH IXP Directory (https://www.pch.net/ixp/data) — CC BY-NC-SA".to_string(),
            true,
            "approved".to_string(),
            false,
            "FREE_NO_KEY".to_string(),
            None,
            "WEEKLY".to_string(),
            604_800,
            1,
            1_209_600,
            "MEDIUM".to_string(),
            None,
            None,
        ),
    ];
    for expected_row in expected {
        let key = &expected_row.0;
        let row: SourceRow = sqlx::query_as(
            "SELECT key, license, attribution, enabled, license_status,
                    consent_required, auth_mode, api_key_env, data_freshness,
                    refresh_interval_secs, daily_budget, stale_after_secs,
                    confidence, consent_reference, consent_date
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing outage source seed {key}: {error}"));
        assert_eq!(row.0, expected_row.0, "{key} key");
        assert_eq!(row.1, expected_row.1, "{key} license");
        assert_eq!(row.2, expected_row.2, "{key} attribution");
        assert_eq!(row.3, expected_row.3, "{key} enabled");
        assert_eq!(row.4, expected_row.4, "{key} license_status");
        assert_eq!(row.5, expected_row.5, "{key} consent_required");
        assert_eq!(row.6, expected_row.6, "{key} auth_mode");
        assert_eq!(row.7, expected_row.7, "{key} api_key_env");
        assert_eq!(row.8, expected_row.8, "{key} data_freshness");
        assert_eq!(row.9, expected_row.9, "{key} refresh_interval_secs");
        assert_eq!(row.10, expected_row.10, "{key} daily_budget");
        assert_eq!(row.11, expected_row.11, "{key} stale_after_secs");
        assert_eq!(row.12, expected_row.12, "{key} confidence");
        assert_eq!(row.13, expected_row.13, "{key} consent_reference");
        assert_eq!(row.14, expected_row.14, "{key} consent_date");
        let category: String =
            sqlx::query_scalar("SELECT category FROM source_catalog WHERE key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("read source category");
        assert_eq!(category, "NETWORK_INFRA", "{key} category");
    }

    for (key, terms_url, privacy_fragment) in [
        (
            "CLOUDFLARE_RADAR",
            "https://developers.cloudflare.com/radar/",
            "Wyłącznie niekomercyjne/badawcze użycie",
        ),
        (
            "OONI",
            "https://github.com/ooni/license/blob/master/data/LICENSE.md",
            "bez surowych pomiarów",
        ),
        (
            "PCH_IXP_DIRECTORY",
            "https://www.pch.net/ixp/data",
            "bez scrapingu HTML",
        ),
        (
            "IODA",
            "https://api.ioda.inetintel.cc.gatech.edu/v2/",
            "wymagana pisemna zgoda",
        ),
        (
            "IXP_TRAFFIC_OPTIONAL",
            "https://www.ix-api.net/",
            "wymagają umowy",
        ),
        (
            "ISOC_PULSE",
            "https://pulse.internetsociety.org/terms",
            "bez PII/raw/redystrybucji",
        ),
    ] {
        let (url, review): (String, String) =
            sqlx::query_as("SELECT terms_url, privacy_review FROM source_catalog WHERE key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("read outage source metadata");
        assert_eq!(url, terms_url, "{key} terms_url");
        assert!(
            review.contains(privacy_fragment),
            "{key} privacy_review lacks {privacy_fragment:?}: {review}"
        );
    }

    let cloudflare_key_free: bool =
        sqlx::query_scalar("SELECT key_free FROM source_catalog WHERE key = 'CLOUDFLARE_RADAR'")
            .fetch_one(&pool)
            .await
            .expect("CLOUDFLARE_RADAR key_free");
    assert!(!cloudflare_key_free, "CLOUDFLARE_RADAR is FREE_KEY");
    let ixp_key_free: bool = sqlx::query_scalar(
        "SELECT key_free FROM source_catalog WHERE key = 'IXP_TRAFFIC_OPTIONAL'",
    )
    .fetch_one(&pool)
    .await
    .expect("IXP_TRAFFIC_OPTIONAL key_free");
    assert!(!ixp_key_free);
    let isoc_key_free: bool =
        sqlx::query_scalar("SELECT key_free FROM source_catalog WHERE key = 'ISOC_PULSE'")
            .fetch_one(&pool)
            .await
            .expect("ISOC_PULSE key_free");
    assert!(!isoc_key_free);

    for (key, freshness) in [
        ("CLOUDFLARE_RADAR", "DAILY"),
        ("IODA", "UNKNOWN"),
        ("IXP_TRAFFIC_OPTIONAL", "UNKNOWN"),
        ("ISOC_PULSE", "UNKNOWN"),
        ("OONI", "MONTHLY"),
        ("PCH_IXP_DIRECTORY", "WEEKLY"),
    ] {
        let stored: Option<String> =
            sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = $1")
                .bind(key)
                .fetch_optional(&pool)
                .await
                .expect("inspect source_freshness");
        assert_eq!(
            stored.as_deref(),
            Some(freshness),
            "{key} source_freshness seed"
        );
    }

    type WorkerRow = (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        String,
        i16,
        bool,
        bool,
        bool,
        Option<String>,
        Option<i32>,
    );
    let radar: WorkerRow = sqlx::query_as(
        "SELECT worker, source_key, category, data_category, worker_kind,
                fetch_mode, deployment_kind, health_mode, endpoint, schedule,
                priority, enabled, needs_network, needs_secrets,
                secret_env_prefix, retention_days
         FROM worker_catalog WHERE worker = 'cloudflare-radar'",
    )
    .fetch_one(&pool)
    .await
    .expect("cloudflare-radar worker seed");
    assert_eq!(radar.0, "cloudflare-radar");
    assert_eq!(radar.1, "CLOUDFLARE_RADAR");
    assert_eq!(radar.2, "NETWORK_INFRA");
    assert_eq!(radar.3, "ANALYTICS");
    assert_eq!(radar.4, "FETCH_SYNC");
    assert_eq!(radar.5, "HTTP_JSON");
    assert_eq!(radar.6, "service");
    assert_eq!(radar.7, "interval");
    assert_eq!(
        radar.8.as_deref(),
        Some("https://api.cloudflare.com/client/v4/radar")
    );
    assert_eq!(radar.9, "86400s");
    assert_eq!(radar.10, 72);
    assert!(radar.11 && radar.12 && radar.13);
    assert_eq!(radar.14.as_deref(), Some("CLOUDFLARE_RADAR"));
    assert_eq!(radar.15, Some(730));

    for key in [
        "CLOUDFLARE_RADAR",
        "IODA",
        "IXP_TRAFFIC_OPTIONAL",
        "ISOC_PULSE",
        "OONI",
        "PCH_IXP_DIRECTORY",
    ] {
        if key != "CLOUDFLARE_RADAR" {
            let workers: i64 =
                sqlx::query_scalar("SELECT count(*) FROM worker_catalog WHERE source_key = $1")
                    .bind(key)
                    .fetch_one(&pool)
                    .await
                    .expect("count workers");
            assert_eq!(workers, 0, "{key} must not have a worker seed");
        }
        let runs: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_import_runs WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count import runs");
        assert_eq!(runs, 0, "{key} must start with no import runs");
        for table in OUTAGE_TABLES {
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {table} WHERE source_key = $1"
            )))
            .bind(key)
            .fetch_one(&pool)
            .await
            .expect("count seed data rows");
            assert_eq!(count, 0, "{key} must start with no rows in {table}");
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outage_metric_and_traffic_constraints_triggers_and_fk_actions_are_enforced(pool: PgPool) {
    let city_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_cities
             (country_code, city_key, name, normalized_name, location, source_key,
              external_id, fetched_at, active)
         VALUES ('PL', 'geonames:756135', 'Warszawa', rf_unaccent(lower('Warszawa')),
                 ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
                 'GEONAMES', 'geonames:warszawa', now(), true)
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("seed city");
    let ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps
             (source_key, external_id, name, city_id, city_name, country_code,
              location, location_precision, status, active)
         VALUES ('PCH_IXP_DIRECTORY', 'ix:pl-waw', 'PCH IXP Warszawa', $1, 'Warszawa',
                 'PL', NULL, 'CITY', 'ACTIVE', true)
         RETURNING id",
    )
    .bind(city_id)
    .fetch_one(&pool)
    .await
    .expect("seed IXP");

    let outage_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, city_id, ixp_id,
             severity, started_at, ended_at, detected_at, source_url
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:1', 'Synthetic outage', 'COUNTRY', 'PL',
             $1, $2, 'HIGH', '2026-12-18T10:00:00Z', '2026-12-18T11:00:00Z',
             '2026-12-18T10:05:00Z', 'https://radar.cloudflare.com/outages/1'
         ) RETURNING id",
    )
    .bind(city_id)
    .bind(ixp_id)
    .fetch_one(&pool)
    .await
    .expect("insert valid COUNTRY outage");
    let defaults: (bool, bool) = sqlx::query_as(
        "SELECT active, fetched_at <= now() FROM network_outage_events WHERE id = $1",
    )
    .bind(outage_id)
    .fetch_one(&pool)
    .await
    .expect("defaults");
    assert!(defaults.0 && defaults.1);

    assert_check_violation(
        &pool,
        "invalid outage scope",
        "INSERT INTO network_outage_events (source_key, external_id, title, scope, detected_at)
         VALUES ('CLOUDFLARE_RADAR', 'outage:bad4', 'Bad', 'CITY', now())",
        &[
            "network_outage_events_scope_check",
            "network_outage_events_entity_chk",
        ],
    )
    .await;
    for (label, sql, expected) in [
        (
            "COUNTRY outage missing country",
            "INSERT INTO network_outage_events (source_key, external_id, title, scope, detected_at)
             VALUES ('CLOUDFLARE_RADAR', 'outage:bad1', 'Bad', 'COUNTRY', now())",
            "network_outage_events_entity_chk",
        ),
        (
            "COUNTRY outage with ASN",
            "INSERT INTO network_outage_events (source_key, external_id, title, scope, country_code, asn, detected_at)
             VALUES ('CLOUDFLARE_RADAR', 'outage:bad2', 'Bad', 'COUNTRY', 'PL', 64500, now())",
            "network_outage_events_entity_chk",
        ),
        (
            "ASN outage missing ASN",
            "INSERT INTO network_outage_events (source_key, external_id, title, scope, detected_at)
             VALUES ('CLOUDFLARE_RADAR', 'outage:bad3', 'Bad', 'ASN', now())",
            "network_outage_events_entity_chk",
        ),
        (
            "outage ASN zero",
            "INSERT INTO network_outage_events (source_key, external_id, title, scope, asn, detected_at)
             VALUES ('CLOUDFLARE_RADAR', 'outage:bad5', 'Bad', 'ASN', 0, now())",
            "network_outage_events_asn_check",
        ),
        (
            "outage ASN above bound",
            "INSERT INTO network_outage_events (source_key, external_id, title, scope, asn, detected_at)
             VALUES ('CLOUDFLARE_RADAR', 'outage:bad6', 'Bad', 'ASN', 4294967296, now())",
            "network_outage_events_asn_check",
        ),
        (
            "empty outage title",
            "INSERT INTO network_outage_events (source_key, external_id, title, scope, country_code, detected_at)
             VALUES ('CLOUDFLARE_RADAR', 'outage:bad7', '', 'COUNTRY', 'PL', now())",
            "network_outage_events_title_chk",
        ),
        (
            "outage title over 300",
            "INSERT INTO network_outage_events (source_key, external_id, title, scope, country_code, detected_at)
             VALUES ('CLOUDFLARE_RADAR', 'outage:bad8', repeat('x', 301), 'COUNTRY', 'PL', now())",
            "network_outage_events_title_chk",
        ),
        (
            "outage ended before started",
            "INSERT INTO network_outage_events (source_key, external_id, title, scope, asn, started_at, ended_at, detected_at)
             VALUES ('CLOUDFLARE_RADAR', 'outage:bad9', 'Bad', 'ASN', 64500,
                     '2026-12-18T12:00:00Z', '2026-12-18T11:00:00Z', '2026-12-18T10:00:00Z')",
            "network_outage_events_ended_chk",
        ),
    ] {
        assert_check_violation(&pool, label, sql, &[expected]).await;
    }

    sqlx::query(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, asn, started_at, ended_at, detected_at
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:asn', 'ASN outage', 'ASN', 64500,
             '2026-12-18T12:00:00Z', '2026-12-18T12:00:00Z', '2026-12-18T10:00:00Z'
         )",
    )
    .execute(&pool)
    .await
    .expect("equal started/ended and ASN country are accepted");
    assert_unique_violation(
        &pool,
        "duplicate outage source/external",
        "INSERT INTO network_outage_events (source_key, external_id, title, scope, asn, detected_at)
         VALUES ('CLOUDFLARE_RADAR', 'outage:1', 'Duplicate', 'ASN', 64500, now())",
        &["network_outage_events_uq"],
    )
    .await;
    let bad_country = sqlx::query(
        "INSERT INTO network_outage_events (source_key, external_id, title, scope, country_code, detected_at)
         VALUES ('CLOUDFLARE_RADAR', 'outage:bad-country', 'Bad', 'COUNTRY', 'ZZ', now())",
    )
    .execute(&pool)
    .await
    .expect_err("unknown country rejected by FK");
    assert_eq!(
        constraint_of(&bad_country),
        Some("network_outage_events_country_code_fkey")
    );

    sqlx::query(
        "INSERT INTO network_network_metrics (
             source_key, scope, entity_code, metric, period_start, period_end, value, unit
         ) VALUES (
             'OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX',
             '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 12.5, 'percent'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid metric");
    for (label, sql, expected) in [
        (
            "invalid metric scope",
            "INSERT INTO network_network_metrics (source_key, scope, entity_code, metric, period_start, period_end, value, unit)
             VALUES ('OONI', 'CITY', 'PL', 'ANOMALY_INDEX', '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 1, 'percent')",
            "network_network_metrics_scope_check",
        ),
        (
            "invalid metric name",
            "INSERT INTO network_network_metrics (source_key, scope, entity_code, metric, period_start, period_end, value, unit)
             VALUES ('OONI', 'COUNTRY', 'PL', 'UNKNOWN_METRIC', '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 1, 'percent')",
            "network_network_metrics_metric_check",
        ),
        (
            "metric period inverted",
            "INSERT INTO network_network_metrics (source_key, scope, entity_code, metric, period_start, period_end, value, unit)
             VALUES ('OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX', '2026-12-03T00:00:00Z', '2026-12-02T00:00:00Z', 1, 'percent')",
            "network_network_metrics_period_chk",
        ),
        (
            "metric period equal",
            "INSERT INTO network_network_metrics (source_key, scope, entity_code, metric, period_start, period_end, value, unit)
             VALUES ('OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX', '2026-12-02T00:00:00Z', '2026-12-02T00:00:00Z', 1, 'percent')",
            "network_network_metrics_period_chk",
        ),
        (
            "metric unknown source",
            "INSERT INTO network_network_metrics (source_key, scope, entity_code, metric, period_start, period_end, value, unit)
             VALUES ('NO_SUCH_SOURCE', 'COUNTRY', 'PL', 'ANOMALY_INDEX', '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 1, 'percent')",
            "network_network_metrics_source_key_fkey",
        ),
    ] {
        assert_check_violation(&pool, label, sql, &[expected]).await;
    }
    assert_unique_violation(
        &pool,
        "duplicate metric key",
        "INSERT INTO network_network_metrics (source_key, scope, entity_code, metric, period_start, period_end, value, unit)
         VALUES ('OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX', '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 99, 'percent')",
        &["network_network_metrics_uq"],
    )
    .await;
    for metric in [
        "TRAFFIC_INDEX",
        "QUALITY_INDEX",
        "LATENCY_MS",
        "JITTER_MS",
        "PACKET_LOSS_PCT",
        "OUTAGE_SIGNAL",
    ] {
        let sql = format!(
            "INSERT INTO network_network_metrics (source_key, scope, entity_code, metric, period_start, period_end, value, unit)
             VALUES ('CLOUDFLARE_RADAR', 'ASN', '64500', '{metric}', '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 1, 'unit')"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap_or_else(|error| panic!("metric enum {metric}: {error}"));
    }

    let sample_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_id, ixp_external_id, metric, period_start, period_end,
             value, sample_kind
         ) VALUES (
             'PCH_IXP_DIRECTORY', $1, 'ix:pl-waw', 'TRAFFIC_GBPS_AVG',
             '2026-12-01', '2026-12-01', 123.456, 'PUBLIC_STATS'
         ) RETURNING id",
    )
    .bind(ixp_id)
    .fetch_one(&pool)
    .await
    .expect("insert valid traffic sample");
    for (label, sql, expected) in [
        (
            "invalid traffic metric",
            "INSERT INTO network_ixp_traffic_samples (source_key, ixp_external_id, metric, period_start, period_end, value, sample_kind)
             VALUES ('PCH_IXP_DIRECTORY', 'ix:bad', 'TRAFFIC_AVG', '2026-12-01', '2026-12-02', 1, 'PUBLIC_STATS')",
            "network_ixp_traffic_samples_metric_check",
        ),
        (
            "invalid sample kind",
            "INSERT INTO network_ixp_traffic_samples (source_key, ixp_external_id, metric, period_start, period_end, value, sample_kind)
             VALUES ('PCH_IXP_DIRECTORY', 'ix:bad', 'TRAFFIC_GBPS_AVG', '2026-12-01', '2026-12-02', 1, 'PRIVATE')",
            "network_ixp_traffic_samples_sample_kind_check",
        ),
        (
            "negative traffic value",
            "INSERT INTO network_ixp_traffic_samples (source_key, ixp_external_id, metric, period_start, period_end, value, sample_kind)
             VALUES ('PCH_IXP_DIRECTORY', 'ix:bad', 'TRAFFIC_GBPS_AVG', '2026-12-01', '2026-12-02', -0.001, 'PUBLIC_STATS')",
            "network_ixp_traffic_samples_value_check",
        ),
        (
            "inverted traffic period",
            "INSERT INTO network_ixp_traffic_samples (source_key, ixp_external_id, metric, period_start, period_end, value, sample_kind)
             VALUES ('PCH_IXP_DIRECTORY', 'ix:bad', 'TRAFFIC_GBPS_AVG', '2026-12-03', '2026-12-02', 1, 'PUBLIC_STATS')",
            "network_ixp_traffic_samples_period_chk",
        ),
    ] {
        assert_check_violation(&pool, label, sql, &[expected]).await;
    }
    sqlx::query(
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_id, ixp_external_id, metric, period_start, period_end,
             value, sample_kind
         ) VALUES (
             'PCH_IXP_DIRECTORY', NULL, 'ix:pl-waw', 'TRAFFIC_GBPS_PEAK',
             '2026-12-01', '2026-12-02', 100, 'CUSTOMER_SCOPED'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid NULL ixp traffic sample");
    assert_unique_violation(
        &pool,
        "NULLS NOT DISTINCT traffic duplicate",
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_id, ixp_external_id, metric, period_start, period_end,
             value, sample_kind
         ) VALUES (
             'PCH_IXP_DIRECTORY', NULL, 'ix:pl-waw', 'TRAFFIC_GBPS_PEAK',
             '2026-12-01', '2026-12-02', 101, 'CUSTOMER_SCOPED'
         )",
        &["network_ixp_traffic_samples_uq"],
    )
    .await;

    // ON DELETE SET NULL for city/IXP references and updated_at triggers.
    sqlx::query("DELETE FROM network_ixps WHERE id = $1")
        .bind(ixp_id)
        .execute(&pool)
        .await
        .expect("delete linked IXP");
    let outage_ixp: Option<i64> =
        sqlx::query_scalar("SELECT ixp_id FROM network_outage_events WHERE id = $1")
            .bind(outage_id)
            .fetch_one(&pool)
            .await
            .expect("outage ixp_id after delete");
    assert_eq!(outage_ixp, None, "outage ixp_id ON DELETE SET NULL");
    let sample_ixp: Option<i64> =
        sqlx::query_scalar("SELECT ixp_id FROM network_ixp_traffic_samples WHERE id = $1")
            .bind(sample_id)
            .fetch_one(&pool)
            .await
            .expect("sample ixp_id after delete");
    assert_eq!(sample_ixp, None, "traffic sample ixp_id ON DELETE SET NULL");

    for (table, id) in [
        ("network_outage_events", outage_id),
        (
            "network_network_metrics",
            sqlx::query_scalar::<_, i64>(
                "SELECT id FROM network_network_metrics
                 WHERE source_key = 'OONI' AND entity_code = 'PL' AND metric = 'ANOMALY_INDEX'",
            )
            .fetch_one(&pool)
            .await
            .expect("metric id"),
        ),
        ("network_ixp_traffic_samples", sample_id),
    ] {
        let sql = format!("UPDATE {table} SET updated_at = '2000-01-01T00:00:00Z' WHERE id = {id}");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .expect("backdate updated_at");
        let update_sql = if table == "network_outage_events" {
            format!("UPDATE {table} SET title = 'Updated title' WHERE id = {id}")
        } else if table == "network_network_metrics" {
            format!("UPDATE {table} SET unit = 'percent_updated' WHERE id = {id}")
        } else {
            format!("UPDATE {table} SET value = value + 1 WHERE id = {id}")
        };
        sqlx::query(sqlx::AssertSqlSafe(update_sql))
            .execute(&pool)
            .await
            .expect("update row");
        let updated_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(sqlx::AssertSqlSafe(
            format!("SELECT updated_at FROM {table} WHERE id = {id}"),
        ))
        .fetch_one(&pool)
        .await
        .expect("read updated_at");
        assert!(
            updated_at.naive_utc().format("%Y").to_string() != "2000",
            "{table} set_updated_at trigger must fire"
        );
    }

    for kind in ["METRICS", "FACILITIES"] {
        let sql = format!(
            "INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
             VALUES ('OONI', '{kind}', 'outage-schema-{kind}', 'RUNNING')"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap_or_else(|error| panic!("import_kind {kind} must be accepted: {error}"));
    }
}
