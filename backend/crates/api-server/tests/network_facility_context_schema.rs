//! Migration 0063 Task 19 schema contract for facility energy and context
//! tables: exact columns/types, absence of PII/raw/free-note columns,
//! constraints (`NULLS NOT DISTINCT`, PUE >= 1, ranges, allowlists,
//! `source_url`), indexes, `set_updated_at` triggers, read-only grants and
//! sequences, source seeds/freshness, and no seeded data/workers/imports.
//!
//! Run with a local database:
//! `cargo test -p api-server --test network_facility_context_schema -- --ignored`

use sqlx::PgPool;

const ENERGY_TABLE: &str = "network_facility_energy";
const CONTEXT_TABLE: &str = "network_facility_context";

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

async fn assert_unique_violation(pool: &PgPool, label: &str, sql: &str, expected: &str) {
    let error = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
        .expect_err(label);
    assert_eq!(constraint_of(&error), Some(expected), "{label}: {error}");
}

async fn seed_facility(pool: &PgPool, external_id: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_facilities (
             source_key, external_id, name, facility_type, country_code,
             location_precision, status
         ) VALUES (
             'PEERINGDB', $1, 'Synthetic Energy Context Facility', 'DATACENTER',
             'PL', 'UNKNOWN', 'ACTIVE'
         )
         RETURNING id",
    )
    .bind(external_id)
    .fetch_one(pool)
    .await
    .expect("insert synthetic facility")
}

#[derive(Clone, Copy)]
struct ExpectedColumn {
    name: &'static str,
    data_type: &'static str,
    udt_name: &'static str,
    nullable: bool,
    precision: Option<&'static str>,
    scale: Option<&'static str>,
    default_contains: Option<&'static str>,
}

