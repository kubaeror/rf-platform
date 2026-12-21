//! Schema tests for migrations 0040–0044 derived BTS tables, admin operator
//! aliases, admin match overrides, the append-only BTS site-event log, catalog
//! seeds, and the least-privilege matcher role.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test bts_schema -- --ignored`

use api_server::EXPECTED_SCHEMA_VERSION;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

const OPENCELLID_ATTRIBUTION: &str = "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.";

async fn insert_bts_site(pool: &PgPool, site_key: &str, match_state: &str) {
    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location, location_precision, match_state,
              confidence, match_method, refreshed_at)
         VALUES ($1, 'orange',
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 'UKE_PERMIT', $2, 100, 'uke_only', now())",
    )
    .bind(site_key)
    .bind(match_state)
    .execute(pool)
    .await
    .expect("insert bts site");
}

async fn insert_network_site(pool: &PgPool, business_key: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO network_sites (business_key, source_type, network_type, row_hash)
         VALUES ($1, 'TEST', 'LTE', repeat('a', 64))
         RETURNING id",
    )
    .bind(business_key)
    .fetch_one(pool)
    .await
    .expect("insert network site")
}

async fn insert_cell_site(pool: &PgPool, external_id: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, fetched_at, license, attribution)
         VALUES ('OPENCELLID', $1, 'LTE', 260, now(), 'CC BY-SA 4.0', $2)
         RETURNING id",
    )
    .bind(external_id)
    .bind(OPENCELLID_ATTRIBUTION)
    .fetch_one(pool)
    .await
    .expect("insert cell site")
}

async fn insert_member(
    tx: &mut Transaction<'_, Postgres>,
    site_key: &str,
    source_key: &str,
    network_site_id: Option<Uuid>,
    cell_site_id: Option<i64>,
) -> Result<(), sqlx::Error> {
    insert_member_with_confidence(tx, site_key, source_key, network_site_id, cell_site_id, 50).await
}

async fn insert_member_with_confidence(
    tx: &mut Transaction<'_, Postgres>,
    site_key: &str,
    source_key: &str,
    network_site_id: Option<Uuid>,
    cell_site_id: Option<i64>,
    confidence: i16,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO bts_site_members
             (site_key, source_key, network_site_id, cell_site_id, confidence,
              match_method)
         VALUES ($1, $2, $3, $4, $5, 'operator_tech_distance')",
    )
    .bind(site_key)
    .bind(source_key)
    .bind(network_site_id)
    .bind(cell_site_id)
    .bind(confidence)
    .execute(&mut **tx)
    .await
    .map(|_| ())
}

