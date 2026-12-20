//! Migration 0063 country coverage schema, seeds, constraints, triggers, grants,
//! and sequences for `network_coverage_units` and `network_coverage_stats`.
//!
//! Run with a local PostGIS database:
//! `cargo test -p api-server --test network_coverage_schema -- --ignored`

use sqlx::PgPool;

const COVERAGE_TABLES: &[&str] = &["network_coverage_units", "network_coverage_stats"];
const COVERAGE_SEQUENCES: &[&str] = &[
    "network_coverage_units_id_seq",
    "network_coverage_stats_id_seq",
];

const APPROVED_ENABLED_PACKS: &[(&str, &str)] = &[
    ("ARCEP_COVERAGE", "FR"),
    ("OFCOM_CONNECTED_NATIONS", "GB"),
    ("RTR_BROADBAND_ATLAS", "AT"),
    ("ANACOM_COVERAGE", "PT"),
];

const RESTORED_APPROVED_DISABLED: &[&str] = &[
    "IT_AGCOM_COVERAGE",
    "OSPAR_ODIMS",
    "ICES_DATA",
    "UNEP_MAP",
    "GLOBAL_ENERGY_MONITOR",
    "FCC_FSS",
    "FCC_SUBMARINE_LANDING_LICENSES",
    "GREENCALCULUS_PUE_WUE",
    "EDF_DC_BENCHMARKS",
    "ENTSOE_TRANSPARENCY",
    "MARINE_REGIONS",
    "NATURAL_EARTH",
];

const RESTORED_PENDING_DISABLED: &[&str] = &[
    "RPKI_RIPE",
    "NLR_ESIF_BENCHMARKS",
    "BGP_TOOLS",
    "ISOC_PULSE",
    "BEACONDB",
    "CEF_TEN_T",
    "EU_BROADBAND_COVERAGE",
    "EU_DESI_DIGITAL_DECADE",
    "EU_NATIONAL_COVERAGE",
    "TOPOLOGY_ZOO",
];

const RESTORED_PENDING_CONSENT: &[&str] = &[
    "TELEGEOGRAPHY",
    "INFRAPEDIA",
    "DATACENTER_MAP",
    "SUBMARINE_NETWORKS",
    "ITU_BBMAPS",
    "IX_F_IXPDB",
    "BAXTEL",
    "CLOUDSCENE",
    "DATACENTERS_COM",
    "FIBERLOCATOR",
    "LIGHTSOURCE",
    "VETRO_FIBERMAP",
    "CAIDA_AS_RANK",
    "CAIDA_ITDK",
    "CLOUD_CDN_POPS",
    "ITU_SNS",
    "FACILITY_ENERGY_PUBLIC",
];

type FullColumnRow = (
    String,
    String,
    String,
    String,
    Option<i32>,
    Option<i32>,
    Option<i32>,
);

