//! Migration 0063 Task 24 schema contract tests: curated-network rules,
//! active-rule uniqueness, updated_at trigger, grants, favorites enum
//! extension, and append-only admin audit log.
//!
//! Run with a local PostGIS database:
//! `cargo test -p api-server --test network_curation_schema -- --ignored`

use sqlx::PgPool;
use uuid::Uuid;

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

async fn seed_user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('curation-schema-admin', 'not-a-real-hash', 'admin')
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("insert admin user")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_curation_rules_columns_constraints_and_triggers_match_contract(pool: PgPool) {
    let columns: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT column_name::text, data_type::text, is_nullable::text, column_default::text
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'network_curation_rules'
         ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .expect("read network_curation_rules columns");

    let names: Vec<&str> = columns
        .iter()
        .map(|(name, _, _, _)| name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "id",
            "action",
            "entity_type",
            "entity_id",
            "target_id",
            "conflict_key",
            "reason",
            "actor_user_id",
            "active",
            "created_at",
            "updated_at",
        ]
    );
    assert_eq!(columns[0].2, "NO", "id is primary key NOT NULL");
    assert_eq!(columns[1].2, "NO", "action NOT NULL");
    assert_eq!(columns[2].2, "NO", "entity_type NOT NULL");
    assert_eq!(columns[3].2, "YES", "entity_id nullable by action");
    assert_eq!(columns[4].2, "YES", "target_id nullable by action");
    assert_eq!(columns[5].2, "YES", "conflict_key nullable by action");
    assert_eq!(columns[6].2, "NO", "reason NOT NULL");
    assert_eq!(columns[7].2, "YES", "actor_user_id nullable");
    assert_eq!(columns[8].2, "NO", "active NOT NULL");
    assert_eq!(columns[8].3.as_deref(), Some("true"), "active default true");

    let user_id = seed_user(&pool).await;

    // Every allowed action/entity_type pair with a valid target shape inserts.
    for action in ["SUPPRESS", "APPROXIMATE"] {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO network_curation_rules (
                 action, entity_type, entity_id, reason, actor_user_id
             ) VALUES ($1, 'ROUTE', 10, 'Valid rule', $2)
             RETURNING id",
        )
        .bind(action)
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("insert {action}: {error}"));
        assert!(id > 0);
    }
    for (action, entity_id, target_id) in [("MERGE", 11_i64, 12_i64)] {
        sqlx::query(
            "INSERT INTO network_curation_rules (
                 action, entity_type, entity_id, target_id, reason
             ) VALUES ($1, 'FACILITY', $2, $3, 'Merge duplicate')",
        )
        .bind(action)
        .bind(entity_id)
        .bind(target_id)
        .execute(&pool)
        .await
        .expect("insert valid merge");
    }
    sqlx::query(
        "INSERT INTO network_curation_rules (
             action, entity_type, conflict_key, reason
         ) VALUES ('DISMISS_CONFLICT', 'CONFLICT', 'abc123', 'Not a duplicate')",
    )
    .execute(&pool)
    .await
    .expect("insert valid dismiss");
    for (index, entity_type) in [
        "CITY", "FACILITY", "IXP", "OPERATOR", "ROUTE", "LANDING", "ASN", "CONFLICT",
    ]
    .iter()
    .enumerate()
    {
        sqlx::query(
            "INSERT INTO network_curation_rules (action, entity_type, entity_id, reason)
             VALUES ('SUPPRESS', $1, $2, 'Valid entity type')",
        )
        .bind(entity_type)
        .bind(200_i64 + index as i64)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("entity type {entity_type}: {error}"));
    }

    assert_check_violation(
        &pool,
        "invalid action",
        "INSERT INTO network_curation_rules (action, entity_type, entity_id, reason) \
         VALUES ('DELETE', 'ROUTE', 20, 'Bad action')",
        &["network_curation_rules_action_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "invalid entity type",
        "INSERT INTO network_curation_rules (action, entity_type, entity_id, reason) \
         VALUES ('SUPPRESS', 'BOGUS', 20, 'Bad type')",
        &["network_curation_rules_entity_type_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "empty reason",
        "INSERT INTO network_curation_rules (action, entity_type, entity_id, reason) \
         VALUES ('SUPPRESS', 'ROUTE', 21, '')",
        &["network_curation_rules_reason_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "long reason",
        &format!(
            "INSERT INTO network_curation_rules (action, entity_type, entity_id, reason) \
             VALUES ('SUPPRESS', 'ROUTE', 22, '{}')",
            "x".repeat(501)
        ),
        &["network_curation_rules_reason_check"],
    )
    .await;
    for (label, sql) in [
        (
            "SUPPRESS missing entity_id",
            "INSERT INTO network_curation_rules (action, entity_type, reason) \
             VALUES ('SUPPRESS', 'ROUTE', 'Bad')",
        ),
        (
            "SUPPRESS with target_id",
            "INSERT INTO network_curation_rules (action, entity_type, entity_id, target_id, reason) \
             VALUES ('SUPPRESS', 'ROUTE', 30, 31, 'Bad target')",
        ),
        (
            "APPROXIMATE with conflict_key",
            "INSERT INTO network_curation_rules (action, entity_type, entity_id, conflict_key, reason) \
             VALUES ('APPROXIMATE', 'ROUTE', 32, 'k', 'Bad conflict')",
        ),
        (
            "MERGE missing target",
            "INSERT INTO network_curation_rules (action, entity_type, entity_id, reason) \
             VALUES ('MERGE', 'ROUTE', 33, 'Missing target')",
        ),
        (
            "MERGE missing entity",
            "INSERT INTO network_curation_rules (action, entity_type, target_id, reason) \
             VALUES ('MERGE', 'ROUTE', 34, 'Missing entity')",
        ),
        (
            "MERGE self",
            "INSERT INTO network_curation_rules (action, entity_type, entity_id, target_id, reason) \
             VALUES ('MERGE', 'ROUTE', 35, 35, 'Self')",
        ),
        (
            "MERGE with conflict_key",
            "INSERT INTO network_curation_rules (action, entity_type, entity_id, target_id, conflict_key, reason) \
             VALUES ('MERGE', 'ROUTE', 36, 37, 'k', 'Bad conflict')",
        ),
        (
            "DISMISS missing conflict_key",
            "INSERT INTO network_curation_rules (action, entity_type, reason) \
             VALUES ('DISMISS_CONFLICT', 'CONFLICT', 'No key')",
        ),
        (
            "DISMISS with entity_id",
            "INSERT INTO network_curation_rules (action, entity_type, entity_id, conflict_key, reason) \
             VALUES ('DISMISS_CONFLICT', 'CONFLICT', 38, 'k', 'Bad entity')",
        ),
        (
            "DISMISS with target_id",
            "INSERT INTO network_curation_rules (action, entity_type, target_id, conflict_key, reason) \
             VALUES ('DISMISS_CONFLICT', 'CONFLICT', 39, 'k2', 'Bad target')",
        ),
    ] {
        assert_check_violation(&pool, label, sql, &["network_curation_target_chk"]).await;
    }

    // Active partial unique index is NULLS NOT DISTINCT and only covers active rows.
    let indexdef: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes
         WHERE schemaname = 'public' AND tablename = 'network_curation_rules'
           AND indexname = 'network_curation_active_uq'",
    )
    .fetch_one(&pool)
    .await
    .expect("network_curation_active_uq exists");
    let lower = indexdef.to_ascii_lowercase();
    assert!(lower.contains("unique"), "{indexdef}");
    assert!(lower.contains("nulls not distinct"), "{indexdef}");
    assert!(lower.contains("where active"), "{indexdef}");

    let entity_index: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes
         WHERE schemaname = 'public' AND tablename = 'network_curation_rules'
           AND indexname = 'network_curation_entity_idx'",
    )
    .fetch_one(&pool)
    .await
    .expect("network_curation_entity_idx exists");
    let entity_lower = entity_index.to_ascii_lowercase();
    assert!(
        entity_lower.contains("entity_type, entity_id"),
        "{entity_index}"
    );
    assert!(entity_lower.contains("where active"), "{entity_index}");

    // Duplicate active SUPPRESS fails (NULL target/conflict treated as equal).
    let duplicate = sqlx::query(
        "INSERT INTO network_curation_rules (action, entity_type, entity_id, reason)
         VALUES ('SUPPRESS', 'ROUTE', 10, 'Duplicate')",
    )
    .execute(&pool)
    .await
    .expect_err("duplicate active rule must fail");
    assert_eq!(
        constraint_of(&duplicate),
        Some("network_curation_active_uq")
    );

    // Duplicate active DISMISS_CONFLICT fails too.
    let duplicate_dismiss = sqlx::query(
        "INSERT INTO network_curation_rules (action, entity_type, conflict_key, reason)
         VALUES ('DISMISS_CONFLICT', 'CONFLICT', 'abc123', 'Duplicate dismiss')",
    )
    .execute(&pool)
    .await
    .expect_err("duplicate active dismiss must fail");
    assert_eq!(
        constraint_of(&duplicate_dismiss),
        Some("network_curation_active_uq")
    );

    // Deactivating permits a new active duplicate, and updated_at trigger fires.
    let old_updated_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT updated_at FROM network_curation_rules
         WHERE action = 'SUPPRESS' AND entity_type = 'ROUTE' AND entity_id = 10
         ORDER BY id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read updated_at");
    sqlx::query("SELECT pg_sleep(0.01)")
        .execute(&pool)
        .await
        .expect("sleep before trigger update");
    sqlx::query(
        "UPDATE network_curation_rules SET active = false
         WHERE action = 'SUPPRESS' AND entity_type = 'ROUTE' AND entity_id = 10",
    )
    .execute(&pool)
    .await
    .expect("deactivate rule");
    let new_updated_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT updated_at FROM network_curation_rules
         WHERE action = 'SUPPRESS' AND entity_type = 'ROUTE' AND entity_id = 10
         ORDER BY id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read updated updated_at");
    assert!(new_updated_at > old_updated_at);

    sqlx::query(
        "INSERT INTO network_curation_rules (action, entity_type, entity_id, reason)
         VALUES ('SUPPRESS', 'ROUTE', 10, 'New active duplicate')",
    )
    .execute(&pool)
    .await
    .expect("new active duplicate after deactivation");

    let trigger_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_trigger
         WHERE tgname = 'network_curation_rules_set_updated_at'
           AND tgrelid = 'public.network_curation_rules'::regclass
           AND NOT tgisinternal",
    )
    .fetch_one(&pool)
    .await
    .expect("read trigger");
    assert_eq!(trigger_count, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_curation_grants_and_audit_append_only_match_contract(pool: PgPool) {
    let table = "public.network_curation_rules";
    let sequence = "public.network_curation_rules_id_seq";
    let denied_roles = [
        "rf_ingestor",
        "rf_live",
        "rf_watchdog",
        "rf_maint",
        "rf_bts_matcher",
    ];

    for privilege in [
        "SELECT",
        "INSERT",
        "UPDATE",
        "DELETE",
        "TRUNCATE",
        "REFERENCES",
        "TRIGGER",
    ] {
        let api_expected = matches!(privilege, "SELECT" | "INSERT" | "UPDATE" | "DELETE");
        let api: bool =
            sqlx::query_scalar("SELECT has_table_privilege('rf_api', $1::text, $2::text)")
                .bind(table)
                .bind(privilege)
                .fetch_one(&pool)
                .await
                .expect("inspect rf_api table privilege");
        assert_eq!(api, api_expected, "rf_api {privilege} on {table}");

        let backup: bool =
            sqlx::query_scalar("SELECT has_table_privilege('rf_backup', $1::text, $2::text)")
                .bind(table)
                .bind(privilege)
                .fetch_one(&pool)
                .await
                .expect("inspect rf_backup table privilege");
        assert_eq!(
            backup,
            privilege == "SELECT",
            "rf_backup {privilege} on {table}"
        );

        for role in denied_roles {
            let granted: bool =
                sqlx::query_scalar("SELECT has_table_privilege($1::name, $2::text, $3::text)")
                    .bind(role)
                    .bind(table)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect denied role table privilege");
            assert!(!granted, "{role} must not have {privilege} on {table}");
        }
    }
    let public_priv: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM pg_class c,
                  aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
             WHERE c.oid = to_regclass($1) AND acl.grantee = 0
         )",
    )
    .bind(table)
    .fetch_one(&pool)
    .await
    .expect("inspect PUBLIC table ACL");
    assert!(!public_priv, "PUBLIC must have no privileges on {table}");

    for (role, expected) in [
        ("rf_api", ["true", "false", "false"]),
        ("rf_backup", ["true", "true", "false"]),
    ] {
        let usage: bool =
            sqlx::query_scalar("SELECT has_sequence_privilege($1::name, $2::text, 'USAGE')")
                .bind(role)
                .bind(sequence)
                .fetch_one(&pool)
                .await
                .expect("sequence usage");
        let select: bool =
            sqlx::query_scalar("SELECT has_sequence_privilege($1::name, $2::text, 'SELECT')")
                .bind(role)
                .bind(sequence)
                .fetch_one(&pool)
                .await
                .expect("sequence select");
        let update: bool =
            sqlx::query_scalar("SELECT has_sequence_privilege($1::name, $2::text, 'UPDATE')")
                .bind(role)
                .bind(sequence)
                .fetch_one(&pool)
                .await
                .expect("sequence update");
        assert_eq!(
            [
                usage.to_string().as_str(),
                select.to_string().as_str(),
                update.to_string().as_str()
            ],
            expected,
            "{role} sequence privileges"
        );
    }
    for role in denied_roles {
        for privilege in ["USAGE", "SELECT", "UPDATE"] {
            let granted: bool =
                sqlx::query_scalar("SELECT has_sequence_privilege($1::name, $2::text, $3::text)")
                    .bind(role)
                    .bind(sequence)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("sequence privilege");
            assert!(!granted, "{role} must not have {privilege} on {sequence}");
        }
    }
    let public_seq: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM pg_class c,
                  aclexplode(COALESCE(c.relacl, acldefault('S', c.relowner))) acl
             WHERE c.oid = to_regclass($1) AND acl.grantee = 0
         )",
    )
    .bind(sequence)
    .fetch_one(&pool)
    .await
    .expect("inspect PUBLIC sequence ACL");
    assert!(!public_seq, "PUBLIC must have no privileges on {sequence}");

    // admin_audit_log remains append-only for rf_api.
    for (privilege, expected) in [
        ("SELECT", true),
        ("INSERT", true),
        ("UPDATE", false),
        ("DELETE", false),
        ("TRUNCATE", false),
    ] {
        let api: bool = sqlx::query_scalar(
            "SELECT has_table_privilege('rf_api', 'public.admin_audit_log', $1::text)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("inspect admin audit privilege");
        assert_eq!(api, expected, "rf_api {privilege} on admin_audit_log");
    }
    let backup_update: bool = sqlx::query_scalar(
        "SELECT has_table_privilege('rf_backup', 'public.admin_audit_log', 'UPDATE')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect backup audit privilege");
    assert!(!backup_update);
    let backup_select: bool = sqlx::query_scalar(
        "SELECT has_table_privilege('rf_backup', 'public.admin_audit_log', 'SELECT')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect backup audit select");
    assert!(backup_select);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn user_favorites_type_check_extends_network_types_and_preserves_existing(pool: PgPool) {
    let user_id = seed_user(&pool).await;
    let existing = ["STATION", "BTS_SITE", "REPEATER"];
    let network = [
        "NETWORK_CITY",
        "NETWORK_ROUTE",
        "NETWORK_IXP",
        "NETWORK_ASN",
        "NETWORK_LANDING",
        "NETWORK_FACILITY",
    ];
    for (index, entity_type) in existing.iter().chain(network.iter()).enumerate() {
        sqlx::query(
            "INSERT INTO user_favorites (user_id, entity_type, entity_key)
             VALUES ($1, $2, $3)",
        )
        .bind(user_id)
        .bind(entity_type)
        .bind(format!("key-{index}"))
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("favorite type {entity_type} must be accepted: {error}"));
    }

    let error = sqlx::query(
        "INSERT INTO user_favorites (user_id, entity_type, entity_key)
         VALUES ($1, 'BOGUS_TYPE', 'key')",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .expect_err("bogus favorite type must fail");
    assert_eq!(constraint_of(&error), Some("user_favorites_type_chk"));

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_favorites WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("count favorites");
    assert_eq!(count, (existing.len() + network.len()) as i64);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn curation_schema_is_owned_by_migration_0063_without_new_migration(pool: PgPool) {
    let version: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .expect("read schema version");
    assert!(
        version >= 63,
        "migration 0063 curation schema must be applied, got {version}"
    );
    let migration_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM _sqlx_migrations WHERE description LIKE '%network_curation%'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect migrations");
    assert_eq!(
        migration_count, 0,
        "0063 owns curation schema; no later migration may add curation DDL"
    );
}