fn database_code(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(|database_error| database_error.code())
        .map(|code| code.to_string())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_sites_rejects_invalid_match_state(pool: PgPool) {
    insert_bts_site(&pool, "uke:0000000000000001", "MATCHED").await;

    let error = sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location_precision, match_state, confidence,
              refreshed_at)
         VALUES ('uke:0000000000000002', 'orange', 'UKE_PERMIT',
                 'MATCHED_BUT_UNKNOWN', 100, now())",
    )
    .execute(&pool)
    .await
    .expect_err("an unknown match_state must be rejected");

    assert_eq!(
        database_code(&error).as_deref(),
        Some("23514"),
        "match_state must be protected by a CHECK constraint: {error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_members_rejects_mismatched_source_identities(pool: PgPool) {
    let network_site_id = insert_network_site(&pool, "bts-member-uke").await;
    let cell_site_id = insert_cell_site(&pool, "LTE:260:1:100:200:1").await;
    insert_bts_site(&pool, "uke:0000000000000003", "MATCHED").await;

    let mut tx = pool.begin().await.expect("begin");

    sqlx::query("SAVEPOINT both_identities")
        .execute(&mut *tx)
        .await
        .expect("savepoint");
    let error = insert_member(
        &mut tx,
        "uke:0000000000000003",
        "UKE",
        Some(network_site_id),
        Some(cell_site_id),
    )
    .await
    .expect_err("a member with two raw identities must be rejected");
    assert_eq!(
        database_code(&error).as_deref(),
        Some("23514"),
        "the exact-one-identity check must reject both ids: {error}"
    );
    sqlx::query("ROLLBACK TO SAVEPOINT both_identities")
        .execute(&mut *tx)
        .await
        .expect("rollback to savepoint");

    sqlx::query("SAVEPOINT uke_with_cell")
        .execute(&mut *tx)
        .await
        .expect("savepoint");
    let error = insert_member(
        &mut tx,
        "uke:0000000000000003",
        "UKE",
        None,
        Some(cell_site_id),
    )
    .await
    .expect_err("a UKE member must not use a cell_site_id");
    assert_eq!(
        database_code(&error).as_deref(),
        Some("23514"),
        "the source check must reject a UKE member with only a cell id: {error}"
    );
    sqlx::query("ROLLBACK TO SAVEPOINT uke_with_cell")
        .execute(&mut *tx)
        .await
        .expect("rollback to savepoint");

    sqlx::query("SAVEPOINT cell_with_network")
        .execute(&mut *tx)
        .await
        .expect("savepoint");
    let error = insert_member(
        &mut tx,
        "uke:0000000000000003",
        "OPENCELLID",
        Some(network_site_id),
        None,
    )
    .await
    .expect_err("an OpenCelliD member must not use a network_site_id");
    assert_eq!(
        database_code(&error).as_deref(),
        Some("23514"),
        "the source check must reject an OpenCelliD member with only a network id: {error}"
    );
    sqlx::query("ROLLBACK TO SAVEPOINT cell_with_network")
        .execute(&mut *tx)
        .await
        .expect("rollback to savepoint");

    tx.rollback().await.expect("rollback");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_aliases_have_the_expected_shape(pool: PgPool) {
    let columns: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT column_name, data_type, is_nullable, column_default
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'bts_site_aliases'
         ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .expect("bts_site_aliases columns");

    assert_eq!(
        columns,
        vec![
            (
                "alias_key".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "site_key".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "reason".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "created_at".to_string(),
                "timestamp with time zone".to_string(),
                "NO".to_string(),
                Some("now()".to_string()),
            ),
        ],
        "the alias table shape must stay stable"
    );

    let primary_key: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conname = 'bts_site_aliases_pkey'
           AND conrelid = 'public.bts_site_aliases'::regclass",
    )
    .fetch_one(&pool)
    .await
    .expect("alias primary key");
    assert_eq!(primary_key, "PRIMARY KEY (alias_key)");

    let self_check: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conname = 'bts_site_aliases_not_self_chk'
           AND conrelid = 'public.bts_site_aliases'::regclass
           AND contype = 'c'",
    )
    .fetch_one(&pool)
    .await
    .expect("alias self-check");
    assert!(
        self_check.contains("alias_key <> site_key"),
        "the self-alias CHECK must compare both keys: {self_check}"
    );

    let index: (bool, String) = sqlx::query_as(
        "SELECT i.indisunique, pg_get_indexdef(i.indexrelid, 1, true)
         FROM pg_index i
         JOIN pg_class ic ON ic.oid = i.indexrelid
         JOIN pg_class tc ON tc.oid = i.indrelid
         WHERE ic.relname = 'bts_site_aliases_site_key_idx'
           AND tc.relname = 'bts_site_aliases'
           AND tc.relnamespace = 'public'::regnamespace",
    )
    .fetch_one(&pool)
    .await
    .expect("alias site_key index");
    assert_eq!(index, (false, "site_key".to_string()));

    let foreign_keys: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM pg_constraint
         WHERE conrelid = 'public.bts_site_aliases'::regclass AND contype = 'f'",
    )
    .fetch_one(&pool)
    .await
    .expect("alias foreign keys");
    assert_eq!(
        foreign_keys, 0,
        "bts_site_aliases must not reference bts_sites: the matcher rebuild deletes and recreates the target rows"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_aliases_reject_self_aliases_and_survive_a_target_delete(pool: PgPool) {
    insert_bts_site(&pool, "cell:700", "OPENCELLID_ONLY").await;

    let error = sqlx::query(
        "INSERT INTO bts_site_aliases (alias_key, site_key, reason)
         VALUES ('cell:700', 'cell:700', 'cluster_membership_changed')",
    )
    .execute(&pool)
    .await
    .expect_err("an alias must not point at itself");
    assert_eq!(
        database_code(&error).as_deref(),
        Some("23514"),
        "the self-alias CHECK must reject alias_key = site_key: {error}"
    );

    sqlx::query(
        "INSERT INTO bts_site_aliases (alias_key, site_key, reason)
         VALUES ('cell:699', 'cell:700', 'cluster_membership_changed')",
    )
    .execute(&pool)
    .await
    .expect("a cluster alias");

    sqlx::query("DELETE FROM bts_sites WHERE site_key = 'cell:700'")
        .execute(&pool)
        .await
        .expect("delete the alias target");

    let alias: (String, Option<String>) = sqlx::query_as(
        "SELECT site_key, created_at::text
         FROM bts_site_aliases WHERE alias_key = 'cell:699'",
    )
    .fetch_one(&pool)
    .await
    .expect("the alias survives a target delete because there is no foreign key");
    assert_eq!(alias.0, "cell:700", "the orphan keeps its logical target");
    assert!(alias.1.is_some(), "created_at is populated by default");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_aliases_grant_the_matcher_dml_and_the_api_select(pool: PgPool) {
    for privilege in ["SELECT", "INSERT", "UPDATE", "DELETE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(
                 'rf_bts_matcher', 'public.bts_site_aliases', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("matcher alias privilege");
        assert!(
            granted,
            "rf_bts_matcher must have {privilege} on bts_site_aliases"
        );
    }

    for privilege in ["SELECT"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege('rf_api', 'public.bts_site_aliases', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("api alias privilege");
        assert!(granted, "rf_api must have {privilege} on bts_site_aliases");
    }
    for privilege in ["INSERT", "UPDATE", "DELETE", "TRUNCATE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege('rf_api', 'public.bts_site_aliases', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("api alias denial");
        assert!(
            !granted,
            "rf_api must not have {privilege} on bts_site_aliases: aliases are matcher-owned"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn schema_version_is_current(pool: PgPool) {
    let applied: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(&pool)
            .await
            .expect("applied migration version");
    assert!(
        applied.is_some_and(|version| version >= 63),
        "migration 0063 must be applied, got {applied:?}"
    );
    assert_eq!(
        EXPECTED_SCHEMA_VERSION, 65,
        "the binary must require the latest schema migration"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_events_have_the_expected_shape(pool: PgPool) {
    let columns: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT column_name, data_type, is_nullable, column_default
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'bts_site_events'
         ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .expect("bts_site_events columns");

    assert_eq!(
        columns,
        vec![
            (
                "id".to_string(),
                "bigint".to_string(),
                "NO".to_string(),
                Some("nextval('bts_site_events_id_seq'::regclass)".to_string()),
            ),
            (
                "event_type".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "site_key".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "operator_key".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "match_state".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "confidence".to_string(),
                "smallint".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "location".to_string(),
                "USER-DEFINED".to_string(),
                "YES".to_string(),
                None
            ),
            (
                "match_method".to_string(),
                "text".to_string(),
                "YES".to_string(),
                None
            ),
            (
                "summary".to_string(),
                "jsonb".to_string(),
                "NO".to_string(),
                Some("'{}'::jsonb".to_string()),
            ),
            (
                "created_at".to_string(),
                "timestamp with time zone".to_string(),
                "NO".to_string(),
                Some("now()".to_string()),
            ),
        ],
        "the site-event table shape must stay stable"
    );

    let location: (i32, String) = sqlx::query_as(
        "SELECT srid, type FROM geography_columns
         WHERE f_table_schema = 'public'
           AND f_table_name = 'bts_site_events'
           AND f_geography_column = 'location'",
    )
    .fetch_one(&pool)
    .await
    .expect("bts_site_events location typmod");
    assert_eq!(location, (4326, "Point".to_string()));

    let primary_key: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conname = 'bts_site_events_pkey'
           AND conrelid = 'public.bts_site_events'::regclass",
    )
    .fetch_one(&pool)
    .await
    .expect("site-event primary key");
    assert_eq!(primary_key, "PRIMARY KEY (id)");

    for constraint in [
        "bts_site_events_event_type_chk",
        "bts_site_events_match_state_chk",
        "bts_site_events_confidence_chk",
        "bts_site_events_site_key_chk",
        "bts_site_events_summary_object_chk",
    ] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM pg_constraint
                 WHERE conname = $1
                   AND conrelid = 'public.bts_site_events'::regclass
                   AND contype = 'c'
             )",
        )
        .bind(constraint)
        .fetch_one(&pool)
        .await
        .expect("site-event check");
        assert!(exists, "missing CHECK constraint {constraint}");
    }

    let event_type_check: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid) FROM pg_constraint
         WHERE conname = 'bts_site_events_event_type_chk'",
    )
    .fetch_one(&pool)
    .await
    .expect("event type check");
    for event_type in ["BTS_NEW", "BTS_CHANGED", "BTS_MATCH_CHANGED", "BTS_EXPIRED"] {
        assert!(
            event_type_check.contains(&format!("'{event_type}'")),
            "the event type check must allow {event_type}: {event_type_check}"
        );
    }

    let match_state_check: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid) FROM pg_constraint
         WHERE conname = 'bts_site_events_match_state_chk'",
    )
    .fetch_one(&pool)
    .await
    .expect("match state check");
    for match_state in ["MATCHED", "UKE_ONLY", "OPENCELLID_ONLY", "AMBIGUOUS"] {
        assert!(
            match_state_check.contains(&format!("'{match_state}'")),
            "the match state check must allow {match_state}: {match_state_check}"
        );
    }

    let created_index: (String, String) = sqlx::query_as(
        "SELECT am.amname, pg_get_indexdef(i.indexrelid, 1, true)
         FROM pg_index i
         JOIN pg_class ic ON ic.oid = i.indexrelid
         JOIN pg_class tc ON tc.oid = i.indrelid
         JOIN pg_am am ON am.oid = ic.relam
         WHERE ic.relname = 'bts_site_events_created_at_idx'
           AND tc.relname = 'bts_site_events'
           AND tc.relnamespace = 'public'::regnamespace",
    )
    .fetch_one(&pool)
    .await
    .expect("site-event created_at index");
    assert_eq!(
        created_index,
        ("btree".to_string(), "created_at".to_string())
    );

    let site_key_index: (String, i16, String, String, bool) = sqlx::query_as(
        "SELECT am.amname, i.indnkeyatts,
                pg_get_indexdef(i.indexrelid, 1, true),
                pg_get_indexdef(i.indexrelid, 2, true),
                pg_get_indexdef(i.indexrelid) LIKE '%id DESC%'
         FROM pg_index i
         JOIN pg_class ic ON ic.oid = i.indexrelid
         JOIN pg_class tc ON tc.oid = i.indrelid
         JOIN pg_am am ON am.oid = ic.relam
         WHERE ic.relname = 'bts_site_events_site_key_idx'
           AND tc.relname = 'bts_site_events'
           AND tc.relnamespace = 'public'::regnamespace",
    )
    .fetch_one(&pool)
    .await
    .expect("site-event site_key index");
    assert_eq!(site_key_index.0, "btree");
    assert_eq!(site_key_index.1, 2);
    assert_eq!(site_key_index.2, "site_key");
    assert_eq!(site_key_index.3, "id");
    assert!(site_key_index.4, "the second index key must sort id DESC");

    let bts_foreign_keys: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_constraint
         WHERE conrelid = 'public.bts_site_events'::regclass
           AND contype = 'f'
           AND confrelid IN (
               'public.bts_sites'::regclass,
               'public.bts_site_members'::regclass
           )",
    )
    .fetch_one(&pool)
    .await
    .expect("site-event foreign keys");
    assert_eq!(
        bts_foreign_keys, 0,
        "the event log must not reference the rebuilt bts_sites layer"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_events_reject_invalid_values(pool: PgPool) {
    let valid = sqlx::query(
        "INSERT INTO bts_site_events
             (event_type, site_key, operator_key, match_state, confidence,
              location, match_method, summary)
         VALUES ('BTS_NEW', 'uke:bbbbbbbbbbbbbbbb', 'orange', 'MATCHED', 95,
                 ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
                 'operator_tech_distance', '{\"reason\":\"check\"}'::jsonb)",
    )
    .execute(&pool)
    .await;
    assert!(valid.is_ok(), "a valid event must be accepted: {valid:?}");

    let invalid_rows = [
        (
            "BTS_UNKNOWN",
            "uke:bbbbbbbbbbbbbbbb",
            "MATCHED",
            95_i16,
            serde_json::json!({"reason": "check"}),
        ),
        (
            "BTS_NEW",
            "uke:bbbbbbbbbbbbbbbb",
            "MATCHED",
            101_i16,
            serde_json::json!({"reason": "check"}),
        ),
        (
            "BTS_NEW",
            "uke:bbbbbbbbbbbbbbbb",
            "UNKNOWN",
            95_i16,
            serde_json::json!({"reason": "check"}),
        ),
        (
            "BTS_NEW",
            "uke:XYZ",
            "MATCHED",
            95_i16,
            serde_json::json!({"reason": "check"}),
        ),
        (
            "BTS_NEW",
            "uke:bbbbbbbbbbbbbbbb",
            "MATCHED",
            95_i16,
            serde_json::json!(["not", "an", "object"]),
        ),
    ];

    for (event_type, site_key, match_state, confidence, summary) in invalid_rows {
        let error = sqlx::query(
            "INSERT INTO bts_site_events
                 (event_type, site_key, operator_key, match_state, confidence,
                  summary)
             VALUES ($1, $2, 'orange', $3, $4, $5)",
        )
        .bind(event_type)
        .bind(site_key)
        .bind(match_state)
        .bind(confidence)
        .bind(summary)
        .execute(&pool)
        .await
        .expect_err("an invalid site event must be rejected");
        assert_eq!(
            database_code(&error).as_deref(),
            Some("23514"),
            "CHECK violation expected for {event_type}/{site_key}/{match_state}/{confidence}: {error}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_events_survive_a_derived_rebuild(pool: PgPool) {
    insert_bts_site(&pool, "uke:1234567890abcdef", "UKE_ONLY").await;

    sqlx::query(
        "INSERT INTO bts_site_events
             (event_type, site_key, operator_key, match_state, confidence,
              match_method, summary)
         VALUES ('BTS_NEW', 'uke:1234567890abcdef', 'orange', 'UKE_ONLY', 100,
                 'uke_only', '{\"reason\":\"rebuilt\"}'::jsonb)",
    )
    .execute(&pool)
    .await
    .expect("insert an event for the derived site");

    sqlx::query("DELETE FROM bts_sites WHERE site_key = 'uke:1234567890abcdef'")
        .execute(&pool)
        .await
        .expect("simulate the matcher rebuild deleting the derived site");

    let surviving: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM bts_site_events WHERE site_key = 'uke:1234567890abcdef'",
    )
    .fetch_one(&pool)
    .await
    .expect("site-event count after the derived rebuild");
    assert_eq!(
        surviving, 1,
        "the event log is historical and must survive a derived-layer rebuild"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_events_grants_are_append_only(pool: PgPool) {
    for privilege in ["SELECT", "INSERT", "DELETE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(
                 'rf_bts_matcher', 'public.bts_site_events', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("matcher site-event privilege");
        assert!(
            granted,
            "rf_bts_matcher must have {privilege} on bts_site_events"
        );
    }
    for privilege in ["UPDATE", "TRUNCATE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(
                 'rf_bts_matcher', 'public.bts_site_events', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("matcher site-event denial");
        assert!(
            !granted,
            "rf_bts_matcher must not have {privilege} on bts_site_events"
        );
    }

    for role in ["rf_watchdog", "rf_api"] {
        let select: bool = sqlx::query_scalar(
            "SELECT has_table_privilege($1, 'public.bts_site_events', 'SELECT')",
        )
        .bind(role)
        .fetch_one(&pool)
        .await
        .expect("site-event reader");
        assert!(select, "{role} must be able to read bts_site_events");

        for privilege in ["INSERT", "UPDATE", "DELETE", "TRUNCATE"] {
            let granted: bool =
                sqlx::query_scalar("SELECT has_table_privilege($1, 'public.bts_site_events', $2)")
                    .bind(role)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("site-event reader denial");
            assert!(
                !granted,
                "{role} must not have {privilege} on bts_site_events"
            );
        }
    }

    let sequence_usage: bool = sqlx::query_scalar(
        "SELECT has_sequence_privilege(
             'rf_bts_matcher', 'public.bts_site_events_id_seq', 'USAGE')",
    )
    .fetch_one(&pool)
    .await
    .expect("matcher site-event sequence privilege");
    assert!(
        sequence_usage,
        "rf_bts_matcher must be able to allocate event ids"
    );
    for privilege in ["SELECT", "UPDATE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_sequence_privilege(
                 'rf_bts_matcher', 'public.bts_site_events_id_seq', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("matcher site-event sequence denial");
        assert!(
            !granted,
            "rf_bts_matcher must not have {privilege} on bts_site_events_id_seq"
        );
    }

    let scan_select: bool = sqlx::query_scalar(
        "SELECT has_table_privilege(
             'rf_bts_matcher', 'public.alert_scan_state', 'SELECT')",
    )
    .fetch_one(&pool)
    .await
    .expect("matcher scan-state privilege");
    assert!(
        scan_select,
        "rf_bts_matcher must read its bts_site_events cursor"
    );
    for privilege in ["INSERT", "UPDATE", "DELETE", "TRUNCATE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(
                 'rf_bts_matcher', 'public.alert_scan_state', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("matcher scan-state denial");
        assert!(
            !granted,
            "rf_bts_matcher must not have {privilege} on alert_scan_state"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_scan_state_is_seeded_at_zero(pool: PgPool) {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT stream, last_id FROM alert_scan_state
         WHERE stream = 'bts_site_events'",
    )
    .fetch_all(&pool)
    .await
    .expect("bts site-event scan state");
    assert_eq!(
        rows,
        vec![("bts_site_events".to_string(), 0)],
        "a fresh database starts the event cursor at zero"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn alert_events_accepts_bts_site_entity_type(pool: PgPool) {
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('bts-site-event-user', 'not-a-real-hash', 'admin')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("site-event user");

    let watchdog_id: Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs
             (user_id, name, channel_type, target_endpoint, teryt_code,
              event_types)
         VALUES ($1, 'BTS check', 'DISCORD_WEBHOOK',
                 'https://discord.com/api/webhooks/1/token', '1465',
                 ARRAY['BTS_NEW'])
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("site-event watchdog");

    sqlx::query(
        "INSERT INTO alert_events
             (watchdog_id, user_id, event_type, entity_type, entity_id,
              title, body, dedupe_key)
         VALUES ($1, $2, 'BTS_NEW', 'BTS_SITE', 'uke:bbbbbbbbbbbbbbbb',
                 'BTS site changed', 'A BTS site changed state', repeat('a', 64))",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .expect("BTS_SITE must be an accepted alert entity type");

    let error = sqlx::query(
        "INSERT INTO alert_events
             (watchdog_id, user_id, event_type, entity_type, entity_id,
              title, body, dedupe_key)
         VALUES ($1, $2, 'BTS_NEW', 'BTS_UNKNOWN', 'uke:bbbbbbbbbbbbbbbb',
                 'BTS site changed', 'A BTS site changed state', repeat('b', 64))",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .expect_err("an unknown alert entity type must be rejected");
    assert_eq!(
        database_code(&error).as_deref(),
        Some("23514"),
        "alert_events_entity_chk must reject BTS_UNKNOWN: {error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_operator_mnc_aliases_have_the_expected_shape(pool: PgPool) {
    let columns: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT column_name, data_type, is_nullable, column_default
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'bts_operator_mnc_aliases'
         ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .expect("bts_operator_mnc_aliases columns");

    assert_eq!(
        columns,
        vec![
            (
                "mcc".to_string(),
                "smallint".to_string(),
                "NO".to_string(),
                Some("260".to_string()),
            ),
            (
                "mnc".to_string(),
                "smallint".to_string(),
                "NO".to_string(),
                None,
            ),
            (
                "operator_key".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None,
            ),
            (
                "operator_name".to_string(),
                "text".to_string(),
                "YES".to_string(),
                None,
            ),
            (
                "source_key".to_string(),
                "text".to_string(),
                "NO".to_string(),
                Some("'ADMIN'::text".to_string()),
            ),
            (
                "is_active".to_string(),
                "boolean".to_string(),
                "NO".to_string(),
                Some("true".to_string()),
            ),
            (
                "created_by".to_string(),
                "uuid".to_string(),
                "YES".to_string(),
                None,
            ),
            (
                "created_at".to_string(),
                "timestamp with time zone".to_string(),
                "NO".to_string(),
                Some("now()".to_string()),
            ),
            (
                "updated_at".to_string(),
                "timestamp with time zone".to_string(),
                "NO".to_string(),
                Some("now()".to_string()),
            ),
        ],
        "the operator alias table shape must stay stable"
    );

    let primary_key: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conname = 'bts_operator_mnc_aliases_pkey'
           AND conrelid = 'public.bts_operator_mnc_aliases'::regclass",
    )
    .fetch_one(&pool)
    .await
    .expect("operator alias primary key");
    assert_eq!(primary_key, "PRIMARY KEY (mcc, mnc)");

    let operator_check: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conname = 'bts_operator_mnc_aliases_operator_chk'
           AND conrelid = 'public.bts_operator_mnc_aliases'::regclass
           AND contype = 'c'",
    )
    .fetch_one(&pool)
    .await
    .expect("operator key check");
    for allowed in ["plus", "t-mobile", "orange", "play"] {
        assert!(
            operator_check.contains(&format!("'{allowed}'")),
            "the operator check must allow {allowed}: {operator_check}"
        );
    }
    assert!(
        !operator_check.contains("unknown"),
        "the operator check must reject unknown: {operator_check}"
    );

    let creator_fk: (String, String) = sqlx::query_as(
        "SELECT pg_get_constraintdef(oid), confdeltype::text
         FROM pg_constraint
         WHERE conname = 'bts_operator_mnc_aliases_created_by_fkey'
           AND conrelid = 'public.bts_operator_mnc_aliases'::regclass
           AND contype = 'f'",
    )
    .fetch_one(&pool)
    .await
    .expect("operator alias created_by foreign key");
    assert!(
        creator_fk
            .0
            .contains("FOREIGN KEY (created_by) REFERENCES users(id)"),
        "created_by must reference users: {}",
        creator_fk.0
    );
    assert_eq!(
        creator_fk.1, "n",
        "deleting a user must set created_by to NULL, not delete the alias"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_operator_mnc_aliases_reject_unknown_keys_and_duplicates(pool: PgPool) {
    sqlx::query(
        "INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key)
         VALUES (260, 9, 'orange')",
    )
    .execute(&pool)
    .await
    .expect("a valid alias");

    let owner_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('alias-owner', 'not-a-real-hash', 'admin')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("alias owner");
    sqlx::query(
        "INSERT INTO bts_operator_mnc_aliases
             (mnc, operator_key, operator_name, created_by)
         VALUES (10, 'plus', 'Plus (domyślny MCC)', $1)",
    )
    .bind(owner_id)
    .execute(&pool)
    .await
    .expect("a default-MCC alias with an owner");

    let defaults: (i16, String, bool) = sqlx::query_as(
        "SELECT mcc, source_key, is_active
         FROM bts_operator_mnc_aliases WHERE mnc = 10",
    )
    .fetch_one(&pool)
    .await
    .expect("alias defaults");
    assert_eq!(defaults, (260, "ADMIN".to_string(), true));

    for operator_key in ["unknown", "nokia", "Orange"] {
        let error = sqlx::query(
            "INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key)
             VALUES (260, 11, $1)",
        )
        .bind(operator_key)
        .execute(&pool)
        .await
        .expect_err("an unsupported operator key must be rejected");
        assert_eq!(
            database_code(&error).as_deref(),
            Some("23514"),
            "the operator check must reject {operator_key}: {error}"
        );
    }

    let duplicate = sqlx::query(
        "INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key)
         VALUES (260, 9, 'play')",
    )
    .execute(&pool)
    .await
    .expect_err("one alias per (mcc, mnc)");
    assert_eq!(
        database_code(&duplicate).as_deref(),
        Some("23505"),
        "the primary key must reject a duplicate MNC: {duplicate}"
    );

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(owner_id)
        .execute(&pool)
        .await
        .expect("delete the alias owner");
    let owner: Option<Uuid> =
        sqlx::query_scalar("SELECT created_by FROM bts_operator_mnc_aliases WHERE mnc = 10")
            .fetch_one(&pool)
            .await
            .expect("alias owner after user delete");
    assert_eq!(
        owner, None,
        "deleting a user must keep the alias and only null created_by"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_operator_mnc_aliases_grant_the_matcher_select_and_the_api_crud(pool: PgPool) {
    let matcher_select: bool = sqlx::query_scalar(
        "SELECT has_table_privilege(
             'rf_bts_matcher', 'public.bts_operator_mnc_aliases', 'SELECT')",
    )
    .fetch_one(&pool)
    .await
    .expect("matcher alias select");
    assert!(
        matcher_select,
        "rf_bts_matcher must be able to read active operator aliases"
    );

    for privilege in ["INSERT", "UPDATE", "DELETE", "TRUNCATE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(
                 'rf_bts_matcher', 'public.bts_operator_mnc_aliases', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("matcher alias denial");
        assert!(
            !granted,
            "rf_bts_matcher must not have {privilege} on bts_operator_mnc_aliases"
        );
    }

    for privilege in ["SELECT", "INSERT", "UPDATE", "DELETE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(
                 'rf_api', 'public.bts_operator_mnc_aliases', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("api alias privilege");
        assert!(
            granted,
            "rf_api must have {privilege} on bts_operator_mnc_aliases for admin CRUD"
        );
    }

    let truncate: bool = sqlx::query_scalar(
        "SELECT has_table_privilege(
             'rf_api', 'public.bts_operator_mnc_aliases', 'TRUNCATE')",
    )
    .fetch_one(&pool)
    .await
    .expect("api alias truncate");
    assert!(
        !truncate,
        "rf_api must not have TRUNCATE on operator aliases"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_members_rejects_two_uke_rows_for_one_network_site(pool: PgPool) {
    let network_site_id = insert_network_site(&pool, "bts-member-duplicate").await;
    insert_bts_site(&pool, "uke:0000000000000004", "UKE_ONLY").await;
    insert_bts_site(&pool, "uke:0000000000000005", "UKE_ONLY").await;

    let mut tx = pool.begin().await.expect("begin");
    insert_member(
        &mut tx,
        "uke:0000000000000004",
        "UKE",
        Some(network_site_id),
        None,
    )
    .await
    .expect("first UKE member");
    let error = insert_member(
        &mut tx,
        "uke:0000000000000005",
        "UKE",
        Some(network_site_id),
        None,
    )
    .await
    .expect_err("one network site may belong to only one derived site");

    assert_eq!(
        database_code(&error).as_deref(),
        Some("23505"),
        "the partial unique index must reject a second UKE member: {error}"
    );
    tx.rollback().await.expect("rollback");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_site_members_rejects_duplicate_cell_and_invalid_confidence(pool: PgPool) {
    let network_site_id = insert_network_site(&pool, "bts-member-cell-duplicate").await;
    let cell_site_id = insert_cell_site(&pool, "LTE:260:1:100:200:4").await;
    insert_bts_site(&pool, "uke:0000000000000008", "OPENCELLID_ONLY").await;
    insert_bts_site(&pool, "uke:0000000000000009", "OPENCELLID_ONLY").await;

    let mut tx = pool.begin().await.expect("begin");

    sqlx::query("SAVEPOINT duplicate_cell")
        .execute(&mut *tx)
        .await
        .expect("savepoint");
    insert_member(
        &mut tx,
        "uke:0000000000000008",
        "OPENCELLID",
        None,
        Some(cell_site_id),
    )
    .await
    .expect("first OpenCelliD member");
    let error = insert_member(
        &mut tx,
        "uke:0000000000000009",
        "OPENCELLID",
        None,
        Some(cell_site_id),
    )
    .await
    .expect_err("one cell site may belong to only one derived site");
    assert_eq!(
        database_code(&error).as_deref(),
        Some("23505"),
        "the partial unique index must reject a second OpenCelliD member: {error}"
    );
    sqlx::query("ROLLBACK TO SAVEPOINT duplicate_cell")
        .execute(&mut *tx)
        .await
        .expect("rollback to savepoint");

    sqlx::query("SAVEPOINT bad_confidence")
        .execute(&mut *tx)
        .await
        .expect("savepoint");
    let error = insert_member_with_confidence(
        &mut tx,
        "uke:0000000000000008",
        "UKE",
        Some(network_site_id),
        None,
        101,
    )
    .await
    .expect_err("member confidence above 100 must be rejected");
    assert_eq!(
        database_code(&error).as_deref(),
        Some("23514"),
        "the member confidence check must reject 101: {error}"
    );
    sqlx::query("ROLLBACK TO SAVEPOINT bad_confidence")
        .execute(&mut *tx)
        .await
        .expect("rollback to savepoint");

    tx.rollback().await.expect("rollback");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn deleting_a_raw_row_cascades_only_its_member(pool: PgPool) {
    let network_site_id = insert_network_site(&pool, "bts-cascade-uke").await;
    let cell_site_id = insert_cell_site(&pool, "LTE:260:1:100:200:2").await;
    insert_bts_site(&pool, "uke:0000000000000006", "UKE_ONLY").await;
    insert_bts_site(&pool, "cell:1", "OPENCELLID_ONLY").await;

    let mut tx = pool.begin().await.expect("begin");
    insert_member(
        &mut tx,
        "uke:0000000000000006",
        "UKE",
        Some(network_site_id),
        None,
    )
    .await
    .expect("UKE member");
    insert_member(&mut tx, "cell:1", "OPENCELLID", None, Some(cell_site_id))
        .await
        .expect("OpenCelliD member");
    tx.commit().await.expect("commit");

    sqlx::query("DELETE FROM network_sites WHERE id = $1")
        .bind(network_site_id)
        .execute(&pool)
        .await
        .expect("delete network site");

    let uke_members: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_site_members WHERE site_key = $1")
            .bind("uke:0000000000000006")
            .fetch_one(&pool)
            .await
            .expect("UKE member count");
    let cell_members: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_site_members WHERE site_key = 'cell:1'")
            .fetch_one(&pool)
            .await
            .expect("cell member count");
    let sites: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM bts_sites
         WHERE site_key IN ('uke:0000000000000006', 'cell:1')",
    )
    .fetch_one(&pool)
    .await
    .expect("derived site count");

    assert_eq!(uke_members, 0, "the raw cascade removes its member");
    assert_eq!(cell_members, 1, "an unrelated member keeps its row");
    assert_eq!(sites, 2, "derived sites survive until the matcher rebuilds");

    sqlx::query("DELETE FROM cell_sites WHERE id = $1")
        .bind(cell_site_id)
        .execute(&pool)
        .await
        .expect("delete cell site");

    let remaining_members: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_site_members")
        .fetch_one(&pool)
        .await
        .expect("member count");
    assert_eq!(remaining_members, 0, "the cell cascade removes its member");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_catalog_has_the_bts_match_seed(pool: PgPool) {
    let row: PgRow = sqlx::query(
        "SELECT category, license, attribution, enabled, auth_mode, key_free,
                data_freshness, refresh_interval_secs, daily_budget,
                stale_after_secs, confidence, license_status, acquisition_mode,
                terms_url, privacy_review
         FROM source_catalog WHERE key = 'BTS_MATCH'",
    )
    .fetch_one(&pool)
    .await
    .expect("BTS_MATCH source seed");

    assert_eq!(row.get::<String, _>("category"), "DERIVED");
    assert_eq!(row.get::<String, _>("license"), "CC BY-SA 4.0");
    assert_eq!(row.get::<String, _>("attribution"), OPENCELLID_ATTRIBUTION);
    assert!(
        row.get::<String, _>("attribution").contains("OpenCellID"),
        "the exact OpenCelliD attribution must be preserved"
    );
    assert!(row.get::<bool, _>("enabled"));
    assert_eq!(row.get::<String, _>("auth_mode"), "NO_API");
    assert!(row.get::<bool, _>("key_free"));
    assert_eq!(row.get::<String, _>("data_freshness"), "HOURLY");
    assert_eq!(row.get::<i32, _>("refresh_interval_secs"), 3600);
    assert_eq!(row.get::<Option<i32>, _>("daily_budget"), None);
    assert_eq!(row.get::<i32, _>("stale_after_secs"), 7200);
    assert_eq!(row.get::<String, _>("confidence"), "HIGH");
    assert_eq!(row.get::<String, _>("license_status"), "approved");
    assert_eq!(row.get::<String, _>("acquisition_mode"), "AUTO_BULK");
    assert_eq!(row.get::<Option<String>, _>("terms_url"), None);
    assert_eq!(
        row.get::<String, _>("privacy_review"),
        "Derived from public UKE permits and CC BY-SA 4.0 OpenCelliD observations; no personal data; cell positions are estimates."
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_catalog_has_the_bts_matcher_seed(pool: PgPool) {
    let row: PgRow = sqlx::query(
        "SELECT source_key, category, data_category, worker_kind, fetch_mode,
                deployment_kind, health_mode, endpoint, schedule, priority,
                enabled, needs_network, needs_secrets, secret_env_prefix
         FROM worker_catalog WHERE worker = 'bts-matcher'",
    )
    .fetch_one(&pool)
    .await
    .expect("bts-matcher worker seed");

    assert_eq!(row.get::<String, _>("source_key"), "BTS_MATCH");
    assert_eq!(row.get::<String, _>("category"), "DERIVED");
    assert_eq!(row.get::<String, _>("data_category"), "NETWORK_SITES");
    assert_eq!(row.get::<String, _>("worker_kind"), "DERIVED");
    assert_eq!(row.get::<String, _>("fetch_mode"), "DATABASE");
    assert_eq!(row.get::<String, _>("deployment_kind"), "service");
    assert_eq!(row.get::<String, _>("health_mode"), "interval");
    assert_eq!(row.get::<Option<String>, _>("endpoint"), None);
    assert_eq!(row.get::<String, _>("schedule"), "3600s");
    assert_eq!(row.get::<i16, _>("priority"), 80);
    assert!(row.get::<bool, _>("enabled"));
    assert!(!row.get::<bool, _>("needs_network"));
    assert!(!row.get::<bool, _>("needs_secrets"));
    assert_eq!(row.get::<Option<String>, _>("secret_env_prefix"), None);

    let freshness: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_freshness
         WHERE source_key = 'BTS_MATCH' AND data_freshness = 'HOURLY'",
    )
    .fetch_one(&pool)
    .await
    .expect("BTS_MATCH freshness seed");
    assert_eq!(freshness, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_matcher_role_writes_derived_tables_but_not_raw_tables(pool: PgPool) {
    let network_site_id = insert_network_site(&pool, "bts-role-uke").await;
    let cell_site_id = insert_cell_site(&pool, "LTE:260:1:100:200:3").await;

    let mut tx = pool.begin().await.expect("begin");
    sqlx::query("SET LOCAL ROLE rf_bts_matcher")
        .execute(&mut *tx)
        .await
        .expect("assume the matcher role");

    // The matcher clusters unmatched cells with ST_Transform/ST_ClusterDBSCAN.
    // Both resolve SRIDs through public.spatial_ref_sys, so the role must hold
    // SELECT on it; migration 0040 also revokes the PostGIS PUBLIC default on
    // spatial_ref_sys, which makes this assertion (and the transform below)
    // fail if the grant ever disappears.
    let srs_select: bool = sqlx::query_scalar(
        "SELECT has_table_privilege(
             'rf_bts_matcher', 'public.spatial_ref_sys', 'SELECT')",
    )
    .fetch_one(&mut *tx)
    .await
    .expect("spatial_ref_sys privilege check");
    assert!(
        srs_select,
        "the matcher role must have SELECT on spatial_ref_sys"
    );

    let transformed: String = sqlx::query_scalar(
        "SELECT ST_AsText(
             ST_Transform(ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326), 32634))",
    )
    .fetch_one(&mut *tx)
    .await
    .expect("the matcher role can transform to UTM 34N under its own grants");
    assert!(
        transformed.starts_with("POINT("),
        "the transform returned a point: {transformed}"
    );

    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location_precision, match_state, confidence,
              match_method, refreshed_at)
         VALUES ('uke:0000000000000007', 'orange', 'UKE_PERMIT', 'UKE_ONLY',
                 100, 'uke_only', now())",
    )
    .execute(&mut *tx)
    .await
    .expect("the matcher may insert a derived site");

    sqlx::query("UPDATE bts_sites SET confidence = 90 WHERE site_key = 'uke:0000000000000007'")
        .execute(&mut *tx)
        .await
        .expect("the matcher may update a derived site");

    let derived_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_sites WHERE site_key = $1")
            .bind("uke:0000000000000007")
            .fetch_one(&mut *tx)
            .await
            .expect("the matcher may read its derived sites");
    assert_eq!(derived_rows, 1);

    insert_member(
        &mut tx,
        "uke:0000000000000007",
        "UKE",
        Some(network_site_id),
        None,
    )
    .await
    .expect("the matcher may insert a UKE member");
    insert_member(
        &mut tx,
        "uke:0000000000000007",
        "OPENCELLID",
        None,
        Some(cell_site_id),
    )
    .await
    .expect("the matcher may insert an OpenCelliD member");

    sqlx::query(
        "UPDATE bts_site_members SET confidence = 60
         WHERE site_key = 'uke:0000000000000007' AND source_key = 'UKE'",
    )
    .execute(&mut *tx)
    .await
    .expect("the matcher may update a member");
    sqlx::query(
        "DELETE FROM bts_site_members
         WHERE site_key = 'uke:0000000000000007' AND source_key = 'OPENCELLID'",
    )
    .execute(&mut *tx)
    .await
    .expect("the matcher may delete a member");

    sqlx::query(
        "INSERT INTO bts_site_aliases (alias_key, site_key, reason)
         VALUES ('cell:700008', 'uke:0000000000000007',
                 'cluster_membership_changed')",
    )
    .execute(&mut *tx)
    .await
    .expect("the matcher may insert a stable alias");
    sqlx::query(
        "UPDATE bts_site_aliases SET reason = 'cluster_membership_changed'
         WHERE alias_key = 'cell:700008'",
    )
    .execute(&mut *tx)
    .await
    .expect("the matcher may update a stable alias");
    let alias_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_site_aliases WHERE alias_key = 'cell:700008'")
            .fetch_one(&mut *tx)
            .await
            .expect("the matcher may read its stable aliases");
    assert_eq!(alias_rows, 1);
    sqlx::query("DELETE FROM bts_site_aliases WHERE alias_key = 'cell:700008'")
        .execute(&mut *tx)
        .await
        .expect("the matcher may delete a stable alias");

    sqlx::query(
        "INSERT INTO worker_heartbeats (worker, status, last_started_at)
         VALUES ('bts-matcher', 'OK', now())
         ON CONFLICT (worker) DO UPDATE SET status = EXCLUDED.status",
    )
    .execute(&mut *tx)
    .await
    .expect("the matcher may record a heartbeat");

    sqlx::query(
        "INSERT INTO worker_runs (worker, started_at, finished_at, status)
         VALUES ('bts-matcher', now(), now(), 'OK')",
    )
    .execute(&mut *tx)
    .await
    .expect("the matcher may record a run");

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now(), last_attempt_at = now(), stale = false
         WHERE source_key = 'BTS_MATCH'",
    )
    .execute(&mut *tx)
    .await
    .expect("the matcher may update its source freshness");

    for denied in [
        "UPDATE network_sites SET source_type = source_type",
        "INSERT INTO cell_sites
             (source_key, external_id, radio, mcc, fetched_at, license, attribution)
         VALUES ('OPENCELLID', 'LTE:260:denied', 'LTE', 260, now(),
                 'CC BY-SA 4.0', 'denied')",
    ] {
        sqlx::query("SAVEPOINT denied")
            .execute(&mut *tx)
            .await
            .expect("savepoint");
        let error = sqlx::query(denied)
            .execute(&mut *tx)
            .await
            .expect_err("the matcher role must not write raw source tables");
        assert_eq!(
            database_code(&error).as_deref(),
            Some("42501"),
            "raw-table DML must fail with insufficient privilege: {error}"
        );
        sqlx::query("ROLLBACK TO SAVEPOINT denied")
            .execute(&mut *tx)
            .await
            .expect("rollback to savepoint");
    }

    tx.rollback().await.expect("rollback");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_match_overrides_have_the_expected_shape(pool: PgPool) {
    let columns: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT column_name, data_type, is_nullable, column_default
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'bts_match_overrides'
         ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .expect("bts_match_overrides columns");

    assert_eq!(
        columns,
        vec![
            (
                "id".to_string(),
                "bigint".to_string(),
                "NO".to_string(),
                Some("nextval('bts_match_overrides_id_seq'::regclass)".to_string()),
            ),
            (
                "cell_site_id".to_string(),
                "bigint".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "action".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "target_site_key".to_string(),
                "text".to_string(),
                "YES".to_string(),
                None
            ),
            (
                "reason".to_string(),
                "text".to_string(),
                "NO".to_string(),
                None
            ),
            (
                "created_by".to_string(),
                "uuid".to_string(),
                "YES".to_string(),
                None
            ),
            (
                "created_at".to_string(),
                "timestamp with time zone".to_string(),
                "NO".to_string(),
                Some("now()".to_string()),
            ),
            (
                "revoked_at".to_string(),
                "timestamp with time zone".to_string(),
                "YES".to_string(),
                None
            ),
            (
                "revoked_by".to_string(),
                "uuid".to_string(),
                "YES".to_string(),
                None
            ),
        ],
        "the match override table shape must stay stable"
    );

    let primary_key: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conname = 'bts_match_overrides_pkey'
           AND conrelid = 'public.bts_match_overrides'::regclass",
    )
    .fetch_one(&pool)
    .await
    .expect("override primary key");
    assert_eq!(primary_key, "PRIMARY KEY (id)");

    let action_check: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conname = 'bts_match_overrides_action_chk'
           AND conrelid = 'public.bts_match_overrides'::regclass
           AND contype = 'c'",
    )
    .fetch_one(&pool)
    .await
    .expect("override action check");
    for action in ["MATCH", "LEAVE_CELL_ONLY"] {
        assert!(
            action_check.contains(&format!("'{action}'")),
            "the action check must allow {action}: {action_check}"
        );
    }

    let target_check: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conname = 'bts_match_overrides_target_chk'
           AND conrelid = 'public.bts_match_overrides'::regclass
           AND contype = 'c'",
    )
    .fetch_one(&pool)
    .await
    .expect("override target check");
    assert!(
        target_check.contains("target_site_key IS NOT NULL"),
        "MATCH must require a target: {target_check}"
    );
    assert!(
        target_check.contains("target_site_key IS NULL"),
        "LEAVE_CELL_ONLY must forbid a target: {target_check}"
    );

    let cell_fk: (String, String) = sqlx::query_as(
        "SELECT pg_get_constraintdef(oid), confdeltype::text
         FROM pg_constraint
         WHERE conname = 'bts_match_overrides_cell_site_id_fkey'
           AND conrelid = 'public.bts_match_overrides'::regclass
           AND contype = 'f'",
    )
    .fetch_one(&pool)
    .await
    .expect("override cell foreign key");
    assert!(
        cell_fk
            .0
            .contains("FOREIGN KEY (cell_site_id) REFERENCES cell_sites(id)"),
        "cell_site_id must reference cell_sites: {}",
        cell_fk.0
    );
    assert_eq!(
        cell_fk.1, "c",
        "deleting a cell must cascade-delete its overrides"
    );

    for (constraint, column) in [
        ("bts_match_overrides_created_by_fkey", "created_by"),
        ("bts_match_overrides_revoked_by_fkey", "revoked_by"),
    ] {
        let user_fk: (String, String) = sqlx::query_as(
            "SELECT pg_get_constraintdef(oid), confdeltype::text
             FROM pg_constraint
             WHERE conname = $1
               AND conrelid = 'public.bts_match_overrides'::regclass
               AND contype = 'f'",
        )
        .bind(constraint)
        .fetch_one(&pool)
        .await
        .expect("override user foreign key");
        assert!(
            user_fk
                .0
                .contains(&format!("FOREIGN KEY ({column}) REFERENCES users(id)")),
            "{column} must reference users: {}",
            user_fk.0
        );
        assert_eq!(
            user_fk.1, "n",
            "deleting a user must set {column} to NULL, not delete the override"
        );
    }

    let bts_fks: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM pg_constraint
         WHERE conrelid = 'public.bts_match_overrides'::regclass
           AND contype = 'f'
           AND confrelid = 'public.bts_sites'::regclass",
    )
    .fetch_one(&pool)
    .await
    .expect("override bts_sites foreign keys");
    assert_eq!(
        bts_fks, 0,
        "target_site_key must not reference bts_sites: the matcher rebuilds that table"
    );

    let index: (bool, String) = sqlx::query_as(
        "SELECT i.indisunique, pg_get_indexdef(i.indexrelid, 1, true)
         FROM pg_index i
         JOIN pg_class ic ON ic.oid = i.indexrelid
         JOIN pg_class tc ON tc.oid = i.indrelid
         WHERE ic.relname = 'bts_match_overrides_active_cell_uq'
           AND tc.relname = 'bts_match_overrides'
           AND tc.relnamespace = 'public'::regnamespace",
    )
    .fetch_one(&pool)
    .await
    .expect("active override unique index");
    assert!(index.0, "the active index must be unique");
    assert_eq!(
        index.1, "cell_site_id",
        "the active index must cover cell_site_id"
    );

    let partial: String = sqlx::query_scalar(
        "SELECT pg_get_expr(i.indpred, i.indrelid)
         FROM pg_index i
         JOIN pg_class ic ON ic.oid = i.indexrelid
         WHERE ic.relname = 'bts_match_overrides_active_cell_uq'",
    )
    .fetch_one(&pool)
    .await
    .expect("active override index predicate");
    assert!(
        partial.contains("revoked_at IS NULL"),
        "uniqueness must apply only to active overrides: {partial}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_match_overrides_enforce_actions_targets_and_one_active_override_per_cell(
    pool: PgPool,
) {
    let cell_site_id = insert_cell_site(&pool, "LTE:260:6:1:200:1").await;
    let owner_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('override-owner', 'not-a-real-hash', 'admin')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("override owner");

    for (action, target) in [
        ("UNKNOWN_ACTION", None),
        ("MATCH", None),
        ("LEAVE_CELL_ONLY", Some("uke:0000000000000001")),
    ] {
        let error = sqlx::query(
            "INSERT INTO bts_match_overrides
                 (cell_site_id, action, target_site_key, reason)
             VALUES ($1, $2, $3, 'test')",
        )
        .bind(cell_site_id)
        .bind(action)
        .bind(target)
        .execute(&pool)
        .await
        .expect_err("an invalid action/target combination must be rejected");
        assert_eq!(
            database_code(&error).as_deref(),
            Some("23514"),
            "the action/target checks must reject {action:?} + {target:?}: {error}"
        );
    }

    let missing_reason = sqlx::query(
        "INSERT INTO bts_match_overrides (cell_site_id, action, target_site_key)
         VALUES ($1, 'LEAVE_CELL_ONLY', NULL)",
    )
    .bind(cell_site_id)
    .execute(&pool)
    .await
    .expect_err("an override without a reason must be rejected");
    assert_eq!(
        database_code(&missing_reason).as_deref(),
        Some("23502"),
        "reason is NOT NULL: {missing_reason}"
    );

    let created: i64 = sqlx::query_scalar(
        "INSERT INTO bts_match_overrides
             (cell_site_id, action, target_site_key, reason, created_by)
         VALUES ($1, 'MATCH', 'uke:0000000000000001', 'review decision', $2)
         RETURNING id",
    )
    .bind(cell_site_id)
    .bind(owner_id)
    .fetch_one(&pool)
    .await
    .expect("a valid MATCH override");

    let duplicate = sqlx::query(
        "INSERT INTO bts_match_overrides (cell_site_id, action, reason)
         VALUES ($1, 'LEAVE_CELL_ONLY', 'test')",
    )
    .bind(cell_site_id)
    .execute(&pool)
    .await
    .expect_err("one active override per cell");
    assert_eq!(
        database_code(&duplicate).as_deref(),
        Some("23505"),
        "the partial unique index must reject a second active override: {duplicate}"
    );

    sqlx::query("UPDATE bts_match_overrides SET revoked_at = now(), revoked_by = $1 WHERE id = $2")
        .bind(owner_id)
        .bind(created)
        .execute(&pool)
        .await
        .expect("revoke the override");

    let second: i64 = sqlx::query_scalar(
        "INSERT INTO bts_match_overrides (cell_site_id, action, reason)
         VALUES ($1, 'LEAVE_CELL_ONLY', 'new decision')
         RETURNING id",
    )
    .bind(cell_site_id)
    .fetch_one(&pool)
    .await
    .expect("a revoked row frees the active slot");

    let active: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_match_overrides WHERE revoked_at IS NULL")
            .fetch_one(&pool)
            .await
            .expect("active override count");
    assert_eq!(active, 1);

    sqlx::query("DELETE FROM cell_sites WHERE id = $1")
        .bind(cell_site_id)
        .execute(&pool)
        .await
        .expect("delete the cell");
    let surviving: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_match_overrides WHERE cell_site_id = $1")
            .bind(cell_site_id)
            .fetch_one(&pool)
            .await
            .expect("override count after cell delete");
    assert_eq!(surviving, 0, "deleting a cell cascades to its overrides");

    let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_match_overrides WHERE id = $1")
        .bind(second)
        .fetch_one(&pool)
        .await
        .expect("the second override is gone with the cell");
    assert_eq!(audit, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bts_match_overrides_grant_the_matcher_select_and_the_api_crud(pool: PgPool) {
    let matcher_select: bool = sqlx::query_scalar(
        "SELECT has_table_privilege(
             'rf_bts_matcher', 'public.bts_match_overrides', 'SELECT')",
    )
    .fetch_one(&pool)
    .await
    .expect("matcher override select");
    assert!(
        matcher_select,
        "rf_bts_matcher must be able to read active match overrides"
    );

    for privilege in ["INSERT", "UPDATE", "DELETE", "TRUNCATE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(
                 'rf_bts_matcher', 'public.bts_match_overrides', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("matcher override denial");
        assert!(
            !granted,
            "rf_bts_matcher must not have {privilege} on bts_match_overrides"
        );
    }

    for privilege in ["SELECT", "INSERT", "UPDATE", "DELETE"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_table_privilege(
                 'rf_api', 'public.bts_match_overrides', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("api override privilege");
        assert!(
            granted,
            "rf_api must have {privilege} on bts_match_overrides for admin CRUD"
        );
    }

    let truncate: bool = sqlx::query_scalar(
        "SELECT has_table_privilege(
             'rf_api', 'public.bts_match_overrides', 'TRUNCATE')",
    )
    .fetch_one(&pool)
    .await
    .expect("api override truncate");
    assert!(
        !truncate,
        "rf_api must not have TRUNCATE on match overrides"
    );

    for privilege in ["USAGE", "SELECT"] {
        let granted: bool = sqlx::query_scalar(
            "SELECT has_sequence_privilege(
                 'rf_api', 'public.bts_match_overrides_id_seq', $1)",
        )
        .bind(privilege)
        .fetch_one(&pool)
        .await
        .expect("api override sequence privilege");
        assert!(
            granted,
            "rf_api must have {privilege} on bts_match_overrides_id_seq for INSERT"
        );
    }

    let matcher_sequence: bool = sqlx::query_scalar(
        "SELECT has_sequence_privilege(
             'rf_bts_matcher', 'public.bts_match_overrides_id_seq', 'USAGE')",
    )
    .fetch_one(&pool)
    .await
    .expect("matcher override sequence denial");
    assert!(
        !matcher_sequence,
        "rf_bts_matcher only reads overrides and must not use their id sequence"
    );
}