fn expected_column(
    name: &'static str,
    data_type: &'static str,
    udt_name: &'static str,
    is_nullable: &'static str,
    numeric: (Option<i32>, Option<i32>),
    max_length: Option<i32>,
) -> FullColumnRow {
    (
        name.to_string(),
        data_type.to_string(),
        udt_name.to_string(),
        is_nullable.to_string(),
        numeric.0,
        numeric.1,
        max_length,
    )
}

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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_tables_have_exact_columns_indexes_triggers_and_no_pii_or_raster_fields(
    pool: PgPool,
) {
    let table_names: Vec<String> = sqlx::query_scalar(
        "SELECT table_name
         FROM information_schema.tables
         WHERE table_schema = 'public' AND table_name LIKE 'network_coverage%'
         ORDER BY table_name",
    )
    .fetch_all(&pool)
    .await
    .expect("list coverage tables");
    assert_eq!(
        table_names,
        vec![
            "network_coverage_stats".to_string(),
            "network_coverage_units".to_string()
        ],
        "0063 must expose only aggregate coverage units and stats"
    );

    let expected_columns: &[(&str, &[&str])] = &[
        (
            "network_coverage_units",
            &[
                "id",
                "source_key",
                "country_code",
                "unit_code",
                "unit_name",
                "level",
                "geom",
                "fetched_at",
                "active",
                "created_at",
                "updated_at",
            ],
        ),
        (
            "network_coverage_stats",
            &[
                "id",
                "unit_id",
                "source_key",
                "technology",
                "metric",
                "value",
                "unit",
                "period_date",
                "geography_type",
                "fetched_at",
                "active",
                "created_at",
                "updated_at",
            ],
        ),
    ];
    for (table, expected) in expected_columns {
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
        assert!(exists, "missing coverage table {table}");

        let columns: Vec<String> = sqlx::query_scalar(
            "SELECT column_name
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
             ORDER BY ordinal_position",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .expect("inspect coverage columns");
        assert_eq!(columns, *expected, "{table} columns");

        let forbidden: Vec<String> = sqlx::query_scalar(
            "SELECT column_name
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
               AND (column_name IN (
                   'raw', 'raw_data', 'raw_payload', 'raw_record', 'postcode',
                   'address', 'address1', 'latitude', 'longitude', 'lat', 'lon',
                   'email', 'phone', 'contact', 'contact_email', 'contact_phone',
                   'operator_customer', 'customer', 'customer_name', 'notes',
                   'cell', 'raster', 'raster_cell', 'raster_value', 'raster_geom'
               )
               OR column_name LIKE 'postcode%'
               OR column_name LIKE 'address%'
               OR column_name LIKE 'raw_%'
               OR column_name LIKE 'contact_%'
               OR column_name LIKE 'operator_customer%'
               OR column_name LIKE '%email%'
               OR column_name LIKE '%phone%'
               OR column_name LIKE '%raster%'
               OR column_name LIKE '%cell%')",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .expect("inspect forbidden columns");
        assert!(
            forbidden.is_empty(),
            "{table} must not expose PII/postcode/address/contact/raw/raster/cell columns: {forbidden:?}"
        );
    }

    let expected_full_columns = [
        (
            "network_coverage_units",
            vec![
                expected_column("id", "bigint", "int8", "NO", (Some(64), Some(0)), None),
                expected_column("source_key", "text", "text", "NO", (None, None), None),
                expected_column(
                    "country_code",
                    "character",
                    "bpchar",
                    "NO",
                    (None, None),
                    Some(2),
                ),
                expected_column("unit_code", "text", "text", "NO", (None, None), None),
                expected_column("unit_name", "text", "text", "NO", (None, None), None),
                expected_column("level", "text", "text", "NO", (None, None), None),
                expected_column(
                    "geom",
                    "USER-DEFINED",
                    "geometry",
                    "YES",
                    (None, None),
                    None,
                ),
                expected_column(
                    "fetched_at",
                    "timestamp with time zone",
                    "timestamptz",
                    "NO",
                    (None, None),
                    None,
                ),
                expected_column("active", "boolean", "bool", "NO", (None, None), None),
                expected_column(
                    "created_at",
                    "timestamp with time zone",
                    "timestamptz",
                    "NO",
                    (None, None),
                    None,
                ),
                expected_column(
                    "updated_at",
                    "timestamp with time zone",
                    "timestamptz",
                    "NO",
                    (None, None),
                    None,
                ),
            ],
        ),
        (
            "network_coverage_stats",
            vec![
                expected_column("id", "bigint", "int8", "NO", (Some(64), Some(0)), None),
                expected_column("unit_id", "bigint", "int8", "NO", (Some(64), Some(0)), None),
                expected_column("source_key", "text", "text", "NO", (None, None), None),
                expected_column("technology", "text", "text", "NO", (None, None), None),
                expected_column("metric", "text", "text", "NO", (None, None), None),
                expected_column(
                    "value",
                    "numeric",
                    "numeric",
                    "NO",
                    (Some(18), Some(4)),
                    None,
                ),
                expected_column("unit", "text", "text", "NO", (None, None), None),
                expected_column("period_date", "date", "date", "NO", (None, None), None),
                expected_column("geography_type", "text", "text", "NO", (None, None), None),
                expected_column(
                    "fetched_at",
                    "timestamp with time zone",
                    "timestamptz",
                    "NO",
                    (None, None),
                    None,
                ),
                expected_column("active", "boolean", "bool", "NO", (None, None), None),
                expected_column(
                    "created_at",
                    "timestamp with time zone",
                    "timestamptz",
                    "NO",
                    (None, None),
                    None,
                ),
                expected_column(
                    "updated_at",
                    "timestamp with time zone",
                    "timestamptz",
                    "NO",
                    (None, None),
                    None,
                ),
            ],
        ),
    ];
    for (table, expected) in expected_full_columns {
        let actual: Vec<FullColumnRow> = sqlx::query_as(
            "SELECT column_name, data_type, udt_name, is_nullable,
                    numeric_precision, numeric_scale, character_maximum_length
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
             ORDER BY ordinal_position",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .unwrap_or_else(|error| panic!("inspect full column types for {table}: {error}"));
        assert_eq!(actual, expected, "{table} full column types/nullability");
    }

    let geojson_columns: Vec<(String, String, String, String, i32)> = sqlx::query_as(
        "SELECT f_table_name, f_geometry_column, type, srid::text,
                (SELECT count(*)::int FROM information_schema.columns c
                 WHERE c.table_schema = 'public' AND c.table_name = f_table_name
                   AND c.udt_name IN ('geometry', 'geography', 'raster'))
         FROM geometry_columns
         WHERE f_table_schema = 'public'
           AND f_table_name IN ('network_coverage_units', 'network_coverage_stats')
         ORDER BY f_table_name, f_geometry_column",
    )
    .fetch_all(&pool)
    .await
    .expect("inspect coverage geometry columns");
    assert_eq!(
        geojson_columns,
        vec![(
            "network_coverage_units".to_string(),
            "geom".to_string(),
            "MULTIPOLYGON".to_string(),
            "4326".to_string(),
            1
        )],
        "only aggregate unit geometry is allowed"
    );

    let expected_indexes: &[(&str, &str)] = &[
        ("network_coverage_units_geom_gist", "network_coverage_units"),
        (
            "network_coverage_units_country_idx",
            "network_coverage_units",
        ),
        ("network_coverage_units_uq", "network_coverage_units"),
        ("network_coverage_stats_unit_idx", "network_coverage_stats"),
        (
            "network_coverage_stats_source_idx",
            "network_coverage_stats",
        ),
        ("network_coverage_stats_uq", "network_coverage_stats"),
    ];
    for (index, table) in expected_indexes {
        let matches: i64 = sqlx::query_scalar(
            "SELECT count(*)
             FROM pg_indexes
             WHERE schemaname = 'public' AND tablename = $1 AND indexname = $2",
        )
        .bind(table)
        .bind(index)
        .fetch_one(&pool)
        .await
        .expect("inspect index");
        assert_eq!(matches, 1, "missing index {index} on {table}");
    }

    let geom_index_def: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes
         WHERE schemaname = 'public' AND indexname = 'network_coverage_units_geom_gist'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect geom gist index");
    assert!(
        geom_index_def.contains("USING gist (geom)"),
        "geom index must be a GiST index on geom: {geom_index_def}"
    );
    assert!(
        geom_index_def.contains("WHERE (geom IS NOT NULL)"),
        "geom index must be partial WHERE geom IS NOT NULL: {geom_index_def}"
    );

    let country_index_def: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes
         WHERE schemaname = 'public' AND indexname = 'network_coverage_units_country_idx'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect country index");
    assert!(
        country_index_def.contains("(country_code, level, active)"),
        "country index columns: {country_index_def}"
    );

    let unit_index_def: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes
         WHERE schemaname = 'public' AND indexname = 'network_coverage_stats_unit_idx'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect stat unit index");
    assert!(
        unit_index_def.contains("(unit_id, period_date DESC)"),
        "stats unit index must sort period_date DESC: {unit_index_def}"
    );

    let source_index_def: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes
         WHERE schemaname = 'public' AND indexname = 'network_coverage_stats_source_idx'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect stat source index");
    assert!(
        source_index_def.contains("(source_key, active)"),
        "stats source index columns: {source_index_def}"
    );

    let stats_uq_def: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes
         WHERE schemaname = 'public' AND indexname = 'network_coverage_stats_uq'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect stats unique index");
    assert!(
        stats_uq_def.contains("NULLS NOT DISTINCT"),
        "stats unique key must use NULLS NOT DISTINCT: {stats_uq_def}"
    );
    assert!(
        stats_uq_def
            .contains("(source_key, unit_id, technology, metric, period_date, geography_type)"),
        "stats unique columns: {stats_uq_def}"
    );

    for (table, trigger) in [
        (
            "network_coverage_units",
            "network_coverage_units_set_updated_at",
        ),
        (
            "network_coverage_stats",
            "network_coverage_stats_set_updated_at",
        ),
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
        .expect("inspect trigger");
        assert_eq!(count, 1, "missing set_updated_at trigger on {table}");
    }

    let constraint_count: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM pg_constraint con
         JOIN pg_class c ON c.oid = con.conrelid
         WHERE c.relname IN ('network_coverage_units', 'network_coverage_stats')
           AND con.contype = 'c'",
    )
    .fetch_one(&pool)
    .await
    .expect("count coverage check constraints");
    assert_eq!(
        constraint_count, 7,
        "expected level/name plus technology/metric/unit/value/geography constraints"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_tables_and_sequences_are_read_only_for_api_and_backup(pool: PgPool) {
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
    for table in COVERAGE_TABLES {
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

    for sequence in COVERAGE_SEQUENCES {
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
                assert!(
                    backup,
                    "rf_backup must have {privilege} on {qualified} for dumps"
                );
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
            "PUBLIC must not have privileges on sequence {qualified}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_source_seeds_have_expected_gates_freshness_and_no_coverage_data(pool: PgPool) {
    type PackSeed = (
        String,
        String,
        String,
        bool,
        String,
        bool,
        String,
        String,
        bool,
        String,
        String,
        i32,
        i32,
        i32,
        String,
    );
    for (key, country_code) in APPROVED_ENABLED_PACKS {
        let row: PackSeed = sqlx::query_as(
            "SELECT category, license, attribution, enabled, license_status,
                    consent_required, auth_mode, terms_url, key_free,
                    data_freshness, confidence, refresh_interval_secs,
                    daily_budget, stale_after_secs, privacy_review
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing coverage pack seed {key}: {error}"));
        assert_eq!(row.0, "NETWORK_INFRA", "{key} category");
        assert!(row.3, "{key} must be enabled");
        assert_eq!(row.4, "approved", "{key} license_status");
        assert!(!row.5, "{key} must not require consent");
        assert_eq!(row.6, "FREE_NO_KEY", "{key} auth_mode");
        assert!(row.7.starts_with("https://"), "{key} terms_url");
        assert!(row.8, "{key} key_free");
        assert_eq!(row.9, "QUARTERLY", "{key} data_freshness");
        assert_eq!(row.10, "MEDIUM", "{key} confidence");
        assert_eq!(row.12, 1, "{key} daily_budget");
        assert!(!row.14.trim().is_empty(), "{key} privacy_review");
        assert!(
            row.14.contains("LAU") || row.14.to_ascii_lowercase().contains("gmin"),
            "{key} privacy review must describe LAU/gmina aggregates: {}",
            row.14
        );
        let freshness: Option<String> =
            sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = $1")
                .bind(key)
                .fetch_optional(&pool)
                .await
                .expect("inspect source_freshness");
        assert_eq!(
            freshness.as_deref(),
            Some("QUARTERLY"),
            "{key} source_freshness"
        );
        let worker_seeds: i64 =
            sqlx::query_scalar("SELECT count(*) FROM worker_catalog WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count pack worker seeds");
        assert_eq!(
            worker_seeds, 0,
            "{key} is an offline CLI pack and must not have a network worker seed"
        );
        let runs: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_import_runs WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count pack import runs");
        assert_eq!(runs, 0, "{key} must not ship real/coverage data");
        let units: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_coverage_units WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count pack coverage units");
        assert_eq!(units, 0, "{key} must not ship coverage units");
        let stats: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_coverage_stats WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count pack coverage stats");
        assert_eq!(stats, 0, "{key} must not ship coverage stats");
        let _ = country_code;
    }

    let expected_pack_metadata = [
        (
            "ARCEP_COVERAGE",
            "Licence Ouverte / Open Licence (Etalab)",
            "https://www.data.gouv.fr/datasets/mon-reseau-mobile",
            7_776_000,
            15_552_000,
        ),
        (
            "OFCOM_CONNECTED_NATIONS",
            "Open Government Licence v3.0",
            "https://www.ofcom.org.uk/about-ofcom/our-research/opendata",
            15_552_000,
            31_536_000,
        ),
        (
            "RTR_BROADBAND_ATLAS",
            "CC BY 3.0 AT",
            "https://www.data.gv.at/breitbandatlas",
            7_776_000,
            15_552_000,
        ),
        (
            "ANACOM_COVERAGE",
            "CC BY 4.0",
            "https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas",
            7_776_000,
            15_552_000,
        ),
    ];
    for (key, license, terms_url, refresh, stale) in expected_pack_metadata {
        let (actual_license, actual_terms, actual_attribution, actual_refresh, actual_stale): (
            String,
            String,
            String,
            i32,
            i32,
        ) = sqlx::query_as(
            "SELECT license, terms_url, attribution, refresh_interval_secs, stale_after_secs
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .expect("read pack metadata");
        assert_eq!(actual_license, license, "{key} license");
        assert_eq!(actual_terms, terms_url, "{key} terms_url");
        assert_eq!(actual_refresh, refresh, "{key} refresh_interval_secs");
        assert_eq!(actual_stale, stale, "{key} stale_after_secs");
        let attribution_lower = actual_attribution.to_ascii_lowercase();
        match key {
            "ARCEP_COVERAGE" => assert!(attribution_lower.contains("arcep"), "{key}"),
            "OFCOM_CONNECTED_NATIONS" => assert!(attribution_lower.contains("ofcom"), "{key}"),
            "RTR_BROADBAND_ATLAS" => {
                assert!(
                    actual_attribution.contains("RTR-GmbH")
                        && actual_attribution.contains("Breitbandbüro"),
                    "{key} attribution: {actual_attribution}"
                );
            }
            "ANACOM_COVERAGE" => assert!(attribution_lower.contains("anacom"), "{key}"),
            _ => unreachable!(),
        }
    }

    for key in [
        "OPENCELLID",
        "ARCEP_COVERAGE",
        "OFCOM_CONNECTED_NATIONS",
        "RTR_BROADBAND_ATLAS",
        "ANACOM_COVERAGE",
    ] {
        let rows: Vec<(String, bool, String, bool)> = sqlx::query_as(
            "SELECT key, enabled, license_status, consent_required
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_all(&pool)
        .await
        .expect("read source seed");
        assert_eq!(rows.len(), 1, "{key} must not be duplicated");
        assert!(rows[0].1, "{key} enabled");
        assert_eq!(rows[0].2, "approved", "{key} approved");
        assert!(!rows[0].3, "{key} consent_required");
    }
    let opencellid: (String, String, String, bool, String) = sqlx::query_as(
        "SELECT category, license, auth_mode, key_free, data_freshness
         FROM source_catalog WHERE key = 'OPENCELLID'",
    )
    .fetch_one(&pool)
    .await
    .expect("read OPENCELLID seed");
    assert_eq!(opencellid.0, "CELLULAR");
    assert_eq!(opencellid.1, "CC BY-SA 4.0");
    assert_eq!(opencellid.2, "FREE_ACCOUNT");
    assert!(!opencellid.3, "OPENCELLID requires an account key");
    assert_eq!(opencellid.4, "DAILY");
    let opencellid_freshness: Option<String> = sqlx::query_scalar(
        "SELECT data_freshness FROM source_freshness WHERE source_key = 'OPENCELLID'",
    )
    .fetch_one(&pool)
    .await
    .expect("read OPENCELLID freshness");
    assert_eq!(opencellid_freshness.as_deref(), Some("DAILY"));
    let opencellid_workers: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM worker_catalog
         WHERE source_key = 'OPENCELLID' AND worker = 'opencellid'",
    )
    .fetch_one(&pool)
    .await
    .expect("read OPENCELLID worker");
    assert_eq!(
        opencellid_workers, 1,
        "0039 OPENCELLID cell-site worker seed must remain intact"
    );
    for table in COVERAGE_TABLES {
        let rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE source_key = 'OPENCELLID'"
        )))
        .fetch_one(&pool)
        .await
        .expect("count OPENCELLID coverage rows");
        assert_eq!(rows, 0, "OPENCELLID must not have rows in {table}");
    }
    let opencellid_runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_import_runs WHERE source_key = 'OPENCELLID'",
    )
    .fetch_one(&pool)
    .await
    .expect("count OPENCELLID import runs");
    assert_eq!(opencellid_runs, 0);

    let agcom: (String, String, String, bool, String, bool, String) = sqlx::query_as(
        "SELECT category, license, attribution, enabled, license_status,
                consent_required, data_freshness
         FROM source_catalog WHERE key = 'IT_AGCOM_COVERAGE'",
    )
    .fetch_one(&pool)
    .await
    .expect("read IT_AGCOM_COVERAGE seed");
    assert_eq!(agcom.0, "NETWORK_INFRA");
    assert_eq!(agcom.1, "CC BY 4.0");
    assert!(agcom.2.contains("BroadbandMap di Agcom"), "{}", agcom.2);
    assert!(!agcom.3, "IT_AGCOM_COVERAGE must be disabled");
    assert_eq!(agcom.4, "approved");
    assert!(!agcom.5);
    assert_eq!(agcom.6, "QUARTERLY");
    let agcom_meta: (String, String) = sqlx::query_as(
        "SELECT terms_url, privacy_review FROM source_catalog WHERE key = 'IT_AGCOM_COVERAGE'",
    )
    .fetch_one(&pool)
    .await
    .expect("read IT_AGCOM metadata");
    assert_eq!(agcom_meta.0, "https://www.agcom.it/termini-e-condizioni");
    assert!(!agcom_meta.1.trim().is_empty());
    let agcom_freshness: Option<String> = sqlx::query_scalar(
        "SELECT data_freshness FROM source_freshness WHERE source_key = 'IT_AGCOM_COVERAGE'",
    )
    .fetch_one(&pool)
    .await
    .expect("read IT_AGCOM freshness");
    assert_eq!(agcom_freshness.as_deref(), Some("QUARTERLY"));

    for key in [
        "EU_BROADBAND_COVERAGE",
        "EU_DESI_DIGITAL_DECADE",
        "EU_NATIONAL_COVERAGE",
    ] {
        let row: (String, bool, String, bool, String) = sqlx::query_as(
            "SELECT category, enabled, license_status, consent_required, data_freshness
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing EU source {key}: {error}"));
        assert_eq!(
            row,
            (
                "NETWORK_INFRA".to_string(),
                false,
                "pending".to_string(),
                false,
                "UNKNOWN".to_string()
            ),
            "{key} must be pending+disabled without consent"
        );
        let freshness: Option<String> =
            sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = $1")
                .bind(key)
                .fetch_optional(&pool)
                .await
                .expect("read EU freshness");
        assert_eq!(
            freshness.as_deref(),
            Some("UNKNOWN"),
            "{key} source_freshness"
        );
    }

    for key in [
        "IT_AGCOM_COVERAGE",
        "EU_BROADBAND_COVERAGE",
        "EU_DESI_DIGITAL_DECADE",
        "EU_NATIONAL_COVERAGE",
        "OPENCELLID",
    ] {
        for table in COVERAGE_TABLES {
            let rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {table} WHERE source_key = $1"
            )))
            .bind(key)
            .fetch_one(&pool)
            .await
            .expect("count non-pack coverage rows");
            assert_eq!(rows, 0, "{key} must not have rows in {table}");
        }
        let runs: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_import_runs WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count non-pack import runs");
        assert_eq!(runs, 0, "{key} must not have coverage import runs");
    }

    for key in RESTORED_APPROVED_DISABLED {
        let row: (String, bool, bool) = sqlx::query_as(
            "SELECT license_status, enabled, consent_required FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing restored source {key}: {error}"));
        assert_eq!(
            row,
            ("approved".to_string(), false, false),
            "{key} must be approved+disabled without consent"
        );
    }
    for key in RESTORED_PENDING_DISABLED {
        let row: (String, bool, bool) = sqlx::query_as(
            "SELECT license_status, enabled, consent_required FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing restored source {key}: {error}"));
        assert_eq!(
            row,
            ("pending".to_string(), false, false),
            "{key} must be pending+disabled without consent"
        );
    }
    for key in RESTORED_PENDING_CONSENT {
        let row: (String, bool, bool) = sqlx::query_as(
            "SELECT license_status, enabled, consent_required FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing restored source {key}: {error}"));
        assert_eq!(
            row,
            ("pending".to_string(), false, true),
            "{key} must be pending+disabled with consent_required=true"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_constraints_accept_valid_aggregates_and_reject_bad_values(pool: PgPool) {
    let unit_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level, geom
         ) VALUES (
             'ARCEP_COVERAGE', 'FR', 'FR-SYN-0001', 'Testbourg', 'LAU',
             ST_Multi(ST_GeomFromText(
                 'POLYGON((1.0 1.0, 1.2 1.0, 1.2 1.2, 1.0 1.2, 1.0 1.0))',
                 4326
             ))
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert valid coverage unit with aggregate geometry");
    assert!(unit_id > 0);
    let geometry_type: (String, i32, bool) = sqlx::query_as(
        "SELECT GeometryType(geom), ST_SRID(geom), ST_IsValid(geom)
         FROM network_coverage_units WHERE id = $1",
    )
    .bind(unit_id)
    .fetch_one(&pool)
    .await
    .expect("inspect stored unit geometry");
    assert_eq!(geometry_type, ("MULTIPOLYGON".to_string(), 4326, true));

    let no_geom_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level
         ) VALUES ('ARCEP_COVERAGE', 'FR', 'FR-SYN-0002', 'Testbourg Nord', 'LAU')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert valid coverage unit without geometry");
    assert!(no_geom_id > 0);

    sqlx::query(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level
         ) VALUES ('ARCEP_COVERAGE', 'FR', 'FR-SYN-0002', 'Other Level', 'NUTS')",
    )
    .execute(&pool)
    .await
    .expect("same unit_code at different level is allowed");

    assert_check_violation(
        &pool,
        "coverage unit invalid level",
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level
         ) VALUES ('ARCEP_COVERAGE', 'FR', 'FR-SYN-BAD', 'Bad', 'REGION')",
        &["network_coverage_units_level_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "coverage unit blank unit_code",
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level
         ) VALUES ('ARCEP_COVERAGE', 'FR', '   ', 'Blank code', 'LAU')",
        &["network_coverage_units_name_chk"],
    )
    .await;
    assert_check_violation(
        &pool,
        "coverage unit blank unit_name",
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level
         ) VALUES ('ARCEP_COVERAGE', 'FR', 'FR-SYN-BLANK', '   ', 'LAU')",
        &["network_coverage_units_name_chk"],
    )
    .await;
    assert_unique_violation(
        &pool,
        "coverage unit duplicate source/code/level",
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level
         ) VALUES ('ARCEP_COVERAGE', 'FR', 'FR-SYN-0001', 'Testbourg', 'LAU')",
        "network_coverage_units_uq",
    )
    .await;
    assert!(
        sqlx::query(
            "INSERT INTO network_coverage_units (
                 source_key, country_code, unit_code, unit_name, level
             ) VALUES ('ARCEP_COVERAGE', 'ZZ', 'FR-SYN-ZZ', 'Invalid country', 'LAU')"
        )
        .execute(&pool)
        .await
        .is_err(),
        "unknown country code must violate geo_countries FK"
    );

    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date,
             geography_type
         ) VALUES (
             $1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 72.5, 'percent',
             '2026-09-30', 'PREMISES'
         )",
    )
    .bind(unit_id)
    .execute(&pool)
    .await
    .expect("insert valid coverage stat");

    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date
         ) VALUES (
             $1, 'ARCEP_COVERAGE', 'FTTH', 'PREMISES_COVERED', 1500, 'premises',
             '2026-09-30'
         )",
    )
    .bind(unit_id)
    .execute(&pool)
    .await
    .expect("insert stat using default PREMISES geography_type");
    let default_geography: String = sqlx::query_scalar(
        "SELECT geography_type FROM network_coverage_stats
         WHERE unit_id = $1 AND metric = 'PREMISES_COVERED'",
    )
    .bind(unit_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(default_geography, "PREMISES");

    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date,
             geography_type
         ) VALUES (
             $1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 100, 'percent',
             '2026-09-30', 'OUTDOOR'
         )",
    )
    .bind(unit_id)
    .execute(&pool)
    .await
    .expect("100 percent boundary is accepted");

    // 0063 constrains numeric values to be non-negative; the importer parser
    // additionally enforces metric/unit consistency and percent <= 100.
    let cases = [
        (
            "coverage stat bad technology",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date
             ) VALUES (1, 'ARCEP_COVERAGE', 'SATELLITE', 'COVERAGE_PCT', 1, 'percent', '2026-09-30')",
            "network_coverage_stats_technology_check",
        ),
        (
            "coverage stat bad metric",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date
             ) VALUES (1, 'ARCEP_COVERAGE', 'FTTH', 'SPEED', 1, 'percent', '2026-09-30')",
            "network_coverage_stats_metric_check",
        ),
        (
            "coverage stat bad unit",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date
             ) VALUES (1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 1, 'ratio', '2026-09-30')",
            "network_coverage_stats_unit_check",
        ),
        (
            "coverage stat negative value",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date
             ) VALUES (1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', -1, 'percent', '2026-09-30')",
            "network_coverage_stats_value_check",
        ),
        (
            "coverage stat bad geography_type",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date, geography_type
             ) VALUES (1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 1, 'percent',
                       '2026-09-30', 'ADDRESS')",
            "network_coverage_stats_geography_type_check",
        ),
    ];
    for (label, sql, expected) in cases {
        assert_check_violation(&pool, label, sql, &[expected]).await;
    }

    assert_unique_violation(
        &pool,
        "coverage stat duplicate key with same date",
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date,
             geography_type
         ) VALUES (
             1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 90, 'percent',
             '2026-09-30', 'PREMISES'
         )",
        "network_coverage_stats_uq",
    )
    .await;

    for (kind, should_pass) in [("COVERAGE", true), ("BOGUS", false)] {
        let result = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
             VALUES ('ARCEP_COVERAGE', '{kind}', 'kind-{kind}', 'RUNNING')"
        )))
        .execute(&pool)
        .await;
        if should_pass {
            result.expect("COVERAGE import_kind must be accepted");
        } else {
            let error = result.expect_err("unknown import_kind must be rejected");
            assert_eq!(
                constraint_of(&error),
                Some("network_import_runs_import_kind_chk")
            );
        }
    }

    sqlx::query(
        "UPDATE network_coverage_units SET updated_at = '2000-01-01T00:00:00Z' WHERE id = $1",
    )
    .bind(unit_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE network_coverage_units SET unit_name = 'Testbourg Renamed' WHERE id = $1")
        .bind(unit_id)
        .execute(&pool)
        .await
        .unwrap();
    let unit_updated: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM network_coverage_units WHERE id = $1")
            .bind(unit_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        unit_updated.format("%Y").to_string() != "2000",
        "set_updated_at trigger must fire for coverage units"
    );

    let stat_id: i64 = sqlx::query_scalar(
        "SELECT id FROM network_coverage_stats
         WHERE unit_id = $1 AND metric = 'PREMISES_COVERED'",
    )
    .bind(unit_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE network_coverage_stats SET updated_at = '2000-01-01T00:00:00Z' WHERE id = $1",
    )
    .bind(stat_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE network_coverage_stats SET value = 1600 WHERE id = $1")
        .bind(stat_id)
        .execute(&pool)
        .await
        .unwrap();
    let stat_updated: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM network_coverage_stats WHERE id = $1")
            .bind(stat_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        stat_updated.format("%Y").to_string() != "2000",
        "set_updated_at trigger must fire for coverage stats"
    );

    sqlx::query("DELETE FROM network_coverage_units WHERE id = $1")
        .bind(unit_id)
        .execute(&pool)
        .await
        .expect("delete unit cascades stats");
    let remaining_stats: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_coverage_stats WHERE unit_id = $1")
            .bind(unit_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining_stats, 0, "stats must cascade on unit delete");
    let no_geom_still_there: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_coverage_units WHERE id = $1")
            .bind(no_geom_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(no_geom_still_there, 1);
}
