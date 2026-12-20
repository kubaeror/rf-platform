//! Migration 0062 network operators, facilities, IXPs, presence relations,
//! import audit runs, and open/conditional source seed tests.
//!
//! Run with a local PostGIS database:
//! `cargo test -p api-server network_facilities_schema -- --ignored`

use sqlx::PgPool;

fn constraint_of(error: &sqlx::Error) -> Option<&str> {
    error.as_database_error().and_then(|db| db.constraint())
}

#[derive(sqlx::FromRow)]
struct SourceSeedRow {
    key: String,
    category: String,
    license: String,
    attribution: String,
    terms_url: String,
    privacy_review: String,
    enabled: bool,
    auth_mode: String,
    license_status: String,
    consent_required: bool,
    data_freshness: String,
    refresh_interval_secs: i32,
    daily_budget: i32,
    stale_after_secs: i32,
    confidence: String,
}

async fn ensure_sequence_privilege_matrix(pool: &PgPool, sequences: &[&str]) {
    let denied_roles = [
        "rf_api",
        "rf_ingestor",
        "rf_live",
        "rf_watchdog",
        "rf_maint",
        "rf_bts_matcher",
    ];
    for sequence in sequences {
        let qualified = format!("public.{sequence}");
        let exists: Option<String> = sqlx::query_scalar("SELECT to_regclass($1)::text")
            .bind(&qualified)
            .fetch_one(pool)
            .await
            .unwrap_or_else(|error| panic!("inspect sequence {qualified}: {error}"));
        assert!(exists.is_some(), "missing sequence {qualified}");

        for role in denied_roles {
            for privilege in ["USAGE", "SELECT", "UPDATE"] {
                let granted: bool = sqlx::query_scalar(
                    "SELECT has_sequence_privilege($1::name, $2::text, $3::text)",
                )
                .bind(role)
                .bind(&qualified)
                .bind(privilege)
                .fetch_one(pool)
                .await
                .unwrap_or_else(|error| {
                    panic!("inspect {role} {privilege} on {qualified}: {error}")
                });
                assert!(
                    !granted,
                    "{role} must not have {privilege} on sequence {qualified}"
                );
            }
        }

        for privilege in ["USAGE", "SELECT"] {
            let granted: bool = sqlx::query_scalar(
                "SELECT has_sequence_privilege('rf_backup', $1::text, $2::text)",
            )
            .bind(&qualified)
            .bind(privilege)
            .fetch_one(pool)
            .await
            .unwrap_or_else(|error| {
                panic!("inspect rf_backup {privilege} on {qualified}: {error}")
            });
            assert!(
                granted,
                "rf_backup must have {privilege} on sequence {qualified} for dumps"
            );
        }
        let update: bool =
            sqlx::query_scalar("SELECT has_sequence_privilege('rf_backup', $1::text, 'UPDATE')")
                .bind(&qualified)
                .fetch_one(pool)
                .await
                .expect("inspect rf_backup UPDATE sequence privilege");
        assert!(
            !update,
            "rf_backup must not have UPDATE on sequence {qualified}"
        );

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
        .fetch_one(pool)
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
async fn network_facility_sequences_have_backup_only_privileges(pool: PgPool) {
    ensure_sequence_privilege_matrix(
        &pool,
        &[
            "network_operators_id_seq",
            "network_facilities_id_seq",
            "network_ixps_id_seq",
            "network_import_runs_id_seq",
        ],
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_sources_are_approved_enabled_and_no_restored_seeds(pool: PgPool) {
    let rows: Vec<(String, String, bool, bool)> = sqlx::query_as(
        "SELECT key, license_status, enabled, consent_required
         FROM source_catalog
         WHERE key IN ('GEONAMES','GHSL_UCDB','EUROSTAT_GISCO','WIKIDATA','PEERINGDB')
         ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .expect("read network source seeds");

    let keys: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "EUROSTAT_GISCO",
            "GEONAMES",
            "GHSL_UCDB",
            "PEERINGDB",
            "WIKIDATA"
        ],
        "network source seeds are incomplete"
    );
    for (key, license_status, enabled, consent_required) in &rows {
        assert_eq!(license_status, "approved", "{key} must be approved");
        assert!(*enabled, "{key} must be enabled");
        assert!(!*consent_required, "{key} must not require consent");
    }

    // Migration 0063 owns the Wave 7/restored NETWORK_INFRA seeds; the Wave 6
    // five remain present and approved/enabled on top of that catalog.
    let wave6_keys: Vec<String> = sqlx::query_scalar(
        "SELECT key FROM source_catalog
         WHERE category = 'NETWORK_INFRA'
           AND key IN ('EUROSTAT_GISCO','GEONAMES','GHSL_UCDB','PEERINGDB','WIKIDATA')
         ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .expect("read Wave 6 NETWORK_INFRA source keys");
    assert_eq!(
        wave6_keys,
        vec![
            "EUROSTAT_GISCO",
            "GEONAMES",
            "GHSL_UCDB",
            "PEERINGDB",
            "WIKIDATA"
        ],
        "Wave 6 NETWORK_INFRA seeds must stay intact after migration 0063"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn network_source_seed_metadata_and_freshness_match_contract(pool: PgPool) {
    let rows: Vec<SourceSeedRow> = sqlx::query_as(
        "SELECT key, category, license, attribution, terms_url, privacy_review,
                enabled, auth_mode, license_status, consent_required,
                data_freshness, refresh_interval_secs, daily_budget,
                stale_after_secs, confidence
         FROM source_catalog
         WHERE key IN ('GEONAMES','GHSL_UCDB','EUROSTAT_GISCO','WIKIDATA')
         ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .expect("read network source metadata");

    assert_eq!(rows.len(), 4);
    let expected: [(&str, &str, &str, &str, &str, i32, i32, i32, &str); 4] = [
        (
            "EUROSTAT_GISCO",
            "Eurostat/GISCO non-commercial use (© EuroGeographics for the administrative boundaries)",
            "© EuroGeographics for the administrative boundaries; Eurostat/GISCO",
            "https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units",
            "YEARLY",
            2592000,
            1,
            31536000,
            "HIGH",
        ),
        (
            "GEONAMES",
            "CC BY 4.0",
            "© GeoNames (https://www.geonames.org/)",
            "https://www.geonames.org/",
            "WEEKLY",
            3600,
            4,
            1209600,
            "MEDIUM",
        ),
        (
            "GHSL_UCDB",
            "CC BY 4.0",
            "© European Union, Joint Research Centre — GHSL Urban Centre Database R2024A (CC BY 4.0)",
            "https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php",
            "YEARLY",
            2592000,
            1,
            31536000,
            "HIGH",
        ),
        (
            "WIKIDATA",
            "CC0 1.0",
            "Wikidata (https://www.wikidata.org/)",
            "https://www.wikidata.org/wiki/Wikidata:Licensing",
            "WEEKLY",
            3600,
            4,
            1209600,
            "MEDIUM",
        ),
    ];

    for (row, expected) in rows.iter().zip(expected.iter()) {
        assert_eq!(row.key, expected.0);
        assert_eq!(row.category, "NETWORK_INFRA");
        assert_eq!(row.license, expected.1);
        assert_eq!(row.attribution, expected.2);
        assert_eq!(row.terms_url, expected.3);
        assert!(row.enabled);
        assert_eq!(row.auth_mode, "FREE_NO_KEY");
        assert_eq!(row.license_status, "approved");
        assert!(!row.consent_required);
        assert_eq!(row.data_freshness, expected.4);
        assert_eq!(row.refresh_interval_secs, expected.5);
        assert_eq!(row.daily_budget, expected.6);
        assert_eq!(row.stale_after_secs, expected.7);
        assert_eq!(row.confidence, expected.8);
        assert!(!row.privacy_review.trim().is_empty());
    }
    assert!(rows[0].privacy_review.contains("EuroGeographics"));
    assert!(rows[0].privacy_review.contains("niekomercyjny"));
    assert!(rows[1].privacy_review.contains("publiczne nazwy"));
    assert!(rows[2].privacy_review.contains("zagregowane"));
    assert!(rows[3].privacy_review.contains("CC0"));

    let freshness: Vec<(String, String)> = sqlx::query_as(
        "SELECT source_key, data_freshness
         FROM source_freshness
         WHERE source_key IN ('GEONAMES','GHSL_UCDB','EUROSTAT_GISCO','WIKIDATA')
         ORDER BY source_key",
    )
    .fetch_all(&pool)
    .await
    .expect("read network source freshness seeds");
    assert_eq!(
        freshness,
        vec![
            ("EUROSTAT_GISCO".to_string(), "YEARLY".to_string()),
            ("GEONAMES".to_string(), "WEEKLY".to_string()),
            ("GHSL_UCDB".to_string(), "YEARLY".to_string()),
            ("WIKIDATA".to_string(), "WEEKLY".to_string()),
        ]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geonames_cities_worker_seed_matches_contract(pool: PgPool) {
    #[allow(clippy::type_complexity)]
    let row: (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        i16,
        bool,
        bool,
        bool,
        Option<String>,
        Option<i32>,
    ) = sqlx::query_as(
        "SELECT worker, source_key, category, data_category, worker_kind,
                fetch_mode, deployment_kind, health_mode, endpoint, priority,
                enabled, needs_network, needs_secrets, secret_env_prefix,
                retention_days
         FROM worker_catalog
         WHERE worker = 'geonames-cities-europe'",
    )
    .fetch_one(&pool)
    .await
    .expect("geonames-cities-europe worker seed");

    assert_eq!(row.0, "geonames-cities-europe");
    assert_eq!(row.1, "GEONAMES");
    assert_eq!(row.2, "NETWORK_INFRA");
    assert_eq!(row.3, "NETWORK_CITIES");
    assert_eq!(row.4, "FETCH_SYNC");
    assert_eq!(row.5, "HTTP_ZIP");
    assert_eq!(row.6, "service");
    assert_eq!(row.7, "interval");
    assert_eq!(
        row.8,
        "https://download.geonames.org/export/dump/cities15000.zip"
    );
    assert_eq!(row.9, 60);
    assert!(row.10);
    assert!(row.11);
    assert!(!row.12);
    assert_eq!(row.13, None);
    assert_eq!(row.14, Some(3650));

    let schedule: String = sqlx::query_scalar(
        "SELECT schedule FROM worker_catalog WHERE worker = 'geonames-cities-europe'",
    )
    .fetch_one(&pool)
    .await
    .expect("worker schedule");
    assert_eq!(schedule, "604800s");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_and_ixp_inserts_work_and_omit_forbidden_columns(pool: PgPool) {
    let facility_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_facilities (
             source_key, external_id, name, facility_type, country_code, location,
             location_precision, status, net_count, ix_count, carrier_count
         ) VALUES (
             'PEERINGDB', 'fac:1', 'Test Data Center A', 'DATACENTER', 'PL',
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
             'EXACT_PUBLIC', 'ACTIVE', 5, 2, 1
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert DATACENTER facility");

    let facility: (String, String, Option<i32>, bool) = sqlx::query_as(
        "SELECT name, facility_type, net_count, active
         FROM network_facilities WHERE id = $1",
    )
    .bind(facility_id)
    .fetch_one(&pool)
    .await
    .expect("read facility");
    assert_eq!(facility.0, "Test Data Center A");
    assert_eq!(facility.1, "DATACENTER");
    assert_eq!(facility.2, Some(5));
    assert!(facility.3);

    let ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, country_code, location_precision,
             status, net_count, fac_count
         ) VALUES (
             'PEERINGDB', 'ix:1', 'TEST-IX-A', 'PL', 'UNKNOWN', 'ACTIVE', 12, 3
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert IXP");

    let ixp: (String, String, Option<i32>, Option<i32>) = sqlx::query_as(
        "SELECT name, status, net_count, fac_count
         FROM network_ixps WHERE id = $1",
    )
    .bind(ixp_id)
    .fetch_one(&pool)
    .await
    .expect("read IXP");
    assert_eq!(ixp.0, "TEST-IX-A");
    assert_eq!(ixp.1, "ACTIVE");
    assert_eq!(ixp.2, Some(12));
    assert_eq!(ixp.3, Some(3));

    for table in ["network_facilities", "network_ixps", "network_ixp_members"] {
        for forbidden in ["email", "phone", "raw", "ipaddr4", "ipaddr6"] {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*)
                 FROM information_schema.columns
                 WHERE table_schema = 'public'
                   AND table_name = $1
                   AND column_name = $2",
            )
            .bind(table)
            .bind(forbidden)
            .fetch_one(&pool)
            .await
            .expect("inspect table columns");
            assert_eq!(count, 0, "{table} must not have a {forbidden} column");
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn insert_operator(
    pool: &PgPool,
    external_id: &str,
    asn: Option<i64>,
    info_traffic: Option<&str>,
    info_scope: Option<&str>,
    info_types: Vec<&str>,
    info_prefixes4: Option<i32>,
    info_prefixes6: Option<i32>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, asn, operator_type,
             country_code, info_traffic, info_scope, info_types,
             info_prefixes4, info_prefixes6
         ) VALUES (
             'PEERINGDB', $1, 'Test Network', 'test network', $2, 'NETWORK',
             'PL', $3, $4, $5, $6, $7
         )
         RETURNING id",
    )
    .bind(external_id)
    .bind(asn)
    .bind(info_traffic)
    .bind(info_scope)
    .bind(
        info_types
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    )
    .bind(info_prefixes4)
    .bind(info_prefixes6)
    .fetch_one(pool)
    .await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn operator_info_columns_and_allowlist_constraints_are_enforced(pool: PgPool) {
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public'
           AND table_name = 'network_operators'
           AND column_name IN (
               'info_traffic', 'info_scope', 'info_types',
               'info_prefixes4', 'info_prefixes6'
           )
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("inspect network_operators info columns");
    assert_eq!(
        columns,
        vec![
            "info_prefixes4",
            "info_prefixes6",
            "info_scope",
            "info_traffic",
            "info_types"
        ]
    );

    let operator_id = insert_operator(
        &pool,
        "net:64500",
        Some(64500),
        Some("1-5Gbps"),
        Some("Europe"),
        vec!["NSP"],
        Some(100),
        Some(20),
    )
    .await
    .expect("insert valid operator");
    let stored: (
        Option<i64>,
        Option<String>,
        Option<String>,
        Vec<String>,
        Option<i32>,
        Option<i32>,
    ) = sqlx::query_as(
        "SELECT asn, info_traffic, info_scope, info_types,
                    info_prefixes4, info_prefixes6
             FROM network_operators WHERE id = $1",
    )
    .bind(operator_id)
    .fetch_one(&pool)
    .await
    .expect("read operator info");
    assert_eq!(stored.0, Some(64500));
    assert_eq!(stored.1.as_deref(), Some("1-5Gbps"));
    assert_eq!(stored.2.as_deref(), Some("Europe"));
    assert_eq!(stored.3, vec!["NSP".to_string()]);
    assert_eq!(stored.4, Some(100));
    assert_eq!(stored.5, Some(20));

    let cases: Vec<(&str, Result<i64, sqlx::Error>, &str)> = vec![
        (
            "asn zero",
            insert_operator(
                &pool,
                "bad:asn-zero",
                Some(0),
                None,
                None,
                vec![],
                None,
                None,
            )
            .await,
            "network_operators_asn_chk",
        ),
        (
            "asn too large",
            insert_operator(
                &pool,
                "bad:asn-large",
                Some(4_294_967_296),
                None,
                None,
                vec![],
                None,
                None,
            )
            .await,
            "network_operators_asn_chk",
        ),
        (
            "info_traffic outside allowlist",
            insert_operator(
                &pool,
                "bad:traffic",
                None,
                Some("bogus-traffic"),
                None,
                vec![],
                None,
                None,
            )
            .await,
            "network_operators_info_traffic_chk",
        ),
        (
            "info_scope Mars",
            insert_operator(
                &pool,
                "bad:scope",
                None,
                None,
                Some("Mars"),
                vec![],
                None,
                None,
            )
            .await,
            "network_operators_info_scope_chk",
        ),
        (
            "info_types more than ten",
            insert_operator(
                &pool,
                "bad:types-count",
                None,
                None,
                None,
                vec!["NSP"; 11],
                None,
                None,
            )
            .await,
            "network_operators_info_types_chk",
        ),
        (
            "info_types outside allowlist",
            insert_operator(
                &pool,
                "bad:types-label",
                None,
                None,
                None,
                vec!["NSP", "Bogus"],
                None,
                None,
            )
            .await,
            "network_operators_info_types_chk",
        ),
        (
            "info_prefixes4 negative",
            insert_operator(
                &pool,
                "bad:prefixes4",
                None,
                None,
                None,
                vec![],
                Some(-1),
                None,
            )
            .await,
            "network_operators_info_prefixes4_chk",
        ),
        (
            "info_prefixes6 negative",
            insert_operator(
                &pool,
                "bad:prefixes6",
                None,
                None,
                None,
                vec![],
                None,
                Some(-1),
            )
            .await,
            "network_operators_info_prefixes6_chk",
        ),
    ];

    for (label, result, expected_constraint) in cases {
        let error = result.expect_err(label);
        let constraint = constraint_of(&error)
            .unwrap_or_else(|| panic!("{label} must fail a check constraint: {error}"));
        assert_eq!(constraint, expected_constraint, "{label}: {error}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn ixp_member_invariants_and_ixp_facilities_primary_key(pool: PgPool) {
    let operator_id = insert_operator(
        &pool,
        "net:64501",
        Some(64501),
        None,
        None,
        vec![],
        None,
        None,
    )
    .await
    .expect("insert operator");
    let facility_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_facilities (
             source_key, external_id, name, facility_type, country_code,
             location_precision, status
         ) VALUES (
             'PEERINGDB', 'fac:ixpmember', 'Facility One', 'COLOCATION', 'PL',
             'UNKNOWN', 'ACTIVE'
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert facility");
    let ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, country_code, location_precision, status
         ) VALUES (
             'PEERINGDB', 'ix:ixpmember', 'IXP One', 'PL', 'UNKNOWN', 'ACTIVE'
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert IXP");

    sqlx::query(
        "INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count, operational_port_count,
             rs_peer_port_count, declared_speed_mbps, operational_speed_mbps
         ) VALUES ($1, $2, 'PEERINGDB', 2, 1, 1, 140000, 100000)",
    )
    .bind(ixp_id)
    .bind(operator_id)
    .execute(&pool)
    .await
    .expect("insert valid IXP member aggregate");

    let stored: (i32, i32, i32, i64, i64) = sqlx::query_as(
        "SELECT port_count, operational_port_count, rs_peer_port_count,
                declared_speed_mbps, operational_speed_mbps
         FROM network_ixp_members
         WHERE ixp_id = $1 AND operator_id = $2 AND source_key = 'PEERINGDB'",
    )
    .bind(ixp_id)
    .bind(operator_id)
    .fetch_one(&pool)
    .await
    .expect("read member aggregate");
    assert_eq!(stored, (2, 1, 1, 140000, 100000));

    sqlx::query("DELETE FROM network_ixp_members WHERE ixp_id = $1 AND operator_id = $2")
        .bind(ixp_id)
        .bind(operator_id)
        .execute(&pool)
        .await
        .expect("delete valid member aggregate");

    let invalid_cases: [(&str, i32, i32, i32, i64, i64, &[&str]); 8] = [
        (
            "operational_port_count > port_count",
            2,
            3,
            0,
            0,
            0,
            &["network_ixp_members_operational_port_count_chk"],
        ),
        (
            "rs_peer_port_count > port_count",
            2,
            0,
            3,
            0,
            0,
            &["network_ixp_members_rs_peer_port_count_chk"],
        ),
        (
            "operational_speed_mbps > declared_speed_mbps",
            2,
            0,
            0,
            140,
            150,
            &["network_ixp_members_operational_speed_mbps_chk"],
        ),
        (
            "negative port_count",
            -1,
            0,
            0,
            0,
            0,
            &[
                "network_ixp_members_port_count_chk",
                "network_ixp_members_operational_port_count_chk",
            ],
        ),
        (
            "negative operational_port_count",
            2,
            -1,
            0,
            0,
            0,
            &["network_ixp_members_operational_port_count_chk"],
        ),
        (
            "negative rs_peer_port_count",
            2,
            0,
            -1,
            0,
            0,
            &["network_ixp_members_rs_peer_port_count_chk"],
        ),
        (
            "negative declared_speed_mbps",
            2,
            0,
            0,
            -1,
            0,
            &[
                "network_ixp_members_declared_speed_mbps_chk",
                "network_ixp_members_operational_speed_mbps_chk",
            ],
        ),
        (
            "negative operational_speed_mbps",
            2,
            0,
            0,
            10,
            -1,
            &["network_ixp_members_operational_speed_mbps_chk"],
        ),
    ];
    for (
        label,
        port_count,
        operational_port_count,
        rs_peer_port_count,
        declared_speed_mbps,
        operational_speed_mbps,
        expected_constraints,
    ) in invalid_cases
    {
        let error = sqlx::query(
            "INSERT INTO network_ixp_members (
                 ixp_id, operator_id, source_key, port_count,
                 operational_port_count, rs_peer_port_count,
                 declared_speed_mbps, operational_speed_mbps
             ) VALUES ($1, $2, 'PEERINGDB', $3, $4, $5, $6, $7)",
        )
        .bind(ixp_id)
        .bind(operator_id)
        .bind(port_count)
        .bind(operational_port_count)
        .bind(rs_peer_port_count)
        .bind(declared_speed_mbps)
        .bind(operational_speed_mbps)
        .execute(&pool)
        .await
        .expect_err("invalid IXP member aggregate must be rejected");
        let actual = constraint_of(&error);
        assert!(
            actual.is_some_and(|constraint| expected_constraints.contains(&constraint)),
            "{label}: expected one of {expected_constraints:?}, got {actual:?}: {error}"
        );
    }

    sqlx::query(
        "INSERT INTO network_ixp_facilities (ixp_id, facility_id, source_key)
         VALUES ($1, $2, 'PEERINGDB')",
    )
    .bind(ixp_id)
    .bind(facility_id)
    .execute(&pool)
    .await
    .expect("insert IXP facility relation");

    let primary_key: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid)
         FROM pg_constraint
         WHERE conrelid = 'public.network_ixp_facilities'::regclass
           AND contype = 'p'",
    )
    .fetch_one(&pool)
    .await
    .expect("network_ixp_facilities primary key");
    assert_eq!(primary_key, "PRIMARY KEY (ixp_id, facility_id, source_key)");

    let duplicate = sqlx::query(
        "INSERT INTO network_ixp_facilities (ixp_id, facility_id, source_key)
         VALUES ($1, $2, 'PEERINGDB')",
    )
    .bind(ixp_id)
    .bind(facility_id)
    .execute(&pool)
    .await
    .expect_err("duplicate IXP facility relation must fail");
    assert_eq!(
        constraint_of(&duplicate),
        Some("network_ixp_facilities_pkey"),
        "unexpected error: {duplicate}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn import_runs_allowlist_rejects_x_and_accepts_performance(pool: PgPool) {
    let rejected = sqlx::query(
        "INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
         VALUES ('PEERINGDB', 'X', 'test-dataset', 'RUNNING')",
    )
    .execute(&pool)
    .await
    .expect_err("import_kind X must be rejected");
    assert_eq!(
        constraint_of(&rejected),
        Some("network_import_runs_import_kind_chk"),
        "unexpected error: {rejected}"
    );

    let run_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_import_runs (
             source_key, import_kind, dataset_name, dataset_version, status
         ) VALUES (
             'PEERINGDB', 'PERFORMANCE', 'peeringdb-daily-snapshot', '2026-12-18',
             'RUNNING'
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("PERFORMANCE import run must be accepted");

    let stored: (String, String, serde_json::Value, String) = sqlx::query_as(
        "SELECT import_kind, dataset_name, record_counts, status
         FROM network_import_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .expect("read import run");
    assert_eq!(stored.0, "PERFORMANCE");
    assert_eq!(stored.1, "peeringdb-daily-snapshot");
    assert_eq!(stored.2, serde_json::json!({}));
    assert_eq!(stored.3, "RUNNING");

    let bad_status = sqlx::query(
        "INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
         VALUES ('PEERINGDB', 'FACILITIES', 'test', 'BOGUS')",
    )
    .execute(&pool)
    .await
    .expect_err("status outside the allowlist must be rejected");
    assert_eq!(
        constraint_of(&bad_status),
        Some("network_import_runs_status_chk"),
        "unexpected error: {bad_status}"
    );

    let bad_counts = sqlx::query(
        "INSERT INTO network_import_runs (
             source_key, import_kind, dataset_name, record_counts, status
         ) VALUES (
             'PEERINGDB', 'FACILITIES', 'test', '[]'::jsonb, 'RUNNING'
         )",
    )
    .execute(&pool)
    .await
    .expect_err("non-object record_counts must be rejected");
    assert_eq!(
        constraint_of(&bad_counts),
        Some("network_import_runs_record_counts_chk"),
        "unexpected error: {bad_counts}"
    );
}