const fn column(
    name: &'static str,
    data_type: &'static str,
    udt_name: &'static str,
    nullable: bool,
    precision: Option<&'static str>,
    scale: Option<&'static str>,
    default_contains: Option<&'static str>,
) -> ExpectedColumn {
    ExpectedColumn {
        name,
        data_type,
        udt_name,
        nullable,
        precision,
        scale,
        default_contains,
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_energy_context_tables_match_0063_columns_types_indexes_and_triggers(
    pool: PgPool,
) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text
         FROM information_schema.tables
         WHERE table_schema = 'public'
           AND (table_name IN ('network_facility_energy', 'network_facility_context')
                OR table_name LIKE 'network_facility_energy_%'
                OR table_name LIKE 'network_facility_context_%')
         ORDER BY table_name",
    )
    .fetch_all(&pool)
    .await
    .expect("list facility energy/context tables");
    assert_eq!(
        tables,
        vec![CONTEXT_TABLE.to_string(), ENERGY_TABLE.to_string()],
        "0063 must expose only network_facility_energy and network_facility_context"
    );

    let expected_energy = [
        column("id", "bigint", "int8", false, None, None, Some("nextval(")),
        column("facility_id", "bigint", "int8", false, None, None, None),
        column("source_key", "text", "text", false, None, None, None),
        column("metric", "text", "text", false, None, None, None),
        column(
            "value",
            "numeric",
            "numeric",
            false,
            Some("18"),
            Some("4"),
            None,
        ),
        column("unit", "text", "text", false, None, None, None),
        column("period_year", "smallint", "int2", false, None, None, None),
        column("provenance", "text", "text", false, None, None, None),
        column("source_url", "text", "text", true, None, None, None),
        column(
            "fetched_at",
            "timestamp with time zone",
            "timestamptz",
            false,
            None,
            None,
            Some("now()"),
        ),
        column("active", "boolean", "bool", false, None, None, Some("true")),
        column(
            "created_at",
            "timestamp with time zone",
            "timestamptz",
            false,
            None,
            None,
            Some("now()"),
        ),
        column(
            "updated_at",
            "timestamp with time zone",
            "timestamptz",
            false,
            None,
            None,
            Some("now()"),
        ),
    ];
    let expected_context = [
        column("id", "bigint", "int8", false, None, None, Some("nextval(")),
        column("facility_id", "bigint", "int8", false, None, None, None),
        column("source_key", "text", "text", false, None, None, None),
        column("context_type", "text", "text", false, None, None, None),
        column(
            "value",
            "numeric",
            "numeric",
            false,
            Some("18"),
            Some("4"),
            None,
        ),
        column("unit", "text", "text", false, None, None, None),
        column("period_year", "smallint", "int2", true, None, None, None),
        column("provenance", "text", "text", false, None, None, None),
        column(
            "fetched_at",
            "timestamp with time zone",
            "timestamptz",
            false,
            None,
            None,
            Some("now()"),
        ),
        column("active", "boolean", "bool", false, None, None, Some("true")),
        column(
            "created_at",
            "timestamp with time zone",
            "timestamptz",
            false,
            None,
            None,
            Some("now()"),
        ),
        column(
            "updated_at",
            "timestamp with time zone",
            "timestamptz",
            false,
            None,
            None,
            Some("now()"),
        ),
    ];

    for (table, expected) in [
        (ENERGY_TABLE, expected_energy.as_slice()),
        (CONTEXT_TABLE, expected_context.as_slice()),
    ] {
        #[derive(sqlx::FromRow)]
        struct ColumnRow {
            column_name: String,
            data_type: String,
            udt_name: String,
            is_nullable: String,
            column_default: Option<String>,
            numeric_precision: Option<i32>,
            numeric_scale: Option<i32>,
        }
        let actual: Vec<ColumnRow> = sqlx::query_as(
            "SELECT column_name::text, data_type::text, udt_name::text,
                    is_nullable::text, column_default::text,
                    numeric_precision, numeric_scale
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
             ORDER BY ordinal_position",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .expect("inspect facility context columns");
        assert_eq!(
            actual.len(),
            expected.len(),
            "{table} must expose only the contract columns"
        );
        for (row, expected_column) in actual.iter().zip(expected.iter()) {
            assert_eq!(
                row.column_name, expected_column.name,
                "{table} column order"
            );
            assert_eq!(
                row.data_type, expected_column.data_type,
                "{table}.{}",
                expected_column.name
            );
            assert_eq!(
                row.udt_name, expected_column.udt_name,
                "{table}.{}",
                expected_column.name
            );
            assert_eq!(
                row.is_nullable == "YES",
                expected_column.nullable,
                "{table}.{} nullability",
                expected_column.name
            );
            if expected_column.data_type == "numeric" {
                assert_eq!(
                    row.numeric_precision
                        .map(|value| value.to_string())
                        .as_deref(),
                    expected_column.precision,
                    "{table}.{} precision",
                    expected_column.name
                );
                assert_eq!(
                    row.numeric_scale.map(|value| value.to_string()).as_deref(),
                    expected_column.scale,
                    "{table}.{} scale",
                    expected_column.name
                );
            } else {
                assert_eq!(
                    expected_column.precision, None,
                    "{table}.{} expected precision metadata",
                    expected_column.name
                );
                assert_eq!(
                    expected_column.scale, None,
                    "{table}.{} expected scale metadata",
                    expected_column.name
                );
            }
            match expected_column.default_contains {
                Some(fragment) => assert!(
                    row.column_default
                        .as_deref()
                        .is_some_and(|value| value.contains(fragment)),
                    "{table}.{} default must contain {fragment:?}: {:?}",
                    expected_column.name,
                    row.column_default
                ),
                None => assert!(
                    row.column_default.is_none(),
                    "{table}.{} must not have a default: {:?}",
                    expected_column.name,
                    row.column_default
                ),
            }
        }

        let forbidden: Vec<String> = sqlx::query_scalar(
            "SELECT column_name::text
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
               AND (column_name IN (
                    'raw', 'raw_data', 'raw_payload', 'raw_record', 'payload',
                    'email', 'phone', 'contact', 'contact_email', 'contact_phone',
                    'address', 'address1', 'street', 'postcode', 'postal_code',
                    'latitude', 'longitude', 'lat', 'lon', 'location', 'geom',
                    'raster', 'raster_cell', 'raster_value', 'notes', 'note',
                    'comment', 'comments', 'free_text', 'description', 'metadata',
                    'website', 'person', 'customer', 'operator_customer', 'ip',
                    'ip_address', 'uuid'
                )
                OR column_name LIKE 'raw_%'
                OR column_name LIKE 'contact_%'
                OR column_name LIKE 'address%'
                OR column_name LIKE 'postcode%'
                OR column_name LIKE 'note%'
                OR column_name LIKE 'customer%'
                OR column_name LIKE 'operator_customer%'
                OR column_name LIKE '%email%'
                OR column_name LIKE '%phone%'
                OR column_name LIKE '%raster%')",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .expect("inspect forbidden columns");
        assert!(
            forbidden.is_empty(),
            "{table} must not have PII/raw/free-note/geometry/raster columns: {forbidden:?}"
        );

        let geometry_columns: i64 = sqlx::query_scalar(
            "SELECT count(*)
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
               AND udt_name IN ('geometry', 'geography', 'raster')",
        )
        .bind(table)
        .fetch_one(&pool)
        .await
        .expect("count geometry/raster columns");
        assert_eq!(
            geometry_columns, 0,
            "{table} must not store geometry/raster columns"
        );
    }

    let energy_source_url_columns: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'network_facility_energy'
           AND column_name = 'source_url'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect energy source_url");
    assert_eq!(energy_source_url_columns, 1);
    let context_source_url: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'network_facility_context'
           AND column_name = 'source_url'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect context source_url");
    assert_eq!(
        context_source_url, 0,
        "context table must not gain source_url"
    );

    let expected_indexes = [
        "network_facility_energy_facility_idx",
        "network_facility_energy_source_uq",
        "network_facility_energy_pkey",
        "network_facility_context_facility_idx",
        "network_facility_context_uq",
        "network_facility_context_pkey",
    ];
    for name in expected_indexes {
        let exists: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_indexes
             WHERE schemaname = 'public' AND indexname = $1",
        )
        .bind(name)
        .fetch_one(&pool)
        .await
        .expect("inspect index existence");
        assert_eq!(exists, 1, "missing index {name}");
    }

    let energy_indexes: Vec<(String, String)> = sqlx::query_as(
        "SELECT indexname::text, indexdef::text
         FROM pg_indexes
         WHERE schemaname = 'public' AND tablename = 'network_facility_energy'
         ORDER BY indexname",
    )
    .fetch_all(&pool)
    .await
    .expect("read energy indexes");
    assert_eq!(
        energy_indexes
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        vec![
            "network_facility_energy_facility_idx",
            "network_facility_energy_pkey",
            "network_facility_energy_source_uq"
        ]
    );
    let energy_facility_idx = &energy_indexes[0].1;
    assert!(
        energy_facility_idx.contains("USING btree (facility_id, active)"),
        "{energy_facility_idx}"
    );
    assert!(
        !energy_facility_idx.contains("UNIQUE"),
        "{energy_facility_idx}"
    );
    let energy_uq_idx = &energy_indexes[2].1;
    assert!(energy_uq_idx.contains("UNIQUE INDEX"), "{energy_uq_idx}");
    assert!(
        energy_uq_idx.contains("NULLS NOT DISTINCT"),
        "{energy_uq_idx}"
    );
    assert!(
        energy_uq_idx.contains("(source_key, facility_id, metric, period_year)"),
        "{energy_uq_idx}"
    );

    let context_indexes: Vec<(String, String)> = sqlx::query_as(
        "SELECT indexname::text, indexdef::text
         FROM pg_indexes
         WHERE schemaname = 'public' AND tablename = 'network_facility_context'
         ORDER BY indexname",
    )
    .fetch_all(&pool)
    .await
    .expect("read context indexes");
    assert_eq!(
        context_indexes
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        vec![
            "network_facility_context_facility_idx",
            "network_facility_context_pkey",
            "network_facility_context_uq"
        ]
    );
    let context_facility_idx = &context_indexes[0].1;
    assert!(
        context_facility_idx.contains("USING btree (facility_id, active)"),
        "{context_facility_idx}"
    );
    assert!(
        !context_facility_idx.contains("UNIQUE"),
        "{context_facility_idx}"
    );
    let context_uq_idx = &context_indexes[2].1;
    assert!(context_uq_idx.contains("UNIQUE INDEX"), "{context_uq_idx}");
    assert!(
        context_uq_idx.contains("NULLS NOT DISTINCT"),
        "{context_uq_idx}"
    );
    assert!(
        context_uq_idx.contains("(source_key, facility_id, context_type, period_year)"),
        "{context_uq_idx}"
    );

    let energy_unique_def: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)::text FROM pg_constraint
         WHERE conname = 'network_facility_energy_source_uq'",
    )
    .fetch_one(&pool)
    .await
    .expect("read energy unique constraint");
    assert!(
        energy_unique_def
            .contains("UNIQUE NULLS NOT DISTINCT (source_key, facility_id, metric, period_year)"),
        "{energy_unique_def}"
    );
    let context_unique_def: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)::text FROM pg_constraint
         WHERE conname = 'network_facility_context_uq'",
    )
    .fetch_one(&pool)
    .await
    .expect("read context unique constraint");
    assert!(
        context_unique_def.contains(
            "UNIQUE NULLS NOT DISTINCT (source_key, facility_id, context_type, period_year)"
        ),
        "{context_unique_def}"
    );

    let energy_checks: Vec<String> = sqlx::query_scalar(
        "SELECT conname::text FROM pg_constraint
         WHERE conrelid = 'network_facility_energy'::regclass AND contype = 'c'
         ORDER BY conname",
    )
    .fetch_all(&pool)
    .await
    .expect("read energy check constraints");
    assert_eq!(
        energy_checks,
        vec![
            "network_facility_energy_metric_check",
            "network_facility_energy_period_year_check",
            "network_facility_energy_provenance_check",
            "network_facility_energy_pue_chk",
            "network_facility_energy_source_url_chk",
            "network_facility_energy_value_check",
        ]
    );
    let context_checks: Vec<String> = sqlx::query_scalar(
        "SELECT conname::text FROM pg_constraint
         WHERE conrelid = 'network_facility_context'::regclass AND contype = 'c'
         ORDER BY conname",
    )
    .fetch_all(&pool)
    .await
    .expect("read context check constraints");
    assert_eq!(
        context_checks,
        vec![
            "network_facility_context_context_type_check",
            "network_facility_context_period_year_check",
            "network_facility_context_provenance_check",
            "network_facility_context_value_check",
        ]
    );

    let cascade_defs: Vec<(String, String)> = sqlx::query_as(
        "SELECT conname::text, pg_get_constraintdef(oid)::text
         FROM pg_constraint
         WHERE conname IN (
             'network_facility_energy_facility_id_fkey',
             'network_facility_energy_source_key_fkey',
             'network_facility_context_facility_id_fkey',
             'network_facility_context_source_key_fkey'
         )
         ORDER BY conname",
    )
    .fetch_all(&pool)
    .await
    .expect("read facility/context foreign keys");
    assert_eq!(cascade_defs.len(), 4);
    for (name, definition) in &cascade_defs {
        if name.ends_with("_facility_id_fkey") {
            assert!(
                definition.contains("REFERENCES network_facilities(id) ON DELETE CASCADE"),
                "{name}: {definition}"
            );
        } else {
            assert!(
                definition.contains("REFERENCES source_catalog(key)"),
                "{name}: {definition}"
            );
            assert!(
                !definition.contains("ON DELETE CASCADE"),
                "{name}: {definition}"
            );
        }
    }

    for (table, trigger) in [
        (ENERGY_TABLE, "network_facility_energy_set_updated_at"),
        (CONTEXT_TABLE, "network_facility_context_set_updated_at"),
    ] {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*)
             FROM pg_trigger t
             JOIN pg_class c ON c.oid = t.tgrelid
             JOIN pg_proc p ON p.oid = t.tgfoid
             WHERE c.relname = $1 AND t.tgname = $2
               AND NOT t.tgisinternal AND p.proname = 'set_updated_at'",
        )
        .bind(table)
        .bind(trigger)
        .fetch_one(&pool)
        .await
        .expect("inspect set_updated_at trigger");
        assert_eq!(count, 1, "missing set_updated_at trigger on {table}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_energy_context_grants_and_sequences_are_read_only_for_api_and_backup(
    pool: PgPool,
) {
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
    for table in [ENERGY_TABLE, CONTEXT_TABLE] {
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
            assert_eq!(api, expected, "rf_api {privilege} on {qualified}");

            let backup: bool =
                sqlx::query_scalar("SELECT has_table_privilege('rf_backup', $1::text, $2::text)")
                    .bind(&qualified)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect rf_backup table privilege");
            assert_eq!(backup, expected, "rf_backup {privilege} on {qualified}");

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
            "PUBLIC must not have privileges on {qualified}"
        );
    }

    for sequence in [
        "network_facility_energy_id_seq",
        "network_facility_context_id_seq",
    ] {
        let qualified = format!("public.{sequence}");
        let exists: Option<String> = sqlx::query_scalar("SELECT to_regclass($1)::text")
            .bind(&qualified)
            .fetch_one(&pool)
            .await
            .expect("inspect sequence existence");
        assert!(exists.is_some(), "missing sequence {qualified}");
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
                assert!(!granted, "{role} must not have {privilege} on {qualified}");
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
            "PUBLIC must not have privileges on {qualified}"
        );
    }

    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, status)
         VALUES ('PEERINGDB', 'ENERGY', 'synthetic-energy', 'RUNNING')",
    )
    .execute(&pool)
    .await
    .expect("ENERGY import_kind must be accepted");

    assert_check_violation(
        &pool,
        "invalid import kind",
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, status)
         VALUES ('PEERINGDB', 'ENERGY_CONTEXT', 'synthetic-bad', 'RUNNING')",
        &["network_import_runs_import_kind_chk"],
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn facility_energy_context_constraints_accept_contract_rows_and_reject_invalid(pool: PgPool) {
    let facility_id = seed_facility(&pool, "fac:schema-energy-context").await;

    let metrics = [
        ("IT_POWER_KW", 500.0, "kW"),
        ("TOTAL_POWER_MW", 0.5, "MW"),
        ("ENERGY_KWH_YEAR", 1_000_000.0, "kWh/year"),
        ("PUE", 1.0, "ratio"),
        ("WUE_L_PER_KWH", 1.8, "L/kWh"),
        ("ERF", 0.0, "ratio"),
        ("REF", 1.0, "ratio"),
        ("WATER_M3_YEAR", 0.0, "m3"),
        ("RACK_COUNT", 10.0, "racks"),
        ("OCCUPANCY_PCT", 50.0, "percent"),
        ("TIER", 3.0, "tier"),
    ];
    for (metric, value, unit) in metrics {
        sqlx::query(
            "INSERT INTO network_facility_energy (
                 facility_id, source_key, metric, value, unit, period_year,
                 provenance, source_url
             ) VALUES ($1, 'PEERINGDB', $2, $3, $4, 2024, 'SOURCE', $5)",
        )
        .bind(facility_id)
        .bind(metric)
        .bind(value)
        .bind(unit)
        .bind((metric == "IT_POWER_KW").then_some("https://example.test/disclosures/valid"))
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("insert valid metric {metric}: {error}"));
    }

    for (year, provenance, source_url) in [
        (2000, "SOURCE", None),
        (2100, "SOURCE", None),
        (2023, "SELF_REPORTED", None),
        (
            2022,
            "OPERATOR_DISCLOSURE",
            Some("http://example.test/disclosures/legacy"),
        ),
    ] {
        sqlx::query(
            "INSERT INTO network_facility_energy (
                 facility_id, source_key, metric, value, unit, period_year,
                 provenance, source_url
             ) VALUES (
                 $1, 'PEERINGDB', 'IT_POWER_KW', 450, 'kW', $2, $3, $4
             )",
        )
        .bind(facility_id)
        .bind(year)
        .bind(provenance)
        .bind(source_url)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("insert valid provenance {provenance}: {error}"));
    }

    let defaults: (bool, bool) = sqlx::query_as(
        "SELECT active, fetched_at IS NOT NULL
         FROM network_facility_energy
         WHERE facility_id = $1 AND metric = 'IT_POWER_KW' AND period_year = 2024",
    )
    .bind(facility_id)
    .fetch_one(&pool)
    .await
    .expect("inspect energy defaults");
    assert_eq!(defaults, (true, true));

    let energy_cases = [
        (
            "energy negative value",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'IT_POWER_KW', -1, 'kW', 2021, 'SOURCE')"
            ),
            "network_facility_energy_value_check",
        ),
        (
            "energy PUE below 1",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'PUE', 0.9, 'ratio', 2021, 'SOURCE')"
            ),
            "network_facility_energy_pue_chk",
        ),
        (
            "energy bad metric",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'POWER', 1, 'kW', 2021, 'SOURCE')"
            ),
            "network_facility_energy_metric_check",
        ),
        (
            "energy year below range",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'IT_POWER_KW', 1, 'kW', 1999, 'SOURCE')"
            ),
            "network_facility_energy_period_year_check",
        ),
        (
            "energy year above range",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'IT_POWER_KW', 1, 'kW', 2101, 'SOURCE')"
            ),
            "network_facility_energy_period_year_check",
        ),
        (
            "energy bad provenance",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'IT_POWER_KW', 1, 'kW', 2021, 'ESTIMATED')"
            ),
            "network_facility_energy_provenance_check",
        ),
        (
            "energy source_url ftp",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance, source_url
                 ) VALUES (
                     {facility_id}, 'PEERINGDB', 'IT_POWER_KW', 1, 'kW', 2021, 'SOURCE',
                     'ftp://example.test/disclosure'
                 )"
            ),
            "network_facility_energy_source_url_chk",
        ),
        (
            "energy source_url credentials",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance, source_url
                 ) VALUES (
                     {facility_id}, 'PEERINGDB', 'IT_POWER_KW', 1, 'kW', 2021, 'SOURCE',
                     'https://example.test/@bad'
                 )"
            ),
            "network_facility_energy_source_url_chk",
        ),
    ];
    for (label, sql, expected) in &energy_cases {
        assert_check_violation(&pool, label, sql, &[expected]).await;
    }

    let long_url = format!("https://example.test/{}", "a".repeat(501));
    assert_check_violation(
        &pool,
        "energy source_url over 500 chars",
        &format!(
            "INSERT INTO network_facility_energy (
                 facility_id, source_key, metric, value, unit, period_year, provenance, source_url
             ) VALUES (
                 {facility_id}, 'PEERINGDB', 'IT_POWER_KW', 1, 'kW', 2021, 'SOURCE', '{long_url}'
             )"
        ),
        &["network_facility_energy_source_url_chk"],
    )
    .await;

    assert_unique_violation(
        &pool,
        "energy duplicate key",
        &format!(
            "INSERT INTO network_facility_energy (
                 facility_id, source_key, metric, value, unit, period_year, provenance
             ) VALUES ({facility_id}, 'PEERINGDB', 'IT_POWER_KW', 999, 'kW', 2024, 'SOURCE')"
        ),
        "network_facility_energy_source_uq",
    )
    .await;

    for (label, facility, source, expected) in [
        (
            "energy missing facility FK",
            "9999999",
            "PEERINGDB",
            "network_facility_energy_facility_id_fkey",
        ),
        (
            "energy missing source FK",
            "9999999",
            "NO_SUCH_ENERGY_SOURCE",
            "network_facility_energy_source_key_fkey",
        ),
    ] {
        let sql = if facility == "9999999" && source != "PEERINGDB" {
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, '{source}', 'IT_POWER_KW', 1, 'kW', 2021, 'SOURCE')"
            )
        } else {
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility}, '{source}', 'IT_POWER_KW', 1, 'kW', 2021, 'SOURCE')"
            )
        };
        assert_check_violation(&pool, label, &sql, &[expected]).await;
    }

    let context_rows = [
        ("GRID_PROXIMITY", 1.2, "km", Some(2024), "DERIVED"),
        ("WATER_RISK", 2.1, "score", Some(2024), "SOURCE"),
        ("SOLAR_PVOUT", 3.2, "kWh/kWp/day", Some(2024), "SOURCE"),
        ("WIND_POWER_DENSITY", 420.0, "W/m2", Some(2024), "SOURCE"),
        ("POWER_PLANT_PROXIMITY", 8.4, "km", Some(2021), "DERIVED"),
    ];
    for (context_type, value, unit, period_year, provenance) in context_rows {
        sqlx::query(
            "INSERT INTO network_facility_context (
                 facility_id, source_key, context_type, value, unit, period_year, provenance
             ) VALUES ($1, 'PEERINGDB', $2, $3, $4, $5, $6)",
        )
        .bind(facility_id)
        .bind(context_type)
        .bind(value)
        .bind(unit)
        .bind(period_year)
        .bind(provenance)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("insert valid context {context_type}: {error}"));
    }
    for (context_type, value, unit, period_year) in [
        ("WATER_RISK", 2.5, "score", None),
        ("WATER_RISK", 2.6, "score", Some(2000)),
        ("WATER_RISK", 2.7, "score", Some(2100)),
    ] {
        sqlx::query(
            "INSERT INTO network_facility_context (
                 facility_id, source_key, context_type, value, unit, period_year, provenance
             ) VALUES ($1, 'PEERINGDB', $2, $3, $4, $5, 'SOURCE')",
        )
        .bind(facility_id)
        .bind(context_type)
        .bind(value)
        .bind(unit)
        .bind(period_year)
        .execute(&pool)
        .await
        .expect("insert context nullable/boundary year");
    }

    let context_defaults: (bool, bool) = sqlx::query_as(
        "SELECT active, fetched_at IS NOT NULL
         FROM network_facility_context
         WHERE facility_id = $1 AND context_type = 'POWER_PLANT_PROXIMITY'",
    )
    .bind(facility_id)
    .fetch_one(&pool)
    .await
    .expect("inspect context defaults");
    assert_eq!(context_defaults, (true, true));

    let context_cases = [
        (
            "context negative value",
            format!(
                "INSERT INTO network_facility_context (
                     facility_id, source_key, context_type, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'WATER_RISK', -1, 'score', 2025, 'SOURCE')"
            ),
            "network_facility_context_value_check",
        ),
        (
            "context bad type",
            format!(
                "INSERT INTO network_facility_context (
                     facility_id, source_key, context_type, value, unit, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'GRID', 1, 'km', 'DERIVED')"
            ),
            "network_facility_context_context_type_check",
        ),
        (
            "context year below range",
            format!(
                "INSERT INTO network_facility_context (
                     facility_id, source_key, context_type, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'WATER_RISK', 1, 'score', 1999, 'SOURCE')"
            ),
            "network_facility_context_period_year_check",
        ),
        (
            "context year above range",
            format!(
                "INSERT INTO network_facility_context (
                     facility_id, source_key, context_type, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'WATER_RISK', 1, 'score', 2101, 'SOURCE')"
            ),
            "network_facility_context_period_year_check",
        ),
        (
            "context bad provenance",
            format!(
                "INSERT INTO network_facility_context (
                     facility_id, source_key, context_type, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'PEERINGDB', 'WATER_RISK', 1, 'score', 2025, 'SELF_REPORTED')"
            ),
            "network_facility_context_provenance_check",
        ),
        (
            "context missing facility FK",
            "INSERT INTO network_facility_context (
                 facility_id, source_key, context_type, value, unit, provenance
             ) VALUES (9999999, 'PEERINGDB', 'WATER_RISK', 1, 'score', 'SOURCE')"
                .to_string(),
            "network_facility_context_facility_id_fkey",
        ),
        (
            "context missing source FK",
            format!(
                "INSERT INTO network_facility_context (
                     facility_id, source_key, context_type, value, unit, provenance
                 ) VALUES ({facility_id}, 'NO_SUCH_CONTEXT_SOURCE', 'WATER_RISK', 1, 'score', 'SOURCE')"
            ),
            "network_facility_context_source_key_fkey",
        ),
    ];
    for (label, sql, expected) in &context_cases {
        assert_check_violation(&pool, label, sql, &[expected]).await;
    }

    assert_unique_violation(
        &pool,
        "context duplicate key",
        &format!(
            "INSERT INTO network_facility_context (
                 facility_id, source_key, context_type, value, unit, period_year, provenance
             ) VALUES (
                 {facility_id}, 'PEERINGDB', 'WIND_POWER_DENSITY', 999, 'W/m2', 2024, 'SOURCE'
             )"
        ),
        "network_facility_context_uq",
    )
    .await;
    assert_unique_violation(
        &pool,
        "context duplicate null period_year key",
        &format!(
            "INSERT INTO network_facility_context (
                 facility_id, source_key, context_type, value, unit, period_year, provenance
             ) VALUES ({facility_id}, 'PEERINGDB', 'WATER_RISK', 3.0, 'score', NULL, 'SOURCE')"
        ),
        "network_facility_context_uq",
    )
    .await;

    let energy_id: i64 = sqlx::query_scalar(
        "SELECT id FROM network_facility_energy
         WHERE facility_id = $1 AND source_key = 'PEERINGDB'
           AND metric = 'IT_POWER_KW' AND period_year = 2024",
    )
    .bind(facility_id)
    .fetch_one(&pool)
    .await
    .expect("read energy id");
    sqlx::query(
        "UPDATE network_facility_energy SET updated_at = '2000-01-01T00:00:00Z' WHERE id = $1",
    )
    .bind(energy_id)
    .execute(&pool)
    .await
    .expect("age energy updated_at");
    sqlx::query("UPDATE network_facility_energy SET value = 501 WHERE id = $1")
        .bind(energy_id)
        .execute(&pool)
        .await
        .expect("update energy row");
    let energy_updated: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM network_facility_energy WHERE id = $1")
            .bind(energy_id)
            .fetch_one(&pool)
            .await
            .expect("read energy updated_at");
    assert_ne!(
        energy_updated.format("%Y").to_string(),
        "2000",
        "set_updated_at trigger must fire for network_facility_energy"
    );

    let context_id: i64 = sqlx::query_scalar(
        "SELECT id FROM network_facility_context
         WHERE facility_id = $1 AND source_key = 'PEERINGDB'
           AND context_type = 'WATER_RISK' AND period_year = 2024",
    )
    .bind(facility_id)
    .fetch_one(&pool)
    .await
    .expect("read context id");
    sqlx::query(
        "UPDATE network_facility_context SET updated_at = '2000-01-01T00:00:00Z' WHERE id = $1",
    )
    .bind(context_id)
    .execute(&pool)
    .await
    .expect("age context updated_at");
    sqlx::query("UPDATE network_facility_context SET value = 2.2 WHERE id = $1")
        .bind(context_id)
        .execute(&pool)
        .await
        .expect("update context row");
    let context_updated: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM network_facility_context WHERE id = $1")
            .bind(context_id)
            .fetch_one(&pool)
            .await
            .expect("read context updated_at");
    assert_ne!(
        context_updated.format("%Y").to_string(),
        "2000",
        "set_updated_at trigger must fire for network_facility_context"
    );

    sqlx::query("DELETE FROM network_facilities WHERE id = $1")
        .bind(facility_id)
        .execute(&pool)
        .await
        .expect("delete facility cascades");
    let remaining_energy: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_facility_energy WHERE facility_id = $1")
            .bind(facility_id)
            .fetch_one(&pool)
            .await
            .expect("count remaining energy rows");
    let remaining_context: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_facility_context WHERE facility_id = $1")
            .bind(facility_id)
            .fetch_one(&pool)
            .await
            .expect("count remaining context rows");
    assert_eq!(
        remaining_energy, 0,
        "energy rows must cascade on facility delete"
    );
    assert_eq!(
        remaining_context, 0,
        "context rows must cascade on facility delete"
    );
}

