//! Migration 0063 Task 22 schema contract for network history, trends,
//! watchlist, and the `alert_events` NETWORK entity extension.
//!
//! Verifies exact columns/types/defaults, enum and jsonb-object checks,
//! unique keys and indexes, `updated_at` triggers, absence of PII/raw/geometry
//! columns, read-only grants plus watchlist DML/sequence exceptions, and the
//! `network-history-snapshot` worker catalog seed.
//!
//! Run with a local PostGIS database:
//! `cargo test -p api-server --test network_history_schema -- --ignored`

use sqlx::PgPool;
use uuid::Uuid;

const SNAPSHOTS: &str = "network_entity_snapshots";
const CHANGES: &str = "network_change_events";
const TRENDS: &str = "network_trend_points";
const WATCHLIST: &str = "network_watchlist";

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

const fn text(name: &'static str, nullable: bool) -> ExpectedColumn {
    column(name, "text", "text", nullable, None, None, None)
}

const fn bigint(
    name: &'static str,
    nullable: bool,
    default_contains: Option<&'static str>,
) -> ExpectedColumn {
    column(
        name,
        "bigint",
        "int8",
        nullable,
        None,
        None,
        default_contains,
    )
}

const fn timestamptz(name: &'static str) -> ExpectedColumn {
    column(
        name,
        "timestamp with time zone",
        "timestamptz",
        false,
        None,
        None,
        Some("now()"),
    )
}

