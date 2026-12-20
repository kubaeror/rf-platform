//! Migration 0063 routing-layer schema, seeds, constraints, triggers, and
//! grants for ASNs, prefixes, peering edges, BGP observations, and import runs.
//!
//! Run with a local PostGIS database:
//! `cargo test -p api-server --test network_routing_schema -- --ignored`

use chrono::Datelike;
use sqlx::PgPool;

const ROUTING_TABLES: &[&str] = &[
    "network_asns",
    "network_prefixes",
    "network_peering_edges",
    "network_routing_observations",
];

const ROUTING_SEQUENCES: &[&str] = &[
    "network_asns_id_seq",
    "network_prefixes_id_seq",
    "network_peering_edges_id_seq",
    "network_routing_observations_id_seq",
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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_tables_have_exact_columns_indexes_triggers_and_no_raw_fields(pool: PgPool) {
    for table in ROUTING_TABLES {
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
        assert!(exists, "missing routing table {table}");

        let forbidden: Vec<String> = sqlx::query_scalar(
            "SELECT column_name
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
               AND (column_name IN (
                   'raw', 'raw_data', 'raw_mrt', 'raw_record', 'peer_ip',
                   'peer_address', 'next_hop', 'next_hop_ip', 'ip', 'ip_address',
                   'email', 'phone', 'contact', 'contact_email', 'contact_phone',
                   'peer_address_ip', 'prefix_raw'
               ) OR column_name LIKE 'raw_%' OR column_name LIKE 'contact_%')",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .expect("inspect forbidden columns");
        assert!(
            forbidden.is_empty(),
            "{table} must not expose raw/peer-IP/next-hop/contact columns: {forbidden:?}"
        );
    }

    let asn_columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'network_asns'
           AND column_name IN (
               'asn', 'name', 'normalized_name', 'country_code', 'operator_id',
               'source_key', 'fetched_at', 'active', 'created_at', 'updated_at'
           )
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("inspect network_asns columns");
    assert_eq!(
        asn_columns,
        vec![
            "active",
            "asn",
            "country_code",
            "created_at",
            "fetched_at",
            "name",
            "normalized_name",
            "operator_id",
            "source_key",
            "updated_at"
        ]
    );

    let observation_columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'network_routing_observations'
           AND column_name IN (
               'source_key', 'collector', 'peer_asn', 'prefix', 'as_path',
               'origin_asn', 'observed_at', 'fetched_at', 'active'
           )
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("inspect network_routing_observations columns");
    assert_eq!(
        observation_columns,
        vec![
            "active",
            "as_path",
            "collector",
            "fetched_at",
            "observed_at",
            "origin_asn",
            "peer_asn",
            "prefix",
            "source_key"
        ]
    );

    let expected_indexes: &[(&str, &str)] = &[
        ("network_asns_normalized_idx", "network_asns"),
        ("network_asns_operator_idx", "network_asns"),
        ("network_asns_country_idx", "network_asns"),
        ("network_prefixes_prefix_idx", "network_prefixes"),
        ("network_prefixes_origin_asn_idx", "network_prefixes"),
        ("network_prefixes_source_idx", "network_prefixes"),
        ("network_peering_edges_pair_idx", "network_peering_edges"),
        (
            "network_routing_observations_observed_idx",
            "network_routing_observations",
        ),
        (
            "network_routing_observations_prefix_idx",
            "network_routing_observations",
        ),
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
    let observed_order: String = sqlx::query_scalar(
        "SELECT indexdef
         FROM pg_indexes
         WHERE schemaname = 'public' AND indexname = 'network_routing_observations_observed_idx'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect observed_at index");
    assert!(
        observed_order.contains("observed_at DESC"),
        "observed index must sort observed_at DESC: {observed_order}"
    );

    for (table, trigger) in [
        ("network_asns", "network_asns_set_updated_at"),
        ("network_prefixes", "network_prefixes_set_updated_at"),
        (
            "network_peering_edges",
            "network_peering_edges_set_updated_at",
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
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_tables_and_sequences_are_read_only_for_api_and_backup(pool: PgPool) {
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
    for table in ROUTING_TABLES {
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

    for sequence in ROUTING_SEQUENCES {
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
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_source_seeds_have_expected_gates_freshness_and_no_data(pool: PgPool) {
    type SourceRow = (
        String,
        String,
        String,
        bool,
        String,
        bool,
        String,
        i32,
        i32,
        i32,
        String,
    );
    let routeviews: SourceRow = sqlx::query_as(
        "SELECT category, license, attribution, enabled, license_status,
                consent_required, data_freshness, refresh_interval_secs,
                daily_budget, stale_after_secs, confidence
         FROM source_catalog WHERE key = 'ROUTEVIEWS'",
    )
    .fetch_one(&pool)
    .await
    .expect("ROUTEVIEWS seed");
    assert_eq!(routeviews.0, "NETWORK_INFRA");
    assert_eq!(routeviews.1, "CC BY 4.0");
    assert_eq!(routeviews.2, "RouteViews (University of Oregon)");
    assert!(routeviews.3, "ROUTEVIEWS must be enabled");
    assert_eq!(routeviews.4, "approved");
    assert!(!routeviews.5, "ROUTEVIEWS must not require consent");
    assert_eq!(routeviews.6, "WEEKLY");
    assert_eq!(routeviews.7, 3600);
    assert_eq!(routeviews.8, 4);
    assert_eq!(routeviews.9, 1_209_600);
    assert_eq!(routeviews.10, "MEDIUM");
    let routeviews_extra: (String, String, String, bool) = sqlx::query_as(
        "SELECT terms_url, privacy_review, auth_mode, key_free
         FROM source_catalog WHERE key = 'ROUTEVIEWS'",
    )
    .fetch_one(&pool)
    .await
    .expect("ROUTEVIEWS metadata");
    assert_eq!(routeviews_extra.0, "https://www.routeviews.org/routeviews/");
    assert!(routeviews_extra.1.contains("bez IP peerów"));
    assert_eq!(routeviews_extra.2, "FREE_NO_KEY");
    assert!(routeviews_extra.3);

    for (key, freshness, daily_budget, stale_after) in [
        ("RIPE_RIS", "WEEKLY", 4, 1_209_600),
        ("RIPESTAT", "DAILY", 1, 172_800),
    ] {
        let row: (String, bool, String, bool, String, i32, i32) = sqlx::query_as(
            "SELECT category, enabled, license_status, consent_required,
                    data_freshness, daily_budget, stale_after_secs
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing {key} seed: {error}"));
        assert_eq!(row.0, "NETWORK_INFRA", "{key}");
        assert!(!row.1, "{key} must be disabled");
        assert_eq!(row.2, "pending", "{key}");
        assert!(!row.3, "{key} must not require consent");
        assert_eq!(row.4, freshness, "{key}");
        assert_eq!(row.5, daily_budget, "{key}");
        assert_eq!(row.6, stale_after, "{key}");
        let term: (String, String, String) = sqlx::query_as(
            "SELECT terms_url, attribution, auth_mode
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .expect("read pending source metadata");
        assert!(term.0.starts_with("https://www.ripe.net/"), "{key}");
        assert!(term.1.starts_with("RIPE NCC"), "{key}");
        assert_eq!(term.2, "FREE_NO_KEY", "{key}");
    }

    for key in ["RPKI_RIPE", "BGP_TOOLS", "TOPOLOGY_ZOO"] {
        let row: (String, bool, bool) = sqlx::query_as(
            "SELECT license_status, enabled, consent_required
             FROM source_catalog WHERE key = $1",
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
    for key in ["CAIDA_AS_RANK", "CAIDA_ITDK"] {
        let row: (String, bool, bool) = sqlx::query_as(
            "SELECT license_status, enabled, consent_required
             FROM source_catalog WHERE key = $1",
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

    for (key, expected_freshness) in [
        ("ROUTEVIEWS", "WEEKLY"),
        ("RIPE_RIS", "WEEKLY"),
        ("RIPESTAT", "DAILY"),
        ("RPKI_RIPE", "UNKNOWN"),
        ("CAIDA_AS_RANK", "UNKNOWN"),
        ("CAIDA_ITDK", "UNKNOWN"),
        ("BGP_TOOLS", "UNKNOWN"),
        ("TOPOLOGY_ZOO", "UNKNOWN"),
    ] {
        let freshness: Option<String> =
            sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = $1")
                .bind(key)
                .fetch_optional(&pool)
                .await
                .expect("inspect source_freshness");
        assert_eq!(
            freshness.as_deref(),
            Some(expected_freshness),
            "{key} freshness seed"
        );
    }

    for key in [
        "RIPE_RIS",
        "RIPESTAT",
        "RPKI_RIPE",
        "CAIDA_AS_RANK",
        "CAIDA_ITDK",
        "BGP_TOOLS",
        "TOPOLOGY_ZOO",
    ] {
        let workers: i64 =
            sqlx::query_scalar("SELECT count(*) FROM worker_catalog WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count workers");
        assert_eq!(workers, 0, "{key} must not have a worker seed");
        let runs: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_import_runs WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count import runs");
        assert_eq!(runs, 0, "{key} must not have import runs");
        for table in ROUTING_TABLES {
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {table} WHERE source_key = $1"
            )))
            .bind(key)
            .fetch_one(&pool)
            .await
            .expect("count routing rows");
            assert_eq!(count, 0, "{key} must not have rows in {table}");
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_constraints_reject_invalid_rows_and_accept_routing_import_kind(pool: PgPool) {
    let asn_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_asns (asn, name, normalized_name, country_code, source_key)
         VALUES (64500, 'Synthetic Transit Alpha', rf_unaccent(lower('Synthetic Transit Alpha')),
                 'PL', 'ROUTEVIEWS')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert valid ASN");
    let other_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_asns (asn, name, normalized_name, source_key)
         VALUES (64501, 'AS64501', rf_unaccent(lower('AS64501')), 'ROUTEVIEWS')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert fallback ASN");

    assert_check_violation(
        &pool,
        "ASN zero",
        "INSERT INTO network_asns (asn, name, normalized_name, source_key)
         VALUES (0, 'Invalid', 'invalid', 'ROUTEVIEWS')",
        &["network_asns_asn_chk", "network_asns_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "ASN above 32-bit upper bound",
        "INSERT INTO network_asns (asn, name, normalized_name, source_key)
         VALUES (4294967296, 'Invalid', 'invalid', 'ROUTEVIEWS')",
        &["network_asns_asn_chk", "network_asns_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "blank ASN name",
        "INSERT INTO network_asns (asn, name, normalized_name, source_key)
         VALUES (64510, '   ', '   ', 'ROUTEVIEWS')",
        &["network_asns_name_chk", "network_asns_check"],
    )
    .await;
    assert!(
        sqlx::query(
            "INSERT INTO network_asns (asn, name, normalized_name, source_key)
             VALUES (64500, 'Duplicate', 'duplicate', 'ROUTEVIEWS')"
        )
        .execute(&pool)
        .await
        .is_err(),
        "duplicate ASN must violate unique constraint"
    );

    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status, source_key, observed_at
         ) VALUES ('203.0.113.0/24', 4, 64501, $1, 'UNKNOWN', 'ROUTEVIEWS', '2026-12-18')",
    )
    .bind(other_id)
    .execute(&pool)
    .await
    .expect("insert valid IPv4 prefix");
    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status, source_key, observed_at
         ) VALUES ('2001:db8::/32', 6, 64501, $1, 'UNKNOWN', 'ROUTEVIEWS', '2026-12-18')",
    )
    .bind(other_id)
    .execute(&pool)
    .await
    .expect("insert valid IPv6 prefix");

    assert_check_violation(
        &pool,
        "IPv4 prefix with af 6",
        "INSERT INTO network_prefixes (prefix, af, origin_asn, source_key, observed_at)
         VALUES ('198.51.100.0/24', 6, 64501, 'ROUTEVIEWS', '2026-12-18')",
        &["network_prefixes_family_chk", "network_prefixes_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "IPv6 prefix with af 4",
        "INSERT INTO network_prefixes (prefix, af, origin_asn, source_key, observed_at)
         VALUES ('2001:db8:1::/48', 4, 64501, 'ROUTEVIEWS', '2026-12-18')",
        &["network_prefixes_family_chk", "network_prefixes_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "origin ASN zero",
        "INSERT INTO network_prefixes (prefix, af, origin_asn, source_key, observed_at)
         VALUES ('198.51.100.0/25', 4, 0, 'ROUTEVIEWS', '2026-12-18')",
        &[
            "network_prefixes_origin_asn_check",
            "network_prefixes_check",
        ],
    )
    .await;
    assert_check_violation(
        &pool,
        "invalid RPKI status",
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, rpki_status, source_key, observed_at
         ) VALUES ('198.51.100.0/26', 4, 64501, 'VALIDATED', 'ROUTEVIEWS', '2026-12-18')",
        &[
            "network_prefixes_rpki_status_check",
            "network_prefixes_check",
        ],
    )
    .await;
    assert!(
        sqlx::query(
            "INSERT INTO network_prefixes (prefix, af, origin_asn, source_key, observed_at)
             VALUES ('198.51.100.1/24', 4, 64501, 'ROUTEVIEWS', '2026-12-18')"
        )
        .execute(&pool)
        .await
        .is_err(),
        "cidr with host bits must be rejected"
    );

    sqlx::query(
        "INSERT INTO network_peering_edges (
             from_asn_id, to_asn_id, relationship, source_key, observed_at, collectors_count
         ) VALUES ($1, $2, 'PEER', 'ROUTEVIEWS', '2026-12-18', 2)",
    )
    .bind(asn_id)
    .bind(other_id)
    .execute(&pool)
    .await
    .expect("insert valid peering edge");

    assert_check_violation(
        &pool,
        "self peering edge",
        &format!(
            "INSERT INTO network_peering_edges (
                 from_asn_id, to_asn_id, relationship, source_key, observed_at
             ) VALUES ({asn_id}, {asn_id}, 'PEER', 'ROUTEVIEWS', '2026-12-19')"
        ),
        &[
            "network_peering_edges_self_chk",
            "network_peering_edges_check",
        ],
    )
    .await;
    assert_check_violation(
        &pool,
        "invalid relationship",
        &format!(
            "INSERT INTO network_peering_edges (
                 from_asn_id, to_asn_id, relationship, source_key, observed_at
             ) VALUES ({asn_id}, {other_id}, 'CUSTOMER', 'ROUTEVIEWS', '2026-12-20')"
        ),
        &[
            "network_peering_edges_relationship_check",
            "network_peering_edges_check",
        ],
    )
    .await;
    assert_check_violation(
        &pool,
        "collectors_count below minimum",
        &format!(
            "INSERT INTO network_peering_edges (
                 from_asn_id, to_asn_id, relationship, source_key, observed_at, collectors_count
             ) VALUES ({asn_id}, {other_id}, 'PEER', 'ROUTEVIEWS', '2026-12-21', 0)"
        ),
        &["network_peering_edges_collectors_count_check"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_routing_observations (
             source_key, collector, peer_asn, prefix, as_path, origin_asn, observed_at
         ) VALUES (
             'ROUTEVIEWS', 'route-views2', 64500, '203.0.113.0/24',
             ARRAY[64500, 64501], 64501, '2026-12-18T12:00:00Z'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid routing observation");

    assert_check_violation(
        &pool,
        "as_path longer than 64",
        &format!(
            "INSERT INTO network_routing_observations (
                 source_key, collector, peer_asn, prefix, as_path, observed_at
             ) VALUES (
                 'ROUTEVIEWS', 'route-views2', 64500, '203.0.113.0/24',
                 ARRAY[{}]::bigint[], '2026-12-18T13:00:00Z'
             )",
            vec!["64500"; 65].join(",")
        ),
        &["network_routing_observations_as_path_check"],
    )
    .await;
    assert_check_violation(
        &pool,
        "observation peer_asn zero",
        "INSERT INTO network_routing_observations (
             source_key, collector, peer_asn, prefix, as_path, observed_at
         ) VALUES (
             'ROUTEVIEWS', 'route-views2', 0, '203.0.113.0/24',
             ARRAY[64500], '2026-12-18T14:00:00Z'
         )",
        &[
            "network_routing_observations_peer_asn_check",
            "network_routing_observations_check",
        ],
    )
    .await;
    assert_check_violation(
        &pool,
        "observation origin_asn zero",
        "INSERT INTO network_routing_observations (
             source_key, collector, peer_asn, prefix, as_path, origin_asn, observed_at
         ) VALUES (
             'ROUTEVIEWS', 'route-views2', 64500, '203.0.113.0/24',
             ARRAY[64500], 0, '2026-12-18T15:00:00Z'
         )",
        &[
            "network_routing_observations_origin_asn_check",
            "network_routing_observations_check",
        ],
    )
    .await;
    assert!(
        sqlx::query(
            "INSERT INTO network_routing_observations (
                 source_key, collector, peer_asn, prefix, as_path, origin_asn, observed_at
             ) VALUES (
                 'ROUTEVIEWS', 'route-views2', 64500, '203.0.113.0/24',
                 ARRAY[64500, 64501], 64501, '2026-12-18T12:00:00Z'
             )"
        )
        .execute(&pool)
        .await
        .is_err(),
        "duplicate routing observation must violate unique constraint"
    );

    for (kind, should_pass) in [("ROUTING", true), ("BOGUS", false)] {
        let result = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
             VALUES ('ROUTEVIEWS', '{kind}', 'kind-{kind}', 'RUNNING')"
        )))
        .execute(&pool)
        .await;
        if should_pass {
            result.expect("ROUTING import_kind must be accepted");
        } else {
            let error = result.expect_err("unknown import_kind must be rejected");
            assert_eq!(
                constraint_of(&error),
                Some("network_import_runs_import_kind_chk")
            );
        }
    }

    sqlx::query("UPDATE network_asns SET updated_at = '2000-01-01T00:00:00Z' WHERE id = $1")
        .bind(asn_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE network_asns SET name = 'Renamed Transit' WHERE id = $1")
        .bind(asn_id)
        .execute(&pool)
        .await
        .unwrap();
    let updated_at: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM network_asns WHERE id = $1")
            .bind(asn_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(updated_at.year() > 2000, "set_updated_at trigger must fire");
}