#[derive(sqlx::FromRow)]
struct SourceSeed {
    key: String,
    name: String,
    category: String,
    license: String,
    attribution: String,
    terms_url: String,
    privacy_review: String,
    enabled: bool,
    auth_mode: String,
    key_free: bool,
    license_status: String,
    consent_required: bool,
    data_freshness: String,
    refresh_interval_secs: i32,
    daily_budget: i32,
    stale_after_secs: i32,
    confidence: String,
}

async fn read_seed(pool: &PgPool, key: &str) -> SourceSeed {
    sqlx::query_as(
        "SELECT key::text, name, category::text, license, attribution,
                terms_url, privacy_review, enabled, auth_mode::text, key_free,
                license_status::text, consent_required, data_freshness::text,
                refresh_interval_secs, daily_budget, stale_after_secs,
                confidence::text
         FROM source_catalog WHERE key = $1",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|error| panic!("missing source seed {key}: {error}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn facility_energy_context_source_seeds_match_contract_and_have_no_data(pool: PgPool) {
    let approved_enabled: [(&str, &str, &str, &str, &str, &str); 4] = [
        (
            "WRI_POWER_PLANTS",
            "Global Power Plant Database v1.3.0",
            "CC BY 4.0",
            "https://datasets.wri.org/datasets/global-power-plant-database",
            "Global Power Plant Database v1.3.0",
            "POWER_PLANT_PROXIMITY",
        ),
        (
            "WRI_AQUEDUCT",
            "WRI Aqueduct 4.0 water risk",
            "CC BY 4.0",
            "https://www.wri.org/aqueduct/faq",
            "WRI Aqueduct 4.0",
            "Aqueduct 4.0",
        ),
        (
            "GLOBAL_SOLAR_ATLAS",
            "Global Solar Atlas 2.0",
            "CC BY 4.0 (World Bank/Solargis with mandatory World Bank terms and attribution)",
            "https://globalsolaratlas.info/support/terms-of-use",
            "Global Solar Atlas 2.0",
            "Solargis",
        ),
        (
            "GLOBAL_WIND_ATLAS",
            "Global Wind Atlas 4.0",
            "CC BY 4.0 (DTU/World Bank)",
            "https://globalwindatlas.info/en/about/TermsOfUse",
            "Global Wind Atlas 4.0",
            "DTU",
        ),
    ];
    for (key, name, license, terms_url, attribution_contains, privacy_contains) in approved_enabled
    {
        let seed = read_seed(&pool, key).await;
        assert_eq!(seed.key, key);
        assert_eq!(seed.name, name, "{key} name");
        assert_eq!(seed.category, "NETWORK_INFRA", "{key} category");
        assert_eq!(seed.license, license, "{key} license");
        assert_eq!(seed.terms_url, terms_url, "{key} terms_url");
        assert!(
            seed.attribution.contains(attribution_contains),
            "{key} attribution: {}",
            seed.attribution
        );
        assert!(
            seed.privacy_review.contains(privacy_contains),
            "{key} privacy_review: {}",
            seed.privacy_review
        );
        assert!(!seed.privacy_review.trim().is_empty());
        if key == "WRI_POWER_PLANTS" {
            assert!(
                seed.privacy_review.contains("v1.3.0") && seed.privacy_review.contains("2021"),
                "WRI_POWER_PLANTS privacy review must document v1.3.0 (2021): {}",
                seed.privacy_review
            );
            assert!(
                seed.license.contains("CC BY 4.0")
                    && seed.privacy_review.contains("POWER_PLANT_PROXIMITY"),
                "WRI_POWER_PLANTS license/context metadata"
            );
        }
        assert!(seed.enabled, "{key} must be enabled");
        assert_eq!(seed.license_status, "approved", "{key} license_status");
        assert!(!seed.consent_required, "{key} must not require consent");
        assert_eq!(seed.auth_mode, "FREE_NO_KEY", "{key} auth_mode");
        assert!(seed.key_free, "{key} key_free");
        assert_eq!(seed.data_freshness, "YEARLY", "{key} freshness");
        assert_eq!(seed.refresh_interval_secs, 31_536_000, "{key} refresh");
        assert_eq!(seed.daily_budget, 1, "{key} daily_budget");
        assert_eq!(seed.stale_after_secs, 31_536_000, "{key} stale_after");
        assert_eq!(seed.confidence, "MEDIUM", "{key} confidence");
        let freshness: Option<String> = sqlx::query_scalar(
            "SELECT data_freshness::text FROM source_freshness WHERE source_key = $1",
        )
        .bind(key)
        .fetch_optional(&pool)
        .await
        .expect("read source_freshness");
        assert_eq!(
            freshness.as_deref(),
            Some("YEARLY"),
            "{key} source_freshness"
        );
    }

    let approved_disabled: [(&str, &str, &str, &str, &str, bool, &str); 4] = [
        (
            "GLOBAL_ENERGY_MONITOR",
            "Global Energy Monitor",
            "CC BY 4.0 except TZ ID records",
            "https://globalenergymonitor.org/creative-commons-license/",
            "FREE_APPROVAL",
            false,
            "TZ ID",
        ),
        (
            "GREENCALCULUS_PUE_WUE",
            "GreenCalculus data-centre PUE/WUE benchmarks",
            "CC BY 4.0",
            "https://github.com/greencalculus/data-centre-pue-benchmarks",
            "FREE_NO_KEY",
            true,
            "benchmark",
        ),
        (
            "EDF_DC_BENCHMARKS",
            "EDF data-centre energy performance benchmarks",
            "Licence Ouverte 2.0",
            "https://opendata.edf.fr/datasets/performance-energetique-des-centres-de-donnees-edf",
            "FREE_NO_KEY",
            true,
            "benchmark",
        ),
        (
            "ENTSOE_TRANSPARENCY",
            "ENTSO-E Transparency Platform",
            "CC BY 4.0 only for items on ENTSO-E free re-use list",
            "https://transparencyplatform.zendesk.com/hc/en-us/articles/40921911218961-Legal-Terms-and-Conditions",
            "FREE_ACCOUNT",
            false,
            "Primary Owner",
        ),
    ];
    for (key, name, license_contains, terms_url, auth_mode, key_free, privacy_contains) in
        approved_disabled
    {
        let seed = read_seed(&pool, key).await;
        assert_eq!(seed.name, name, "{key} name");
        assert_eq!(seed.category, "NETWORK_INFRA", "{key} category");
        assert!(
            seed.license.contains(license_contains),
            "{key} license: {}",
            seed.license
        );
        assert_eq!(seed.terms_url, terms_url, "{key} terms_url");
        assert!(
            seed.privacy_review.contains(privacy_contains),
            "{key} privacy_review: {}",
            seed.privacy_review
        );
        assert!(!seed.enabled, "{key} must be disabled");
        assert_eq!(seed.license_status, "approved", "{key} license_status");
        assert!(!seed.consent_required, "{key} must not require consent");
        assert_eq!(seed.auth_mode, auth_mode, "{key} auth_mode");
        assert_eq!(seed.key_free, key_free, "{key} key_free");
        assert_eq!(seed.data_freshness, "YEARLY", "{key} freshness");
        assert_eq!(seed.refresh_interval_secs, 31_536_000, "{key} refresh");
        assert_eq!(seed.daily_budget, 1, "{key} daily_budget");
        assert_eq!(seed.stale_after_secs, 31_536_000, "{key} stale_after");
        assert_eq!(seed.confidence, "MEDIUM", "{key} confidence");
        let freshness: Option<String> = sqlx::query_scalar(
            "SELECT data_freshness::text FROM source_freshness WHERE source_key = $1",
        )
        .bind(key)
        .fetch_optional(&pool)
        .await
        .expect("read source_freshness");
        assert_eq!(
            freshness.as_deref(),
            Some("YEARLY"),
            "{key} source_freshness"
        );
    }

    let eed = read_seed(&pool, "EU_EED_DC_REPORTING").await;
    assert_eq!(
        eed.name,
        "European database on data centres (EED Article 12)"
    );
    assert_eq!(eed.category, "NETWORK_INFRA");
    assert_eq!(
        eed.license,
        "EU EED Article 12 / Delegated Regulation (EU) 2024/1364 aggregated EU database — API/reuse terms to verify"
    );
    assert_eq!(
        eed.attribution,
        "European Commission — European database on data centres (EED Article 12, Regulation (EU) 2024/1364)"
    );
    assert_eq!(
        eed.terms_url,
        "https://energy.ec.europa.eu/topics/energy-efficiency/energy-efficiency-targets-directive-and-rules/energy-efficiency-directive/energy-performance-data-centres_en"
    );
    assert!(!eed.enabled);
    assert_eq!(eed.license_status, "pending");
    assert!(!eed.consent_required);
    assert_eq!(eed.auth_mode, "FREE_NO_KEY");
    assert!(eed.key_free);
    assert_eq!(eed.data_freshness, "YEARLY");
    assert_eq!(eed.refresh_interval_secs, 2_592_000);
    assert_eq!(eed.daily_budget, 1);
    assert_eq!(eed.stale_after_secs, 31_536_000);
    assert_eq!(eed.confidence, "MEDIUM");
    assert!(
        eed.privacy_review.contains("agregaty"),
        "{}",
        eed.privacy_review
    );
    assert!(
        eed.privacy_review.contains("bez danych osobowych/raw"),
        "{}",
        eed.privacy_review
    );
    let eed_freshness: Option<String> = sqlx::query_scalar(
        "SELECT data_freshness::text FROM source_freshness WHERE source_key = 'EU_EED_DC_REPORTING'",
    )
    .fetch_one(&pool)
    .await
    .expect("read EU_EED_DC_REPORTING freshness");
    assert_eq!(eed_freshness.as_deref(), Some("YEARLY"));

    let nlr = read_seed(&pool, "NLR_ESIF_BENCHMARKS").await;
    assert_eq!(nlr.name, "NREL/ESIF PUE benchmarks");
    assert_eq!(nlr.category, "NETWORK_INFRA");
    assert_eq!(nlr.license, "Public PUE timeseries (terms to verify)");
    assert_eq!(nlr.terms_url, "https://www.nrel.gov/");
    assert!(!nlr.enabled);
    assert_eq!(nlr.license_status, "pending");
    assert!(!nlr.consent_required);
    assert_eq!(nlr.auth_mode, "FREE_NO_KEY");
    assert!(nlr.key_free);
    assert_eq!(nlr.data_freshness, "UNKNOWN");
    assert_eq!(nlr.refresh_interval_secs, 2_592_000);
    assert_eq!(nlr.daily_budget, 1);
    assert_eq!(nlr.stale_after_secs, 31_536_000);
    assert_eq!(nlr.confidence, "MEDIUM");
    assert!(
        nlr.privacy_review.contains("NREL/ESIF"),
        "{}",
        nlr.privacy_review
    );
    let nlr_freshness: Option<String> = sqlx::query_scalar(
        "SELECT data_freshness::text FROM source_freshness WHERE source_key = 'NLR_ESIF_BENCHMARKS'",
    )
    .fetch_one(&pool)
    .await
    .expect("read NLR_ESIF_BENCHMARKS freshness");
    assert_eq!(nlr_freshness.as_deref(), Some("UNKNOWN"));

    let public = read_seed(&pool, "FACILITY_ENERGY_PUBLIC").await;
    assert_eq!(public.name, "Public facility energy disclosures");
    assert_eq!(public.category, "NETWORK_INFRA");
    assert_eq!(
        public.license,
        "Per-disclosure license/consent; no single open per-facility source"
    );
    assert_eq!(
        public.terms_url,
        "https://energy.ec.europa.eu/topics/energy-efficiency/energy-efficiency-targets-directive-and-rules/energy-efficiency-directive/energy-performance-data-centres_en"
    );
    assert!(!public.enabled);
    assert_eq!(public.license_status, "pending");
    assert!(
        public.consent_required,
        "FACILITY_ENERGY_PUBLIC must require consent"
    );
    assert_eq!(public.auth_mode, "FREE_APPROVAL");
    assert!(!public.key_free);
    assert_eq!(public.data_freshness, "UNKNOWN");
    assert_eq!(public.refresh_interval_secs, 2_592_000);
    assert_eq!(public.daily_budget, 1);
    assert_eq!(public.stale_after_secs, 31_536_000);
    assert_eq!(public.confidence, "MEDIUM");
    assert!(
        public.privacy_review.contains("ujawnienia"),
        "{}",
        public.privacy_review
    );
    assert!(
        public.privacy_review.contains("source_url"),
        "{}",
        public.privacy_review
    );
    assert!(
        public.privacy_review.contains("consent"),
        "{}",
        public.privacy_review
    );
    let public_freshness: Option<String> = sqlx::query_scalar(
        "SELECT data_freshness::text FROM source_freshness WHERE source_key = 'FACILITY_ENERGY_PUBLIC'",
    )
    .fetch_one(&pool)
    .await
    .expect("read FACILITY_ENERGY_PUBLIC freshness");
    assert_eq!(public_freshness.as_deref(), Some("UNKNOWN"));

    let seeded_sources = [
        "WRI_POWER_PLANTS",
        "WRI_AQUEDUCT",
        "GLOBAL_SOLAR_ATLAS",
        "GLOBAL_WIND_ATLAS",
        "GLOBAL_ENERGY_MONITOR",
        "GREENCALCULUS_PUE_WUE",
        "EDF_DC_BENCHMARKS",
        "ENTSOE_TRANSPARENCY",
        "EU_EED_DC_REPORTING",
        "NLR_ESIF_BENCHMARKS",
        "FACILITY_ENERGY_PUBLIC",
    ];
    for key in seeded_sources {
        for table in [
            "network_facility_energy",
            "network_facility_context",
            "network_import_runs",
            "worker_catalog",
        ] {
            let query = format!("SELECT count(*) FROM {table} WHERE source_key = $1");
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
                .bind(key)
                .fetch_one(&pool)
                .await
                .unwrap_or_else(|error| panic!("count {table} for {key}: {error}"));
            assert_eq!(
                count, 0,
                "{key} must not ship data/workers/imports in {table}"
            );
        }
    }

    let energy_total: i64 = sqlx::query_scalar("SELECT count(*) FROM network_facility_energy")
        .fetch_one(&pool)
        .await
        .expect("count seeded energy rows");
    let context_total: i64 = sqlx::query_scalar("SELECT count(*) FROM network_facility_context")
        .fetch_one(&pool)
        .await
        .expect("count seeded context rows");
    assert_eq!(energy_total, 0, "no seeded facility energy rows");
    assert_eq!(context_total, 0, "no seeded facility context rows");
}