const fn boolean(name: &'static str) -> ExpectedColumn {
    column(name, "boolean", "bool", false, None, None, Some("true"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn history_tables_columns_types_defaults_and_forbidden_columns_match_contract(pool: PgPool) {
    let expected_snapshots = [
        bigint("id", false, Some("nextval(")),
        text("entity_type", false),
        bigint("entity_id", false, None),
        text("source_key", false),
        column("snapshot_date", "date", "date", false, None, None, None),
        column("safe_state", "jsonb", "jsonb", false, None, None, None),
        timestamptz("fetched_at"),
        boolean("active"),
        timestamptz("created_at"),
        timestamptz("updated_at"),
    ];
    let expected_changes = [
        bigint("id", false, Some("nextval(")),
        text("entity_type", false),
        bigint("entity_id", false, None),
        text("entity_key", true),
        text("source_key", false),
        text("change_kind", false),
        column(
            "changed_fields",
            "ARRAY",
            "_text",
            false,
            None,
            None,
            Some("'{}'"),
        ),
        column("before", "jsonb", "jsonb", false, None, None, Some("'{}'")),
        column("after", "jsonb", "jsonb", false, None, None, Some("'{}'")),
        column("snapshot_date", "date", "date", false, None, None, None),
        timestamptz("created_at"),
    ];
    let expected_trends = [
        bigint("id", false, Some("nextval(")),
        text("entity_type", false),
        text("entity_key", false),
        text("metric", false),
        column("period_date", "date", "date", false, None, None, None),
        column(
            "value",
            "numeric",
            "numeric",
            false,
            Some("18"),
            Some("4"),
            None,
        ),
        text("unit", false),
        text("source_key", false),
        timestamptz("fetched_at"),
        boolean("active"),
        timestamptz("created_at"),
        timestamptz("updated_at"),
    ];
    let expected_watchlist = [
        bigint("id", false, Some("nextval(")),
        column("user_id", "uuid", "uuid", false, None, None, None),
        column("watchdog_id", "uuid", "uuid", false, None, None, None),
        text("entity_type", false),
        text("entity_key", false),
        text("change_filter", false),
        boolean("active"),
        timestamptz("created_at"),
        timestamptz("updated_at"),
    ];

    for (table, expected) in [
        (SNAPSHOTS, expected_snapshots.as_slice()),
        (CHANGES, expected_changes.as_slice()),
        (TRENDS, expected_trends.as_slice()),
        (WATCHLIST, expected_watchlist.as_slice()),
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
        .expect("inspect history columns");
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
                    'geometry', 'raster', 'notes', 'note', 'comment', 'comments',
                    'free_text', 'description', 'metadata', 'website', 'person',
                    'customer', 'operator_customer', 'ip', 'ip_address', 'uuid'
                )
                OR column_name LIKE 'raw_%'
                OR column_name LIKE 'contact_%'
                OR column_name LIKE 'address%'
                OR column_name LIKE 'postcode%'
                OR column_name LIKE 'note%'
                OR column_name LIKE 'customer%'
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
            "{table} must not expose PII/raw/geometry columns: {forbidden:?}"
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
            "{table} must not store coordinates or geometry"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn history_indexes_checks_foreign_keys_and_triggers_match_contract(pool: PgPool) {
    let expected_indexes: [(&str, &str, &str); 4] = [
        (
            SNAPSHOTS,
            "network_entity_snapshots_date_idx",
            "USING btree (entity_type, entity_id, snapshot_date DESC)",
        ),
        (
            CHANGES,
            "network_change_events_snapshot_idx",
            "USING btree (snapshot_date DESC)",
        ),
        (
            TRENDS,
            "network_trend_points_metric_idx",
            "USING btree (metric, entity_type, entity_key, period_date DESC)",
        ),
        (
            WATCHLIST,
            "network_watchlist_user_idx",
            "USING btree (user_id, active)",
        ),
    ];
    for (table, index, definition) in expected_indexes {
        let indexdef: String = sqlx::query_scalar(
            "SELECT indexdef::text FROM pg_indexes
             WHERE schemaname = 'public' AND tablename = $1 AND indexname = $2",
        )
        .bind(table)
        .bind(index)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing index {index} on {table}: {error}"));
        assert!(
            indexdef.contains(definition),
            "{table}.{index}: expected {definition:?}, got {indexdef}"
        );
    }

    let unique_defs: [(&str, &str); 4] = [
        (
            "network_entity_snapshots_uq",
            "UNIQUE (entity_type, entity_id, source_key, snapshot_date)",
        ),
        (
            "network_change_events_uq",
            "UNIQUE (entity_type, entity_id, source_key, snapshot_date, change_kind)",
        ),
        (
            "network_trend_points_uq",
            "UNIQUE (entity_type, entity_key, metric, period_date, source_key)",
        ),
        (
            "network_watchlist_uq",
            "UNIQUE (user_id, watchdog_id, entity_type, entity_key, change_filter)",
        ),
    ];
    for (constraint, expected) in unique_defs {
        let definition: String = sqlx::query_scalar(
            "SELECT pg_get_constraintdef(oid)::text FROM pg_constraint WHERE conname = $1",
        )
        .bind(constraint)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing unique constraint {constraint}: {error}"));
        assert!(
            definition.contains(expected),
            "{constraint}: expected {expected:?}, got {definition}"
        );
    }

    let expected_checks: [(&str, &[&str]); 4] = [
        (
            SNAPSHOTS,
            &[
                "network_entity_snapshots_entity_type_check",
                "network_entity_snapshots_safe_state_check",
            ],
        ),
        (
            CHANGES,
            &[
                "network_change_events_after_check",
                "network_change_events_before_check",
                "network_change_events_change_kind_check",
                "network_change_events_entity_type_check",
            ],
        ),
        (
            TRENDS,
            &[
                "network_trend_points_entity_type_check",
                "network_trend_points_metric_check",
            ],
        ),
        (
            WATCHLIST,
            &[
                "network_watchlist_change_filter_check",
                "network_watchlist_entity_type_check",
            ],
        ),
    ];
    for (table, expected) in expected_checks {
        let checks: Vec<String> = sqlx::query_scalar(
            "SELECT conname::text FROM pg_constraint
             WHERE conrelid = $1::regclass AND contype = 'c'
             ORDER BY conname",
        )
        .bind(format!("public.{table}"))
        .fetch_all(&pool)
        .await
        .expect("read check constraints");
        assert_eq!(checks, expected, "{table} check constraints");
    }

    let foreign_keys: Vec<(String, String)> = sqlx::query_as(
        "SELECT conname::text, pg_get_constraintdef(oid)::text
         FROM pg_constraint
         WHERE conname IN (
             'network_entity_snapshots_source_key_fkey',
             'network_change_events_source_key_fkey',
             'network_trend_points_source_key_fkey',
             'network_watchlist_user_id_fkey',
             'network_watchlist_watchdog_id_fkey'
         )
         ORDER BY conname",
    )
    .fetch_all(&pool)
    .await
    .expect("read foreign keys");
    assert_eq!(foreign_keys.len(), 5);
    for (name, definition) in &foreign_keys {
        match name.as_str() {
            "network_watchlist_user_id_fkey" => assert!(
                definition.contains("REFERENCES users(id) ON DELETE CASCADE"),
                "{name}: {definition}"
            ),
            "network_watchlist_watchdog_id_fkey" => assert!(
                definition.contains("REFERENCES watchdogs(id) ON DELETE CASCADE"),
                "{name}: {definition}"
            ),
            _ => {
                assert!(
                    definition.contains("REFERENCES source_catalog(key)"),
                    "{name}: {definition}"
                );
                assert!(
                    !definition.contains("ON DELETE"),
                    "{name} must not cascade source history: {definition}"
                );
            }
        }
    }

    for (table, trigger) in [
        (SNAPSHOTS, "network_entity_snapshots_set_updated_at"),
        (TRENDS, "network_trend_points_set_updated_at"),
        (WATCHLIST, "network_watchlist_set_updated_at"),
    ] {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*)
             FROM pg_trigger t
             JOIN pg_class c ON c.oid = t.tgrelid
             JOIN pg_proc p ON p.oid = t.tgfoid
             WHERE c.relname = $1 AND t.tgname = $2
               AND NOT t.tgisinternal AND p.proname = 'set_updated_at'
               AND (t.tgtype & 2) <> 0
               AND (t.tgtype & 16) <> 0",
        )
        .bind(table)
        .bind(trigger)
        .fetch_one(&pool)
        .await
        .expect("inspect set_updated_at trigger");
        assert_eq!(count, 1, "missing BEFORE UPDATE trigger on {table}");
    }
    let change_triggers: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_trigger t
         JOIN pg_class c ON c.oid = t.tgrelid
         WHERE c.relname = $1 AND NOT t.tgisinternal",
    )
    .bind(CHANGES)
    .fetch_one(&pool)
    .await
    .expect("count change triggers");
    assert_eq!(
        change_triggers, 0,
        "network_change_events is append-only without an updated_at trigger"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::too_many_lines)]
async fn history_enums_jsonb_object_checks_uniques_and_triggers_are_enforced(pool: PgPool) {
    let entity_types = [
        "ROUTE",
        "LANDING",
        "FACILITY",
        "IXP",
        "MEMBER",
        "CITY",
        "OPERATOR",
        "COVERAGE_UNIT",
        "ASN",
    ];

    for (index, entity_type) in entity_types.iter().enumerate() {
        sqlx::query(
            "INSERT INTO network_entity_snapshots (
                 entity_type, entity_id, source_key, snapshot_date, safe_state
             ) VALUES ($1, $2, 'OSM', '2026-12-01', '{\"name\":\"Synthetic\"}'::jsonb)",
        )
        .bind(entity_type)
        .bind(100_i64 + index as i64)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("snapshot entity_type {entity_type}: {error}"));
    }
    let defaults: (bool, bool, String) = sqlx::query_as(
        "SELECT active, fetched_at IS NOT NULL,
                COALESCE(safe_state::text, '')
         FROM network_entity_snapshots
         WHERE entity_type = 'ROUTE' AND entity_id = 100 AND snapshot_date = '2026-12-01'",
    )
    .fetch_one(&pool)
    .await
    .expect("read snapshot defaults");
    assert!(defaults.0);
    assert!(defaults.1);
    assert!(defaults.2.contains("Synthetic"));

    assert_check_violation(
        &pool,
        "snapshot invalid entity_type",
        "INSERT INTO network_entity_snapshots (entity_type, entity_id, source_key, snapshot_date, safe_state)
         VALUES ('BOGUS', 999, 'OSM', '2026-12-01', '{}'::jsonb)",
        &["network_entity_snapshots_entity_type_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "snapshot safe_state array",
        "INSERT INTO network_entity_snapshots (entity_type, entity_id, source_key, snapshot_date, safe_state)
         VALUES ('ROUTE', 998, 'OSM', '2026-12-01', '[]'::jsonb)",
        &["network_entity_snapshots_safe_state_check"],
    )
    .await;
    assert_unique_violation(
        &pool,
        "snapshot duplicate",
        "INSERT INTO network_entity_snapshots (entity_type, entity_id, source_key, snapshot_date, safe_state)
         VALUES ('ROUTE', 100, 'OSM', '2026-12-01', '{}'::jsonb)",
        "network_entity_snapshots_uq",
    )
    .await;
    assert_check_violation(
        &pool,
        "snapshot unknown source",
        "INSERT INTO network_entity_snapshots (entity_type, entity_id, source_key, snapshot_date, safe_state)
         VALUES ('ROUTE', 997, 'NO_SUCH_SOURCE', '2026-12-01', '{}'::jsonb)",
        &["network_entity_snapshots_source_key_fkey"],
    )
    .await;

    let change_kinds = ["CREATED", "UPDATED", "DEACTIVATED", "REACTIVATED"];
    for (index, entity_type) in entity_types.iter().enumerate() {
        let kind = change_kinds[index % change_kinds.len()];
        sqlx::query(
            "INSERT INTO network_change_events (
                 entity_type, entity_id, entity_key, source_key, change_kind,
                 changed_fields, before, after, snapshot_date
             ) VALUES ($1, $2, $3, 'OSM', $4, ARRAY['name'], '{}'::jsonb, '{\"name\":\"x\"}'::jsonb, '2026-12-01')",
        )
        .bind(entity_type)
        .bind(200_i64 + index as i64)
        .bind(format!("entity:{}", 200 + index))
        .bind(kind)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("change event {entity_type}/{kind}: {error}"));
    }
    let change_defaults: (Vec<String>, String, String) = sqlx::query_as(
        "SELECT changed_fields, before::text, after::text FROM network_change_events
         WHERE entity_type = 'ROUTE' AND entity_id = 200 AND snapshot_date = '2026-12-01'",
    )
    .fetch_one(&pool)
    .await
    .expect("read change defaults");
    assert_eq!(change_defaults.0, vec!["name".to_string()]);
    assert_eq!(change_defaults.1, "{}");
    assert_eq!(change_defaults.2, "{\"name\": \"x\"}");

    assert_check_violation(
        &pool,
        "change invalid entity_type",
        "INSERT INTO network_change_events (entity_type, entity_id, source_key, change_kind, snapshot_date)
         VALUES ('BOGUS', 999, 'OSM', 'CREATED', '2026-12-01')",
        &["network_change_events_entity_type_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "change invalid kind",
        "INSERT INTO network_change_events (entity_type, entity_id, source_key, change_kind, snapshot_date)
         VALUES ('ROUTE', 999, 'OSM', 'DELETED', '2026-12-01')",
        &["network_change_events_change_kind_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "change before array",
        "INSERT INTO network_change_events (entity_type, entity_id, source_key, change_kind, before, snapshot_date)
         VALUES ('ROUTE', 999, 'OSM', 'UPDATED', '[]'::jsonb, '2026-12-01')",
        &["network_change_events_before_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "change after array",
        "INSERT INTO network_change_events (entity_type, entity_id, source_key, change_kind, after, snapshot_date)
         VALUES ('ROUTE', 999, 'OSM', 'UPDATED', '[]'::jsonb, '2026-12-01')",
        &["network_change_events_after_check"],
    )
    .await;
    assert_unique_violation(
        &pool,
        "change duplicate",
        "INSERT INTO network_change_events (entity_type, entity_id, source_key, change_kind, snapshot_date)
         VALUES ('ROUTE', 200, 'OSM', 'CREATED', '2026-12-01')",
        "network_change_events_uq",
    )
    .await;
    assert_check_violation(
        &pool,
        "change unknown source",
        "INSERT INTO network_change_events (entity_type, entity_id, source_key, change_kind, snapshot_date)
         VALUES ('ROUTE', 998, 'NO_SUCH_SOURCE', 'CREATED', '2026-12-01')",
        &["network_change_events_source_key_fkey"],
    )
    .await;

    let trend_entity_types = ["COUNTRY", "CITY", "IXP", "ROUTE", "SOURCE", "COVERAGE"];
    for (index, entity_type) in trend_entity_types.iter().enumerate() {
        sqlx::query(
            "INSERT INTO network_trend_points (
                 entity_type, entity_key, metric, period_date, value, unit, source_key
             ) VALUES ($1, $2, 'routes_active', '2026-12-01', 1.2500, 'count', 'OSM')",
        )
        .bind(entity_type)
        .bind(format!("entity:{index}"))
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("trend entity_type {entity_type}: {error}"));
    }
    let metrics = [
        "declared_ixp_speed_mbps",
        "operational_ixp_speed_mbps",
        "declared_ixp_port_count",
        "routes_active",
        "landings_active",
        "landings_external",
        "coverage_gigabit_pct",
        "coverage_5g_pct",
        "coverage_ftth_pct",
        "country_bandwidth_mbps",
        "country_bandwidth_bps_per_user",
        "measured_median_download_mbps",
        "measured_median_latency_ms",
    ];
    for (index, metric) in metrics.iter().enumerate() {
        sqlx::query(
            "INSERT INTO network_trend_points (
                 entity_type, entity_key, metric, period_date, value, unit, source_key
             ) VALUES ('COUNTRY', $1, $2, '2026-12-01', 1.2500, 'unit', 'OSM')",
        )
        .bind(format!("metric:{index}"))
        .bind(metric)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("trend metric {metric}: {error}"));
    }
    let trend_defaults: (bool, String) = sqlx::query_as(
        "SELECT active, value::text FROM network_trend_points
         WHERE entity_type = 'COUNTRY' AND entity_key = 'entity:0'",
    )
    .fetch_one(&pool)
    .await
    .expect("read trend defaults");
    assert!(trend_defaults.0);
    assert_eq!(trend_defaults.1, "1.2500");

    assert_check_violation(
        &pool,
        "trend invalid entity_type",
        "INSERT INTO network_trend_points (entity_type, entity_key, metric, period_date, value, unit, source_key)
         VALUES ('BOGUS', 'k', 'routes_active', '2026-12-01', 1, 'count', 'OSM')",
        &["network_trend_points_entity_type_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "trend invalid metric",
        "INSERT INTO network_trend_points (entity_type, entity_key, metric, period_date, value, unit, source_key)
         VALUES ('COUNTRY', 'k', 'bogus_metric', '2026-12-01', 1, 'count', 'OSM')",
        &["network_trend_points_metric_check"],
    )
    .await;
    assert_unique_violation(
        &pool,
        "trend duplicate",
        "INSERT INTO network_trend_points (entity_type, entity_key, metric, period_date, value, unit, source_key)
         VALUES ('COUNTRY', 'entity:0', 'routes_active', '2026-12-01', 2, 'count', 'OSM')",
        "network_trend_points_uq",
    )
    .await;
    assert_check_violation(
        &pool,
        "trend unknown source",
        "INSERT INTO network_trend_points (entity_type, entity_key, metric, period_date, value, unit, source_key)
         VALUES ('COUNTRY', 'k2', 'routes_active', '2026-12-01', 1, 'count', 'NO_SUCH_SOURCE')",
        &["network_trend_points_source_key_fkey"],
    )
    .await;

    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('history-schema-user', 'hash', 'user')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert user");
    let watchdog_id: Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code
         ) VALUES (
             $1, 'History schema', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/1/token', '1465'
         )
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("insert watchdog");

    let watchlist_types = ["CITY", "COUNTRY", "IXP", "ROUTE", "SOURCE", "ASN"];
    let filters = [
        "ANY",
        "ROUTE_CHANGED",
        "CAPACITY_CHANGED",
        "COVERAGE_CHANGED",
        "OUTAGE",
        "FRESHNESS_STALE",
    ];
    for (index, entity_type) in watchlist_types.iter().enumerate() {
        sqlx::query(
            "INSERT INTO network_watchlist (
                 user_id, watchdog_id, entity_type, entity_key, change_filter
             ) VALUES ($1, $2, $3, $4, 'ANY')",
        )
        .bind(user_id)
        .bind(watchdog_id)
        .bind(entity_type)
        .bind(format!("key:{index}"))
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("watchlist entity_type {entity_type}: {error}"));
    }
    for (index, filter) in filters.iter().enumerate() {
        sqlx::query(
            "INSERT INTO network_watchlist (
                 user_id, watchdog_id, entity_type, entity_key, change_filter
             ) VALUES ($1, $2, 'ROUTE', $3, $4)",
        )
        .bind(user_id)
        .bind(watchdog_id)
        .bind(format!("filter:{index}"))
        .bind(filter)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("watchlist filter {filter}: {error}"));
    }
    assert_check_violation(
        &pool,
        "watchlist invalid entity_type",
        &format!(
            "INSERT INTO network_watchlist (user_id, watchdog_id, entity_type, entity_key, change_filter)
             VALUES ('{user_id}', '{watchdog_id}', 'BOGUS', 'k', 'ANY')"
        ),
        &["network_watchlist_entity_type_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "watchlist invalid filter",
        &format!(
            "INSERT INTO network_watchlist (user_id, watchdog_id, entity_type, entity_key, change_filter)
             VALUES ('{user_id}', '{watchdog_id}', 'ROUTE', 'k2', 'BOGUS')"
        ),
        &["network_watchlist_change_filter_check"],
    )
    .await;
    assert_unique_violation(
        &pool,
        "watchlist duplicate",
        &format!(
            "INSERT INTO network_watchlist (user_id, watchdog_id, entity_type, entity_key, change_filter)
             VALUES ('{user_id}', '{watchdog_id}', 'CITY', 'key:0', 'ANY')"
        ),
        "network_watchlist_uq",
    )
    .await;
    assert_check_violation(
        &pool,
        "watchlist unknown user",
        &format!(
            "INSERT INTO network_watchlist (user_id, watchdog_id, entity_type, entity_key, change_filter)
             VALUES ('{watchdog_id}', '{watchdog_id}', 'ROUTE', 'fk:user', 'ANY')"
        ),
        &["network_watchlist_user_id_fkey"],
    )
    .await;
    assert_check_violation(
        &pool,
        "watchlist unknown watchdog",
        &format!(
            "INSERT INTO network_watchlist (user_id, watchdog_id, entity_type, entity_key, change_filter)
             VALUES ('{user_id}', '{user_id}', 'ROUTE', 'fk:watchdog', 'ANY')"
        ),
        &["network_watchlist_watchdog_id_fkey"],
    )
    .await;

    // set_updated_at triggers fire on the three updatable history tables.
    sqlx::query(
        "UPDATE network_entity_snapshots SET updated_at = '2000-01-01T00:00:00Z'
         WHERE entity_type = 'ROUTE' AND entity_id = 100",
    )
    .execute(&pool)
    .await
    .expect("age snapshot");
    sqlx::query(
        "UPDATE network_entity_snapshots SET safe_state = '{\"name\":\"Changed\"}'::jsonb
         WHERE entity_type = 'ROUTE' AND entity_id = 100",
    )
    .execute(&pool)
    .await
    .expect("update snapshot");
    let snapshot_year: String = sqlx::query_scalar(
        "SELECT to_char(updated_at, 'YYYY') FROM network_entity_snapshots
         WHERE entity_type = 'ROUTE' AND entity_id = 100",
    )
    .fetch_one(&pool)
    .await
    .expect("read snapshot updated_at");
    assert_ne!(snapshot_year, "2000");

    sqlx::query(
        "UPDATE network_trend_points SET updated_at = '2000-01-01T00:00:00Z'
         WHERE entity_type = 'COUNTRY' AND entity_key = 'entity:0'",
    )
    .execute(&pool)
    .await
    .expect("age trend");
    sqlx::query(
        "UPDATE network_trend_points SET value = 2.5
         WHERE entity_type = 'COUNTRY' AND entity_key = 'entity:0'",
    )
    .execute(&pool)
    .await
    .expect("update trend");
    let trend_year: String = sqlx::query_scalar(
        "SELECT to_char(updated_at, 'YYYY') FROM network_trend_points
         WHERE entity_type = 'COUNTRY' AND entity_key = 'entity:0'",
    )
    .fetch_one(&pool)
    .await
    .expect("read trend updated_at");
    assert_ne!(trend_year, "2000");

    sqlx::query(
        "UPDATE network_watchlist SET updated_at = '2000-01-01T00:00:00Z'
         WHERE user_id = $1 AND entity_key = 'key:0'",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .expect("age watchlist");
    sqlx::query(
        "UPDATE network_watchlist SET active = false
         WHERE user_id = $1 AND entity_key = 'key:0'",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .expect("update watchlist");
    let watchlist_year: String = sqlx::query_scalar(
        "SELECT to_char(updated_at, 'YYYY') FROM network_watchlist
         WHERE user_id = $1 AND entity_key = 'key:0'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("read watchlist updated_at");
    assert_ne!(watchlist_year, "2000");

    // Deleting the watchdog cascades watchlist rows.
    sqlx::query("DELETE FROM watchdogs WHERE id = $1")
        .bind(watchdog_id)
        .execute(&pool)
        .await
        .expect("delete watchdog");
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_watchlist WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("count remaining watchlist");
    assert_eq!(remaining, 0, "watchlist must cascade on watchdog delete");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn alert_events_entity_check_accepts_network_and_preserves_prior_values(pool: PgPool) {
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('history-alert-user', 'hash', 'user')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert user");
    let watchdog_id: Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code
         ) VALUES (
             $1, 'History alerts', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/2/token', '1465'
         )
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("insert watchdog");

    let definition: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)::text FROM pg_constraint
         WHERE conname = 'alert_events_entity_chk'",
    )
    .fetch_one(&pool)
    .await
    .expect("read alert_events_entity_chk");
    for entity_type in [
        "STATION",
        "CHANNEL",
        "REPEATER",
        "TEST",
        "BTS_SITE",
        "SATELLITE",
        "NETWORK",
    ] {
        assert!(
            definition.contains(entity_type),
            "alert_events_entity_chk must preserve and allow {entity_type}: {definition}"
        );
        sqlx::query(
            "INSERT INTO alert_events (
                 watchdog_id, user_id, event_type, entity_type, entity_id,
                 title, body, dedupe_key
             ) VALUES ($1, $2, 'NETWORK_CHANGE', $3, 'route:1', 'Tytuł', 'Treść', md5($3))",
        )
        .bind(watchdog_id)
        .bind(user_id)
        .bind(entity_type)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("alert_events entity_type {entity_type}: {error}"));
    }

    assert_check_violation(
        &pool,
        "alert entity_type bogus",
        &format!(
            "INSERT INTO alert_events (
                 watchdog_id, user_id, event_type, entity_type, entity_id,
                 title, body, dedupe_key
             ) VALUES ('{watchdog_id}', '{user_id}', 'NETWORK_CHANGE', 'BOGUS',
                       'route:1', 'Tytuł', 'Treść', md5('bogus'))"
        ),
        &["alert_events_entity_chk"],
    )
    .await;

    assert_unique_violation(
        &pool,
        "alert dedupe duplicate",
        &format!(
            "INSERT INTO alert_events (
                 watchdog_id, user_id, event_type, entity_type, entity_id,
                 title, body, dedupe_key
             ) VALUES ('{watchdog_id}', '{user_id}', 'NETWORK_CHANGE', 'NETWORK',
                       'route:1', 'Tytuł', 'Treść', md5('NETWORK'))"
        ),
        "alert_events_dedupe_uq",
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn history_grants_and_sequences_restrict_api_and_backup(pool: PgPool) {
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
    for table in [SNAPSHOTS, CHANGES, TRENDS, WATCHLIST] {
        let qualified = format!("public.{table}");
        let writable = table == WATCHLIST;
        for privilege in all_privileges {
            let api_expected = match privilege {
                "SELECT" => true,
                "INSERT" | "UPDATE" | "DELETE" => writable,
                _ => false,
            };
            let api: bool =
                sqlx::query_scalar("SELECT has_table_privilege('rf_api', $1::text, $2::text)")
                    .bind(&qualified)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect rf_api table privilege");
            assert_eq!(
                api, api_expected,
                "rf_api {privilege} on {qualified} must be {api_expected}"
            );

            let backup: bool =
                sqlx::query_scalar("SELECT has_table_privilege('rf_backup', $1::text, $2::text)")
                    .bind(&qualified)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect rf_backup table privilege");
            assert_eq!(
                backup,
                privilege == "SELECT",
                "rf_backup {privilege} on {qualified}"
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

    let sequences = [
        "network_entity_snapshots_id_seq",
        "network_change_events_id_seq",
        "network_trend_points_id_seq",
        "network_watchlist_id_seq",
    ];
    for sequence in sequences {
        let qualified = format!("public.{sequence}");
        let api_usage_exception = sequence == "network_watchlist_id_seq";
        for privilege in ["USAGE", "SELECT", "UPDATE"] {
            let api: bool =
                sqlx::query_scalar("SELECT has_sequence_privilege('rf_api', $1::text, $2::text)")
                    .bind(&qualified)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect rf_api sequence privilege");
            if api_usage_exception && privilege == "USAGE" {
                assert!(api, "rf_api must have USAGE on {qualified}");
            } else {
                assert!(!api, "rf_api must not have {privilege} on {qualified}");
            }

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
            "PUBLIC must not have privileges on sequence {qualified}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn network_history_worker_seed_matches_contract(pool: PgPool) {
    let row: (
        String,
        Option<String>,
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
    ) = sqlx::query_as(
        "SELECT worker, source_key, category, data_category, worker_kind,
                fetch_mode, deployment_kind, health_mode, endpoint, schedule,
                priority, enabled, needs_network, needs_secrets,
                secret_env_prefix, retention_days
         FROM worker_catalog
         WHERE worker = 'network-history-snapshot'",
    )
    .fetch_one(&pool)
    .await
    .expect("network-history-snapshot worker seed must exist");
    assert_eq!(row.0, "network-history-snapshot");
    assert_eq!(row.1, None, "worker must not own a source_catalog key");
    assert_eq!(row.2, "NETWORK_INFRA");
    assert_eq!(row.3, "ANALYTICS");
    assert_eq!(row.4, "FETCH_SYNC");
    assert_eq!(row.5, "DATABASE");
    assert_eq!(row.6, "service");
    assert_eq!(row.7, "interval");
    assert_eq!(row.8, None, "DB-only worker has no HTTP endpoint");
    assert_eq!(row.9, "86400s");
    assert_eq!(row.10, 73);
    assert!(row.11, "worker seed is enabled");
    assert!(!row.12, "needs_network must be false for DB-only worker");
    assert!(!row.13, "needs_secrets must be false");
    assert_eq!(row.14, None);
    assert_eq!(row.15, Some(3650));
}
